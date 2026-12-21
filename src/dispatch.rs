//! Police dispatch strings.
//!
//! The title keeps its own string pool for police dispatch (not text labels):
//! callouts like "a Pegassi Tempesta", plain names like "Ubermacht Cypher",
//! plus places ("Vice-Dale County") and crimes ("robbery suspect").
//!
//! Entries are 24 bytes: a long string is { ptr, (len+1)<<16 | len | 1<<32, 0 };
//! a short string (up to 15 bytes) sits inline in the first 16 bytes.
//!
//! We find the table through a known callout string and the pointer to it, then
//! point every vehicle-name entry at our real name (no year, see `labels::DISPATCH`).

use std::ffi::CString;
use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::labels;

const ENTRY: usize = 24;
const ANCHOR: &str = "a Pegassi Tempesta";

struct Dispatch {
    entries: Vec<usize>,
    region: (usize, usize),
}

static DISPATCH: Mutex<Option<Dispatch>> = Mutex::new(None);
static FOUND: AtomicUsize = AtomicUsize::new(0);

/// 0 until the dispatch table was found, then the number of patched strings.
pub fn status() -> usize {
    FOUND.load(Ordering::Relaxed)
}

/// Watches for the dispatch table (it appears some time after the mod loads)
/// and keeps the strings patched. Runs on its own thread: it only reads and
/// writes plain memory, no game code, so no TEB is needed.
pub fn spawn() {
    thread::spawn(|| {
        loop {
            if FOUND.load(Ordering::Relaxed) == 0 {
                let n = find_and_patch();
                if n > 0 {
                    FOUND.store(n, Ordering::Relaxed);
                }
            } else {
                keep();
            }
            thread::sleep(Duration::from_millis(1500));
        }
    });
}

fn regions() -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if let Ok(maps) = fs::read_to_string("/proc/self/maps") {
        for line in maps.lines() {
            if !line.contains("memfd:title") {
                continue;
            }
            let mut it = line.split_whitespace();
            let range = it.next().unwrap_or("");
            let perms = it.next().unwrap_or("");
            if !perms.starts_with("rw") {
                continue;
            }
            let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
            let a = usize::from_str_radix(a, 16).unwrap_or(0);
            let b = usize::from_str_radix(b, 16).unwrap_or(0);
            if b > a && b - a >= (1 << 28) {
                out.push((a, b));
            }
        }
    }
    out
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let last = hay.len() - needle.len();
    let mut i = 0;
    while i <= last {
        if hay[i] == first && &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_ptr(hay: &[u8], val: u64) -> Option<usize> {
    let needle = val.to_le_bytes();
    find_sub(hay, &needle)
}

fn read_entry(addr: usize, region: (usize, usize)) -> Option<String> {
    let (lo, hi) = region;
    if addr < lo || addr + ENTRY > hi {
        return None;
    }
    let p = addr as *const u8;
    let q0 = unsafe { *(p as *const u64) };
    let q1 = unsafe { *(p.add(8) as *const u64) };
    let q2 = unsafe { *(p.add(16) as *const u64) };
    if q2 != 0 {
        return None;
    }
    if (q0 as usize) >= lo && (q0 as usize) + 1 < hi && (q1 >> 32) == 1 {
        let len = (q1 & 0xFFFF) as usize;
        let len1 = ((q1 >> 16) & 0xFFFF) as usize;
        if len1 == len + 1 && len > 0 && len <= 200 {
            let s = unsafe { std::slice::from_raw_parts(q0 as *const u8, len) };
            if let Ok(t) = std::str::from_utf8(s) {
                return Some(t.to_string());
            }
        }
    }
    let s = unsafe { std::slice::from_raw_parts(p, 16) };
    let end = s.iter().position(|&b| b == 0).unwrap_or(16);
    if end > 0 && s[..end].iter().all(|&b| (32..127).contains(&b)) {
        if let Ok(t) = std::str::from_utf8(&s[..end]) {
            return Some(t.to_string());
        }
    }
    None
}

fn write_entry(addr: usize, new: &str) {
    let p = addr as *mut u8;
    let bytes = new.as_bytes();
    if bytes.len() <= 15 {
        // short string: inline, 16 bytes, zero padded
        unsafe {
            std::ptr::write_bytes(p, 0, 16);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            *(p.add(16) as *mut u64) = 0;
        }
    } else {
        let c = CString::new(new).unwrap();
        let ptr = c.into_raw() as u64;
        unsafe {
            *(p as *mut u64) = ptr;
            *(p.add(8) as *mut u64) = (((bytes.len() as u64) + 1) << 16) | (bytes.len() as u64) | (1 << 32);
            *(p.add(16) as *mut u64) = 0;
        }
    }
}

fn target(cur: &str) -> Option<&'static str> {
    labels::DISPATCH
        .binary_search_by(|(k, _)| (*k).cmp(cur))
        .ok()
        .map(|i| labels::DISPATCH[i].1)
}

/// Finds the dispatch table and points its vehicle names at our strings.
/// Returns the number of entries the table has (0 = table not found).
pub fn find_and_patch() -> usize {
    for region in regions() {
        let (lo, hi) = region;
        let data = unsafe { std::slice::from_raw_parts(lo as *const u8, hi - lo) };
        let needle = format!("{ANCHOR}\0");
        let Some(off) = find_sub(data, needle.as_bytes()) else {
            continue;
        };
        let str_addr = (lo + off) as u64;
        let Some(ptro) = find_ptr(data, str_addr) else {
            continue;
        };
        let mut entry = lo + ptro;
        if read_entry(entry, region).as_deref() != Some(ANCHOR) {
            continue;
        }
        // walk back to the start of the table, then forward through all entries
        let mut start = entry;
        for _ in 0..10_000 {
            if start < lo + ENTRY || read_entry(start - ENTRY, region).is_none() {
                break;
            }
            start -= ENTRY;
        }
        let mut entries = Vec::new();
        entry = start;
        while entries.len() < 10_000 && read_entry(entry, region).is_some() {
            entries.push(entry);
            entry += ENTRY;
        }
        let mut changed = 0usize;
        for &e in &entries {
            if let Some(cur) = read_entry(e, region) {
                if let Some(t) = target(&cur) {
                    if t != cur {
                        write_entry(e, t);
                        changed += 1;
                    }
                }
            }
        }
        *DISPATCH.lock().unwrap() = Some(Dispatch { entries, region });
        return changed;
    }
    0
}

/// Re-applies the replacements (the title may rebuild its strings).
pub fn keep() {
    let guard = DISPATCH.lock().unwrap();
    let Some(d) = guard.as_ref() else {
        return;
    };
    for &e in &d.entries {
        if let Some(cur) = read_entry(e, d.region) {
            if let Some(t) = target(&cur) {
                if t != cur {
                    write_entry(e, t);
                }
            }
        }
    }
}
