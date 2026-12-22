//! Real Car Names — PengVIn native mod (ABI v1).
//!
//! Replaces the game's vehicle make/model text labels with their real-world
//! names (Pegassi Tempesta -> Lamborghini Huracán). It sets the labels itself,
//! the way VISE does: look the label up with the game's own `find_entry` under
//! its text lock and point the entry's words at our copy. No VISE, no slot
//! limit, no config file.
//!
//! Own names: `overrides.txt` next to the `.so` (one `GTA name = Real name`
//! per line, `#` comments), then restart PengVIn.

mod labels;
mod pe;
mod text;

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};

use text::TextLabels;

static LOG_HOST: OnceLock<Host> = OnceLock::new();

fn log(level: LogLevel, msg: &str) {
    match LOG_HOST.get() {
        Some(h) => h.log(level, msg),
        None => eprintln!("real-car-names: {msg}"),
    }
}

/// The mod folder: where our own library sits in /proc/self/maps.
fn own_mod_dir(host: &Host) -> PathBuf {
    if let Ok(maps) = fs::read_to_string("/proc/self/maps") {
        for line in maps.lines() {
            if let Some(at) = line.find('/') {
                let p = line[at..].trim();
                if p.ends_with("libreal_car_names.so") {
                    if let Some(dir) = PathBuf::from(p).parent() {
                        return dir.to_path_buf();
                    }
                }
            }
        }
    }
    PathBuf::from(host.mod_dir())
}

fn norm_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        match c {
            'ü' => out.push('u'),
            'ä' => out.push('a'),
            'ö' => out.push('o'),
            'ß' => out.push_str("ss"),
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads `overrides.txt` (`GTA name = Real name`, `#` comments) and returns
/// (label, words) pairs for the names it knows.
fn read_overrides(dir: &PathBuf) -> Vec<(u32, String)> {
    let path = dir.join("overrides.txt");
    let Ok(text) = fs::read_to_string(&path) else {
        let _ = fs::write(
            &path,
            "# Own names: GTA name = real name\n# Left: make, model or \"Make Model\" as in the game.\n# Example: Pegassi Tempesta = Lamborghini Huracán\n",
        );
        return Vec::new();
    };
    let mut index: HashMap<&str, &[u32]> = HashMap::new();
    for (name, hashes) in labels::NAMES {
        index.insert(name, hashes);
    }
    let mut out = Vec::new();
    let mut unknown = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((gta, real)) = line.split_once('=') else { continue };
        let real = real.trim();
        if real.is_empty() {
            continue;
        }
        match index.get(norm_name(gta).as_str()) {
            Some(hashes) => {
                for h in *hashes {
                    out.push((*h, real.to_string()));
                }
            }
            None => unknown += 1,
        }
    }
    if unknown > 0 {
        log(LogLevel::Warn, &format!("overrides.txt: {unknown} unknown names ignored"));
    }
    out
}

struct RealCarNames {
    labels: Arc<TextLabels>,
    kept: Vec<(u32, usize)>,
    state: Mutex<TickState>,
}

struct UniqueSlot {
    label: u32,
    token: &'static str,
    repl: &'static str,
    done: bool,
    failed: bool,
}

struct TickState {
    is_set: Vec<bool>,
    done: usize,
    acc: f64,
    tries: u32,
    labels_logged: bool,
    unique: Vec<UniqueSlot>,
    unique_done: usize,
    unique_failed: usize,
    unique_logged: bool,
    finished: bool,
}

impl NativeMod for RealCarNames {
    fn init(host: Host) -> Result<Self, String> {
        let _ = LOG_HOST.set(host);
        let img = pe::find_image().ok_or("GTA VI 1.0.2.1 image not found in this process")?;
        let hooks = pe::resolve_text_hooks(&img)?;
        log(
            LogLevel::Info,
            &format!("image at {:#x}, text hooks resolved", img.base),
        );
        let labels = Arc::new(TextLabels::new(&img, &hooks));

        // Words we want: built-in table, then overrides.txt on top.
        let mut wanted: HashMap<u32, String> = HashMap::new();
        for (h, words) in labels::LABELS {
            wanted.insert(*h, (*words).to_string());
        }
        let dir = own_mod_dir(LOG_HOST.get().unwrap());
        let overrides = read_overrides(&dir);
        let override_count = overrides.len();
        for (h, words) in overrides {
            wanted.insert(h, words);
        }
        log(
            LogLevel::Info,
            &format!(
                "{} labels wanted ({} built-in, {override_count} from overrides.txt)",
                wanted.len(),
                labels::LABELS.len()
            ),
        );

        // Keep the words alive for the game (leaked on purpose, the game keeps pointers).
        let kept: Vec<(u32, usize)> = wanted
            .into_iter()
            .map(|(h, words)| (h, CString::new(words).unwrap().into_raw() as usize))
            .collect();
        let n = kept.len();
        let unique: Vec<UniqueSlot> = labels::UNIQUE
            .iter()
            .map(|(h, token, repl)| UniqueSlot {
                label: *h,
                token,
                repl,
                done: false,
                failed: false,
            })
            .collect();
        let unique_total = unique.len();
        Ok(Self {
            labels,
            kept,
            state: Mutex::new(TickState {
                is_set: vec![false; n],
                done: 0,
                acc: 0.0,
                tries: 0,
                labels_logged: false,
                unique,
                unique_done: 0,
                unique_failed: 0,
                unique_logged: unique_total == 0,
                finished: false,
            }),
        })
    }

    fn register(&self, _host: Host) -> Result<(), String> {
        Ok(())
    }

    /// Runs on the title's script thread - the only thread where the game's
    /// text lookup can be called (it reads the thread's TEB through gs:).
    fn tick(&self, _frame: u32, dt: f64, _player_ready: bool) {
        let mut st = self.state.lock().unwrap();
        st.acc += dt;
        if st.finished {
            if st.acc < 1.0 {
                return;
            }
            st.acc = 0.0;
            self.labels.keep();
            return;
        }
        if st.acc < 0.25 {
            return;
        }
        st.acc = 0.0;
        for (i, (h, words)) in self.kept.iter().enumerate() {
            if !st.is_set[i] && self.labels.set(*h, *words as *const u8) {
                st.is_set[i] = true;
                st.done += 1;
            }
        }
        // Unique variant names: read the game's own text and swap the model / make
        // token in it ("Freddie's Dubsta" -> "Freddie's G-Klasse").
        for i in 0..st.unique.len() {
            if st.unique[i].done || st.unique[i].failed {
                continue;
            }
            let label = st.unique[i].label;
            let Some(orig) = self.labels.get(label) else { continue };
            let mut new = orig.clone();
            for (m, r) in labels::MAKE_REPL {
                if !m.is_empty() && m != r {
                    new = new.replace(m, r);
                }
            }
            if !st.unique[i].token.is_empty() {
                new = new.replace(st.unique[i].token, st.unique[i].repl);
            }
            if new == orig {
                st.unique[i].failed = true;
                st.unique_failed += 1;
                continue;
            }
            let Ok(c) = CString::new(new) else {
                st.unique[i].failed = true;
                st.unique_failed += 1;
                continue;
            };
            let ptr = c.into_raw() as usize;
            if self.labels.set(label, ptr as *const u8) {
                st.unique[i].done = true;
                st.unique_done += 1;
            } else {
                st.unique[i].failed = true;
                st.unique_failed += 1;
            }
        }
        st.tries += 1;
        if !st.labels_logged && st.done == self.kept.len() {
            st.labels_logged = true;
            log(LogLevel::Info, &format!("done, all {} labels set", self.kept.len()));
        } else if !st.labels_logged && st.tries == 15 {
            let mut all: Vec<String> = Vec::new();
            for (i, (h, _)) in self.kept.iter().enumerate() {
                if !st.is_set[i] {
                    all.push(format!("{h:08X}"));
                }
            }
            log(
                LogLevel::Info,
                &format!(
                    "{}/{} labels set so far; missing ({}): {}",
                    st.done,
                    self.kept.len(),
                    all.len(),
                    all.join(" ")
                ),
            );
        } else if !st.labels_logged && st.tries % 50 == 0 && st.tries < 300 {
            log(
                LogLevel::Info,
                &format!("{}/{} labels set so far, still trying", st.done, self.kept.len()),
            );
        }
        if !st.unique_logged && st.unique_done + st.unique_failed == st.unique.len() {
            st.unique_logged = true;
            let mut not_found: Vec<String> = Vec::new();
            for u in &st.unique {
                if u.failed {
                    not_found.push(format!("{:08X}", u.label));
                }
            }
            log(
                LogLevel::Info,
                &format!(
                    "unique: {}/{} rewritten, {} token not matched: {}",
                    st.unique_done,
                    st.unique.len(),
                    st.unique_failed,
                    not_found.join(" ")
                ),
            );
        }
        if st.done == self.kept.len() && st.unique_logged {
            st.finished = true;
        }
        if st.tries >= 300 && !st.finished {
            let mut newly_failed = 0usize;
            for u in st.unique.iter_mut() {
                if !u.done && !u.failed {
                    u.failed = true;
                    newly_failed += 1;
                }
            }
            st.unique_failed += newly_failed;
            if !st.unique_logged {
                st.unique_logged = true;
                log(
                    LogLevel::Info,
                    &format!(
                        "unique: {}/{} rewritten, {} not loaded or token not matched",
                        st.unique_done,
                        st.unique.len(),
                        st.unique_failed
                    ),
                );
            }
            st.finished = true;
            log(
                LogLevel::Info,
                &format!(
                    "{} labels never loaded by the game, stopping retries (set + keep only)",
                    self.kept.len() - st.done
                ),
            );
        }
    }

    fn shutdown(&self) {}
}

declare_mod!(RealCarNames);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn norm_name_handles_umlauts_and_spaces() {
        assert_eq!(norm_name("  Übermacht  Cypher "), "ubermacht cypher");
        assert_eq!(norm_name("PEGASSI Tempesta"), "pegassi tempesta");
        assert_eq!(norm_name("Weiß"), "weiss");
    }
}
