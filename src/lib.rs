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
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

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
    _labels: Arc<TextLabels>,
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

        let labels_thread = labels.clone();
        thread::spawn(move || {
            let total = kept.len();
            let mut is_set = vec![false; total];
            let mut done = 0usize;
            let mut tries = 0u32;
            while done < total {
                if text::stopping() {
                    return;
                }
                for (i, (h, words)) in kept.iter().enumerate() {
                    if !is_set[i] && labels_thread.set(*h, *words as *const u8) {
                        is_set[i] = true;
                        done += 1;
                    }
                }
                tries += 1;
                if done == total {
                    break;
                }
                if tries == 15 {
                    log(
                        LogLevel::Info,
                        &format!("{done}/{total} labels set so far, still trying ({total} wanted)"),
                    );
                } else if tries % 50 == 0 {
                    log(
                        LogLevel::Info,
                        &format!("{done}/{total} labels set so far, still trying"),
                    );
                }
                thread::sleep(Duration::from_secs(2));
            }
            log(LogLevel::Info, &format!("done, all {total} labels set"));
            loop {
                if text::stopping() {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
                labels_thread.keep();
            }
        });

        Ok(Self { _labels: labels })
    }

    fn register(&self, _host: Host) -> Result<(), String> {
        Ok(())
    }

    fn shutdown(&self) {
        text::STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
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
