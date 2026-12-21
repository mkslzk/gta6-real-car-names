//! Real Car Names — PengVIn native mod (ABI v1) that hands its `scripts/`
//! folder to VISE. All the text work is in `scripts/real_car_names.luau`.
//!
//! On load it also makes sure VISE allows enough text-label overrides: the
//! script sets 749 labels and VISE's default limit is 256. It raises
//! `text_label_max_overrides` in the VISE `vise.ini` (next to the VISE mod)
//! once; VISE reads that file at its own start, so one PengVIn restart is
//! needed the first time.

use std::fs;
use std::path::PathBuf;

use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use vise_bridge::ViseBridgeMod;

const NEEDED_OVERRIDES: u32 = 749;
const WANT_OVERRIDES: u32 = 1024;
const WANT_STORE_KIB: u32 = 512;

/// New vise.ini text with the override limit raised, or None when it is fine.
/// Keeps every other line; replaces an existing `text_label_max_overrides`
/// line, otherwise appends the keys under the `[vise]` section.
fn raise_ini(existing: &str) -> Option<String> {
    let mut current: Option<u32> = None;
    for line in existing.lines() {
        let t = line.trim();
        if let Some((k, v)) = t.split_once('=') {
            if k.trim() == "text_label_max_overrides" {
                current = v.trim().parse::<u32>().ok();
            }
        }
    }
    if current.unwrap_or(0) >= NEEDED_OVERRIDES {
        return None;
    }

    let mut out = String::new();
    let mut replaced = false;
    let mut has_store = false;
    let mut last_section = String::new();
    for line in existing.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            last_section = t.to_string();
        }
        if let Some((k, _)) = t.split_once('=') {
            if k.trim() == "text_label_max_overrides" {
                out.push_str(&format!("text_label_max_overrides = {WANT_OVERRIDES}\n"));
                replaced = true;
                continue;
            }
            if k.trim() == "text_label_store_kib" {
                has_store = true;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    if !replaced {
        if !last_section.starts_with("[vise]") {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str("[vise]\n");
        }
        out.push_str(&format!("text_label_max_overrides = {WANT_OVERRIDES}\n"));
    }
    if !has_store {
        out.push_str(&format!("text_label_store_kib = {WANT_STORE_KIB}\n"));
    }
    Some(out)
}

/// Raises VISE's text-label override limit in `mods/vise/vise.ini` when it is
/// missing or too small. Returns true when the file was changed.
fn ensure_vise_ini(host: &Host) -> bool {
    let mod_dir = PathBuf::from(host.mod_dir());
    let Some(mods_root) = mod_dir.parent() else {
        return false;
    };
    let path = mods_root.join("vise").join("vise.ini");
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let Some(updated) = raise_ini(&existing) else {
        return false;
    };

    if fs::create_dir_all(path.parent().unwrap_or(&path)).is_ok() && fs::write(&path, updated).is_ok() {
        host.log(
            LogLevel::Info,
            &format!(
                "real-car-names: set VISE text_label_max_overrides = {WANT_OVERRIDES} in {} - restart PengVIn once to apply",
                path.display()
            ),
        );
        return true;
    }
    host.log(
        LogLevel::Warn,
        &format!("real-car-names: could not update {}", path.display()),
    );
    false
}

struct RealCarNamesMod {
    bridge: ViseBridgeMod,
}

impl NativeMod for RealCarNamesMod {
    fn init(host: Host) -> Result<Self, String> {
        let _ = ensure_vise_ini(&host);
        Ok(Self {
            bridge: ViseBridgeMod::build(host, "real-car-names", None, None, Some("scripts"), None),
        })
    }

    fn register(&self, _host: Host) -> Result<(), String> {
        self.bridge.register_bridge();
        Ok(())
    }

    fn shutdown(&self) {
        self.bridge.shutdown_bridge();
    }
}

declare_mod!(RealCarNamesMod);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gets_vise_section() {
        let out = raise_ini("").unwrap();
        assert!(out.starts_with("[vise]\n"));
        assert!(out.contains("text_label_max_overrides = 1024\n"));
        assert!(out.contains("text_label_store_kib = 512\n"));
    }

    #[test]
    fn small_value_is_replaced_and_other_lines_kept() {
        let out = raise_ini("[vise]\nlog_level = info\ntext_label_max_overrides = 256\n").unwrap();
        assert!(out.contains("log_level = info\n"));
        assert!(out.contains("text_label_max_overrides = 1024\n"));
        assert!(!out.contains("= 256\n"));
        assert!(out.contains("text_label_store_kib = 512\n"));
    }

    #[test]
    fn big_enough_is_untouched() {
        let ini = "[vise]\ntext_label_max_overrides = 1024\n";
        assert!(raise_ini(ini).is_none());
        assert!(raise_ini("[vise]\ntext_label_max_overrides = 800\n").is_none());
    }

    #[test]
    fn key_is_added_under_vise_even_with_other_sections() {
        let out = raise_ini("[luau]\nmax_scripts = 64\n").unwrap();
        assert!(out.contains("[luau]\nmax_scripts = 64\n"));
        assert!(out.contains("[vise]\ntext_label_max_overrides = 1024\n"));
        assert!(out.contains("text_label_store_kib = 512\n"));
    }
}
