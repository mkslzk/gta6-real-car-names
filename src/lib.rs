//! Real Car Names — PengVIn native mod (ABI v1).
//!
//! Replaces the game's vehicle make/model text labels with their real-world
//! names (Pegassi Tempesta -> Lamborghini Huracán). It sets the labels itself,
//! the way VISE does: look the label up with the game's own `find_entry` under
//! its text lock and point the entry's words at our copy. No VISE, no slot
//! limit, no config file.
//!
//! Settings (Mod Menu): name language (automatic = the game language, German,
//! English, Brazilian Portuguese) and name format (make + model, with year,
//! with type and year). Own names: `overrides.txt` in the mod's data directory
//! (one `in-game name = real name` per line, `#` comments).
//!
//! The police dispatch callout phrases ("a Pegassi Tempesta") are a separate
//! pool of raw strings in the title's heap; `dispatch` rewrites the vehicle
//! ones to the short real name in the selected language (no year/type).

mod dispatch;
mod labels;
mod pe;
mod text;

use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};

use text::TextLabels;

static LOG_HOST: OnceLock<Host> = OnceLock::new();

/// Language slots in the generated table: de, en, pt-BR.
const LANG_DE: usize = 0;
const LANG_EN: usize = 1;
const LANG_PT: usize = 2;
const LANG_NAMES: [&str; 3] = ["de", "en", "pt-BR"];

/// Mod-menu choices.
const LANG_CHOICES: [&str; 4] = [
    "Automatic (game language)",
    "Deutsch",
    "English",
    "Português (Brasil)",
];
const FORMAT_CHOICES: [&str; 3] = [
    "Make + Model",
    "Make + Model (year)",
    "Make + Model (type, year)",
];
const FORMAT_DEFAULT: u32 = 2;

/// Hash of `LOCALIZATION::GET_CURRENT_LANGUAGE` from the 1.0.2.1 profile.
const LANG_NATIVE_FALLBACK: u64 = 0x397C_A033_246E_825A;

fn log(level: LogLevel, msg: &str) {
    match LOG_HOST.get() {
        Some(h) => h.log(level, msg),
        None => eprintln!("real-car-names: {msg}"),
    }
}

fn override_dir(host: &Host) -> PathBuf {
    let d = host.data_dir();
    if d.is_empty() {
        PathBuf::from(host.mod_dir())
    } else {
        PathBuf::from(d)
    }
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

/// Reads `overrides.txt` (`in-game name = Real name`, `#` comments) and returns
/// (label, words) pairs for the names it knows.
fn read_overrides(dir: &Path) -> Vec<(u32, String)> {
    let _ = fs::create_dir_all(dir);
    let path = dir.join("overrides.txt");
    let Ok(text) = fs::read_to_string(&path) else {
        let _ = fs::write(
            &path,
            "# Own names: in-game name = real name\n# Left: make, model or \"Make Model\" as in the game.\n# Example: Pegassi Tempesta = Lamborghini Huracán\n",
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

struct KeptLabel {
    hash: u32,
    /// [language: de, en, pt-BR][format] -> leaked C string as an address (the game keeps the pointer)
    words: [[usize; 3]; 3],
}

struct RealCarNames {
    host: Host,
    labels: Arc<TextLabels>,
    kept: Vec<KeptLabel>,
    lang_cfg: AtomicU32,
    format_cfg: AtomicU32,
    state: Mutex<TickState>,
}

struct TickState {
    is_set: Vec<bool>,
    done: usize,
    acc: f64,
    tries: u32,
    finished: bool,
    /// The (language, format) the labels currently point at.
    target: (usize, usize),
    lang_native: u64,
    lang_poll_acc: f64,
    game_lang: usize,
    lang_logged_fail: bool,
}

fn joaat(s: &str) -> u32 {
    let mut h: u32 = 0;
    for b in s.bytes() {
        let b = b.to_ascii_lowercase();
        h = h.wrapping_add(b as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

/// Maps the game's `GET_CURRENT_LANGUAGE` value (a language number or a
/// joaat hash of the language code) to one of our language slots.
fn lang_from_raw(raw: u64) -> usize {
    let v = raw as u32;
    if v <= 12 {
        return match v {
            2 => LANG_DE,
            5 => LANG_PT,
            _ => LANG_EN,
        };
    }
    for (code, lang) in [
        ("de", LANG_DE),
        ("de-de", LANG_DE),
        ("pt", LANG_PT),
        ("pt-br", LANG_PT),
        ("pt-pt", LANG_PT),
        ("br", LANG_PT),
    ] {
        if joaat(code) == v {
            return lang;
        }
    }
    LANG_EN
}

impl RealCarNames {
    /// The language and format the labels should show now (settings first,
    /// automatic language polls the game every 5 seconds).
    fn desired(&self, st: &mut TickState, dt: f64) -> (usize, usize) {
        let cfg = self.host.config();
        let lang_id = self.lang_cfg.load(Ordering::Acquire);
        let lang_sel = if lang_id != 0 { cfg.get_choice(lang_id) } else { 0 };
        let lang = match lang_sel {
            1 => LANG_DE,
            2 => LANG_EN,
            3 => LANG_PT,
            _ => self.game_lang(st, dt),
        };
        let fmt_id = self.format_cfg.load(Ordering::Acquire);
        let fmt = if fmt_id != 0 {
            cfg.get_choice(fmt_id).min(2) as usize
        } else {
            FORMAT_DEFAULT as usize
        };
        (lang, fmt)
    }

    fn game_lang(&self, st: &mut TickState, dt: f64) -> usize {
        st.lang_poll_acc += dt;
        if st.lang_poll_acc < 5.0 {
            return st.game_lang;
        }
        st.lang_poll_acc = 0.0;
        if st.lang_native == 0 {
            return st.game_lang;
        }
        let natives = self.host.natives();
        if !natives.on_script_thread() {
            return st.game_lang;
        }
        // SAFETY: called on the title's script thread, hash resolved from the host.
        let Some([raw]) = (unsafe { natives.call::<1>(st.lang_native, &[]) }) else {
            if !st.lang_logged_fail {
                st.lang_logged_fail = true;
                log(
                    LogLevel::Warn,
                    "LOCALIZATION::GET_CURRENT_LANGUAGE failed; automatic language stays English until it answers",
                );
            }
            return st.game_lang;
        };
        st.game_lang = lang_from_raw(raw);
        st.game_lang
    }
}

impl NativeMod for RealCarNames {
    fn init(host: Host) -> Result<Self, String> {
        let _ = LOG_HOST.set(host);
        let img = pe::find_image().ok_or("title image not found in this process")?;
        let hooks = pe::resolve_text_hooks(&img)?;
        log(
            LogLevel::Info,
            &format!("image at {:#x}, text hooks resolved", img.base),
        );
        let labels = Arc::new(TextLabels::new(&img, &hooks));

        let dir = override_dir(&host);
        let overrides = read_overrides(&dir);
        let override_count = overrides.len();

        // Every built-in label gets all nine word variants (3 languages x 3 formats).
        let mut kept: Vec<KeptLabel> = Vec::with_capacity(labels::LABELS.len() + override_count);
        let mut by_hash: HashMap<u32, usize> = HashMap::new();
        for entry in labels::LABELS {
            let mut words = [[0usize; 3]; 3];
            for (li, langs) in entry.words.iter().enumerate() {
                for (vi, text) in langs.iter().enumerate() {
                    let c = CString::new(*text)
                        .map_err(|_| format!("label {:08X} contains a NUL byte", entry.hash))?;
                    words[li][vi] = c.into_raw() as usize;
                }
            }
            by_hash.insert(entry.hash, kept.len());
            kept.push(KeptLabel { hash: entry.hash, words });
        }
        for (hash, words) in overrides {
            let c = CString::new(words)
                .map_err(|_| format!("override for {hash:08X} contains a NUL byte"))?;
            let ptr = c.into_raw() as usize;
            let all = [[ptr; 3]; 3];
            match by_hash.get(&hash) {
                Some(&i) => kept[i].words = all,
                None => {
                    by_hash.insert(hash, kept.len());
                    kept.push(KeptLabel { hash, words: all });
                }
            }
        }
        log(
            LogLevel::Info,
            &format!(
                "{} labels wanted ({} built-in, {override_count} from overrides.txt)",
                kept.len(),
                labels::LABELS.len()
            ),
        );

        dispatch::start();

        let natives = host.natives();
        let lang_native = natives
            .resolve("LOCALIZATION::GET_CURRENT_LANGUAGE")
            .or_else(|| natives.exists(LANG_NATIVE_FALLBACK).then_some(LANG_NATIVE_FALLBACK))
            .unwrap_or(0);
        if lang_native == 0 {
            log(
                LogLevel::Warn,
                "LOCALIZATION::GET_CURRENT_LANGUAGE not found; automatic language falls back to English",
            );
        }

        let n = kept.len();
        Ok(Self {
            host,
            labels,
            kept,
            lang_cfg: AtomicU32::new(0),
            format_cfg: AtomicU32::new(0),
            state: Mutex::new(TickState {
                is_set: vec![false; n],
                done: 0,
                acc: 0.0,
                tries: 0,
                finished: false,
                target: (usize::MAX, usize::MAX),
                lang_native,
                lang_poll_acc: 5.0,
                game_lang: LANG_EN,
                lang_logged_fail: false,
            }),
        })
    }

    fn register(&self, host: Host) -> Result<(), String> {
        let cfg = host.config();
        let lang_id = cfg
            .register_choice(
                "language",
                "Name language",
                "Language of the real names. Automatic follows the game language (German and Brazilian Portuguese, English otherwise).",
                &LANG_CHOICES,
                0,
                None,
                0,
            )
            .ok_or_else(|| "failed to register the 'language' setting".to_owned())?;
        self.lang_cfg.store(lang_id, Ordering::Release);
        let format_id = cfg
            .register_choice(
                "format",
                "Name format",
                "How much detail the names show: make + model, with the year, or with type and year.",
                &FORMAT_CHOICES,
                FORMAT_DEFAULT,
                None,
                0,
            )
            .ok_or_else(|| "failed to register the 'format' setting".to_owned())?;
        self.format_cfg.store(format_id, Ordering::Release);
        Ok(())
    }

    /// Runs on the title's script thread - the only thread where the game's
    /// text lookup can be called (it reads the thread's TEB through gs:).
    fn tick(&self, _frame: u32, dt: f64, _player_ready: bool) {
        let mut st = self.state.lock().unwrap();
        let want = self.desired(&mut st, dt);
        dispatch::set_language(want.0);
        if !st.finished {
            st.acc += dt;
            if st.acc < 0.25 {
                return;
            }
            st.acc = 0.0;
            if st.target != want {
                st.target = want;
                for v in st.is_set.iter_mut() {
                    *v = false;
                }
                st.done = 0;
            }
            let (lang, fmt) = want;
            for (i, lw) in self.kept.iter().enumerate() {
                if !st.is_set[i] && self.labels.set(lw.hash, lw.words[lang][fmt] as *const u8) {
                    st.is_set[i] = true;
                    st.done += 1;
                }
            }
            st.tries += 1;
            if st.done == self.kept.len() {
                st.finished = true;
                log(
                    LogLevel::Info,
                    &format!(
                        "done, all {} labels set (language {}, format {})",
                        self.kept.len(),
                        LANG_NAMES[lang],
                        FORMAT_CHOICES[fmt]
                    ),
                );
            } else if st.tries == 15 {
                let mut missing: Vec<String> = Vec::new();
                for (i, lw) in self.kept.iter().enumerate() {
                    if !st.is_set[i] {
                        missing.push(format!("{:08X}", lw.hash));
                    }
                }
                log(
                    LogLevel::Info,
                    &format!(
                        "{}/{} labels set so far; missing ({}): {}",
                        st.done,
                        self.kept.len(),
                        missing.len(),
                        missing.join(" ")
                    ),
                );
            } else if st.tries % 50 == 0 && st.tries < 300 {
                log(
                    LogLevel::Info,
                    &format!(
                        "{}/{} labels set so far, still trying",
                        st.done,
                        self.kept.len()
                    ),
                );
            }
            if st.tries >= 300 && !st.finished {
                st.finished = true;
                log(
                    LogLevel::Info,
                    &format!(
                        "{} labels never loaded by the game, stopping retries (set + keep only)",
                        self.kept.len() - st.done
                    ),
                );
            }
        } else {
            if st.target != want {
                st.target = want;
                let (lang, fmt) = want;
                for lw in &self.kept {
                    self.labels.set(lw.hash, lw.words[lang][fmt] as *const u8);
                }
                log(
                    LogLevel::Info,
                    &format!(
                        "switched to language {}, format {}",
                        LANG_NAMES[lang], FORMAT_CHOICES[fmt]
                    ),
                );
            }
            st.acc += dt;
            if st.acc < 1.0 {
                return;
            }
            st.acc = 0.0;
            self.labels.keep();
        }
    }

    fn shutdown(&self) {
        dispatch::restore();
        if self.host.natives().on_script_thread() {
            self.labels.restore_all();
            log(LogLevel::Info, "overrides removed on unload");
        } else {
            log(
                LogLevel::Info,
                "unload off the script thread: labels stay until restart",
            );
        }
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

    #[test]
    fn language_numbers_and_codes_map_to_tables() {
        assert_eq!(lang_from_raw(0), LANG_EN);
        assert_eq!(lang_from_raw(2), LANG_DE);
        assert_eq!(lang_from_raw(5), LANG_PT);
        assert_eq!(lang_from_raw(11), LANG_EN);
        assert_eq!(lang_from_raw(joaat("de") as u64), LANG_DE);
        assert_eq!(lang_from_raw(joaat("pt-br") as u64), LANG_PT);
        assert_eq!(lang_from_raw(joaat("en") as u64), LANG_EN);
        assert_eq!(joaat(""), 0);
    }
}
