//! Police dispatch callout phrases.
//!
//! The title keeps its own pool of callout phrases (not text labels): vehicle
//! names such as "a Pegassi Tempesta" and "Ubermacht Cypher", plus places,
//! crimes and phrases. The pool entries are 24-byte records whose first 16
//! bytes are one of the title's small strings:
//!
//! * short: bytes 0..15 hold the characters, byte 15 is `0x80 | len`
//! * long:  pointer @0 (u64), len @8 (u16), capacity @10 (u16),
//!          tag `01 00 00 00` @12..16
//!
//! The first attempt (v0.0.13) wrote short replacements as bare characters
//! with byte 15 left at 0, so the title read them as long strings (pointer =
//! the first 8 characters, length = the next two) and crashed in `memcpy`
//! when it copied one. `write_target` now always sets the short flag; the
//! tests check that a written short string reads back as short.
//!
//! A worker thread scans the title memory for the pool and keeps the vehicle
//! names patched (the title may rebuild its tables). It only reads and writes
//! plain memory, never calls game code, so it needs no TEB. The script thread
//! (`tick`) publishes the current language here.

use std::ffi::CString;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use pengvin_mod::LogLevel;

use crate::labels;

/// Table stride: the string object (16 bytes) plus 8 zero bytes.
const ENTRY: usize = 24;
/// One of the title's small string objects.
const STR: usize = 16;
/// A long callout phrase, used to find the pool and its string pointers.
const ANCHOR: &str = "a Pegassi Tempesta";

struct Found {
    addr: usize,
    /// Index into `labels::DISPATCH` (the phrase's key).
    key: usize,
    /// The 16 bytes the string object had before we touched it (for restore).
    orig: [u8; STR],
}

static FOUND: Mutex<Vec<Found>> = Mutex::new(Vec::new());
static WANT_LANG: AtomicU8 = AtomicU8::new(1);
static STARTED: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicUsize = AtomicUsize::new(0);
static POINTERS: OnceLock<Vec<[usize; 3]>> = OnceLock::new();

/// The language slot (0 de, 1 en, 2 pt-BR) the callouts should show.
pub fn set_language(lang: usize) {
    WANT_LANG.store(lang.min(2) as u8, Ordering::Relaxed);
}

/// NUL-terminated copies of every replacement (leaked on purpose; the title
/// keeps pointers into them).
fn pointers() -> &'static Vec<[usize; 3]> {
    POINTERS.get_or_init(|| {
        labels::DISPATCH
            .iter()
            .map(|(_, words)| {
                let mut out = [0usize; 3];
                for (i, w) in words.iter().enumerate() {
                    let c = CString::new(*w).expect("built-in dispatch phrase has a NUL");
                    out[i] = c.into_raw() as usize;
                }
                out
            })
            .collect()
    })
}

/// Called once from `init`.
pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = pointers();
    thread::spawn(worker);
}

/// The title's writable memory stores (the heap lives in `memfd:title ...`).
fn title_regions() -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Ok(maps) = fs::read_to_string("/proc/self/maps") else {
        return out;
    };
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
        // The pools live in the big heap stores; small mappings are noise.
        if b > a && b - a >= (1 << 28) {
            out.push((a, b));
        }
    }
    out
}

/// Every readable mapping, to validate string pointers before dereferencing.
fn readable_regions() -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Ok(maps) = fs::read_to_string("/proc/self/maps") else {
        return out;
    };
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let range = it.next().unwrap_or("");
        let perms = it.next().unwrap_or("");
        if !perms.starts_with('r') {
            continue;
        }
        let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
        let a = usize::from_str_radix(a, 16).unwrap_or(0);
        let b = usize::from_str_radix(b, 16).unwrap_or(0);
        if b > a {
            out.push((a, b));
        }
    }
    out
}

fn readable(ptr: usize, len: usize, regions: &[(usize, usize)]) -> bool {
    let Some(end) = ptr.checked_add(len) else {
        return false;
    };
    regions.iter().any(|&(a, b)| ptr >= a && end <= b)
}

/// Reads one small string object; `None` if the bytes do not look like one.
fn read_string(addr: usize, regions: &[(usize, usize)]) -> Option<String> {
    if addr == 0 || !readable(addr, STR, regions) {
        return None;
    }
    let flag = unsafe { *((addr + 15) as *const u8) };
    if flag & 0x80 != 0 {
        // Short: inline at the object, length in the flag byte.
        let len = (flag & 0x7f) as usize;
        if len > 15 {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(addr as *const u8, len) };
        return std::str::from_utf8(bytes).ok().map(str::to_owned);
    }
    // Long: pointer @0, length @8 (u16), capacity @10 (u16).
    let ptr = unsafe { *(addr as *const u64) } as usize;
    let len = unsafe { *((addr + 8) as *const u16) } as usize;
    let cap = unsafe { *((addr + 10) as *const u16) } as usize;
    if len == 0 || len > 200 || cap < len || cap > 4096 {
        return None;
    }
    if !readable(ptr, len, regions) {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len) };
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// Writes one callout phrase; the long buffer comes from `pointers()`.
fn write_target(addr: usize, key: usize, lang: usize) {
    let text = labels::DISPATCH[key].1[lang];
    let bytes = text.as_bytes();
    let p = addr as *mut u8;
    if bytes.len() <= 15 {
        // Short form: inline text and the short flag `0x80 | len` on byte 15.
        unsafe {
            std::ptr::write_bytes(p, 0, STR);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            std::ptr::write_volatile(p.add(15), 0x80 | bytes.len() as u8);
        }
    } else {
        let ptr = pointers()[key][lang] as u64;
        unsafe {
            std::ptr::write_volatile(p as *mut u64, ptr);
            std::ptr::write_volatile(p.add(8) as *mut u16, bytes.len() as u16);
            std::ptr::write_volatile(p.add(10) as *mut u16, (bytes.len() + 1) as u16);
            std::ptr::write_volatile(p.add(12) as *mut u32, 1);
        }
    }
}

fn key_index(text: &str) -> Option<usize> {
    labels::DISPATCH
        .binary_search_by(|(k, _)| (*k).cmp(text))
        .ok()
}

fn find_sub(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() || from + needle.len() > hay.len() {
        return None;
    }
    let first = needle[0];
    let last = hay.len() - needle.len();
    let mut i = from;
    while i <= last {
        if hay[i] == first && &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_ptr(hay: &[u8], val: u64, from: usize) -> Option<usize> {
    find_sub(hay, &val.to_le_bytes(), from)
}

/// Validates one table record: a string object followed by 8 zero bytes.
fn is_entry(addr: usize, hi: usize, regions: &[(usize, usize)]) -> bool {
    if addr + ENTRY > hi {
        return false;
    }
    let trailer = unsafe { *((addr + 16) as *const u64) };
    trailer == 0 && read_string(addr, regions).is_some()
}

/// Walks the callout table around the anchor and returns its vehicle entries.
fn discover_in(title: &[(usize, usize)], regions: &[(usize, usize)]) -> Vec<Found> {
    let mut needle = ANCHOR.as_bytes().to_vec();
    needle.push(0);
    for &(lo, hi) in title {
        if hi <= lo || hi - lo < needle.len() + ENTRY {
            continue;
        }
        // The mapping is readable per `title_regions`; the slices below stay in it.
        let data = unsafe { std::slice::from_raw_parts(lo as *const u8, hi - lo) };

        let mut str_from = 0usize;
        while let Some(off) = find_sub(data, &needle, str_from) {
            str_from = off + 1;
            let str_addr = (lo + off) as u64;

            // The string object holds a pointer to the characters; find it.
            let mut ptr_from = 0usize;
            while let Some(ptro) = find_ptr(data, str_addr, ptr_from) {
                ptr_from = ptro + 1;
                let candidate = lo + ptro;
                if read_string(candidate, regions).as_deref() != Some(ANCHOR) {
                    continue;
                }
                // Back to the start of the table, then forward through it.
                let mut start = candidate;
                let mut back = 0;
                while start >= lo + ENTRY
                    && back < 10_000
                    && is_entry(start - ENTRY, hi, regions)
                {
                    start -= ENTRY;
                    back += 1;
                }
                let mut out = Vec::new();
                let mut a = start;
                let mut n = 0;
                while n < 10_000 && is_entry(a, hi, regions) {
                    if let Some(text) = read_string(a, regions) {
                        if let Some(key) = key_index(&text) {
                            let mut orig = [0u8; STR];
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    a as *const u8,
                                    orig.as_mut_ptr(),
                                    STR,
                                );
                            }
                            out.push(Found { addr: a, key, orig });
                        }
                    }
                    a += ENTRY;
                    n += 1;
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }
    Vec::new()
}

struct Applied {
    patched: usize,
    ok: usize,
    stale: usize,
}

/// One pass over the known entries: (re)writes phrases that show the source
/// text or another language, counts the rest.
fn apply_pass(list: &[Found], lang: usize, regions: &[(usize, usize)]) -> Applied {
    let mut out = Applied {
        patched: 0,
        ok: 0,
        stale: 0,
    };
    for f in list {
        let Some(cur) = read_string(f.addr, regions) else {
            out.stale += 1;
            continue;
        };
        let (source, words) = labels::DISPATCH[f.key];
        if cur == words[lang] {
            out.ok += 1;
            continue;
        }
        if cur == source || words.contains(&cur.as_str()) {
            write_target(f.addr, f.key, lang);
            out.patched += 1;
        } else {
            out.stale += 1;
        }
    }
    out
}

const LANG_NAMES: [&str; 3] = ["de", "en", "pt-BR"];

fn worker() {
    let mut last_scan = Instant::now() - Duration::from_secs(2);
    let mut last_lang = u8::MAX;
    let mut not_found_logged = false;
    let started = Instant::now();

    loop {
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        let lang = (WANT_LANG.load(Ordering::Relaxed) as usize).min(2);
        let mut list = FOUND.lock().unwrap();

        // The callout pool appears some time after the mod loads. Scan for it
        // while it is unknown (throttled: the scan walks the big title stores).
        if list.is_empty() && last_scan.elapsed() >= Duration::from_millis(1500) {
            drop(list);
            let title = title_regions();
            let fresh = if title.is_empty() {
                Vec::new()
            } else {
                let regions = readable_regions();
                discover_in(&title, &regions)
            };
            list = FOUND.lock().unwrap();
            last_scan = Instant::now();
            if !fresh.is_empty() {
                crate::log(
                    LogLevel::Info,
                    &format!("dispatch: {} callout phrases found", fresh.len()),
                );
                *list = fresh;
                last_lang = u8::MAX;
            } else if !not_found_logged
                && list.is_empty()
                && started.elapsed() >= Duration::from_secs(20)
            {
                not_found_logged = true;
                crate::log(
                    LogLevel::Warn,
                    "dispatch: callout table not found (police radio names stay as they are)",
                );
            }
        }

        if !list.is_empty() {
            let regions = readable_regions();
            let res = apply_pass(&list, lang, &regions);
            if res.stale > 0 {
                // The objects no longer hold a known phrase: the pool moved or
                // was rebuilt. Drop the list and scan again on a later pass.
                list.clear();
                last_scan = Instant::now();
                last_lang = u8::MAX;
            } else {
                let n = res.ok + res.patched;
                STATUS.store(n, Ordering::Relaxed);
                if last_lang != lang as u8 {
                    let what = if last_lang == u8::MAX {
                        "patched"
                    } else {
                        "switched to"
                    };
                    crate::log(
                        LogLevel::Info,
                        &format!(
                            "dispatch: {n} callout phrases {what} language {}",
                            LANG_NAMES[lang]
                        ),
                    );
                    last_lang = lang as u8;
                }
            }
        }
        drop(list);
        thread::sleep(Duration::from_millis(1000));
    }
}

/// Restores the original string objects (best effort, on mod unload) and stops
/// the worker.
pub fn restore() {
    STOP.store(true, Ordering::Relaxed);
    let list = FOUND.lock().unwrap();
    let regions = readable_regions();
    let mut n = 0usize;
    for f in list.iter() {
        let Some(cur) = read_string(f.addr, &regions) else {
            continue;
        };
        let (source, words) = labels::DISPATCH[f.key];
        if cur == source || words.contains(&cur.as_str()) {
            unsafe {
                std::ptr::copy_nonoverlapping(f.orig.as_ptr(), f.addr as *mut u8, STR);
            }
            n += 1;
        }
    }
    if n > 0 {
        crate::log(
            LogLevel::Info,
            &format!("dispatch: {n} callout phrases restored"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The title classifies a string by the sign bit of byte 15: 1 = short
    /// (inline), 0 = long (pointer, length u16 @8). The v0.0.13 crash came
    /// from writing a short replacement without that bit.
    fn looks_short(obj: &[u8; STR]) -> bool {
        // volatile: the object is written through a raw address, the optimizer
        // must not read the pre-write bytes here
        (unsafe { std::ptr::read_volatile(&obj[15]) } & 0x80) != 0
    }

    fn short_target() -> (usize, usize) {
        labels::DISPATCH
            .iter()
            .enumerate()
            .find_map(|(i, (_, words))| {
                words
                    .iter()
                    .position(|w| w.len() <= 15)
                    .map(|l| (i, l))
            })
            .expect("a short target exists")
    }

    fn long_target() -> (usize, usize) {
        labels::DISPATCH
            .iter()
            .enumerate()
            .find_map(|(i, (_, words))| {
                words
                    .iter()
                    .position(|w| w.len() > 15)
                    .map(|l| (i, l))
            })
            .expect("a long target exists")
    }

    #[test]
    fn short_target_sets_the_short_flag_and_reads_back() {
        let buf = [0u8; STR];
        let (i, lang) = short_target();
        let target = labels::DISPATCH[i].1[lang];
        let regions = readable_regions();
        let addr = buf.as_ptr() as usize;
        write_target(addr, i, lang);
        assert!(
            looks_short(&buf),
            "short target must set byte 15 to 0x80|len: {buf:02x?}"
        );
        assert_eq!(
            unsafe { std::ptr::read_volatile(&buf[15]) },
            0x80 | target.len() as u8
        );
        assert_eq!(read_string(addr, &regions).as_deref(), Some(target));
    }

    #[test]
    fn long_target_uses_the_pointer_layout() {
        let buf = [0u8; STR];
        let (i, lang) = long_target();
        let target = labels::DISPATCH[i].1[lang];
        let addr = buf.as_ptr() as usize;
        let regions = readable_regions();
        write_target(addr, i, lang);
        assert!(!looks_short(&buf));
        let ptr = u64::from_le_bytes(buf[0..8].try_into().unwrap());
        assert_eq!(ptr as usize, pointers()[i][lang]);
        let len = u16::from_le_bytes(buf[8..10].try_into().unwrap()) as usize;
        let cap = u16::from_le_bytes(buf[10..12].try_into().unwrap()) as usize;
        assert_eq!(len, target.len());
        assert_eq!(cap, len + 1);
        assert_eq!(&buf[12..16], &[1, 0, 0, 0]);
        assert_eq!(read_string(addr, &regions).as_deref(), Some(target));
    }

    #[test]
    fn table_discovery_patches_and_switches_language() {
        // A fake table in one buffer: anchor phrase (long), one short phrase,
        // one non-vehicle phrase and zero padding around it.
        let mut mem = vec![0u8; 4096];
        let base = mem.as_ptr() as usize;
        let anchor = ANCHOR.as_bytes();
        mem[512..512 + anchor.len()].copy_from_slice(anchor);
        let anchor_addr = (base + 512) as u64;

        let o0 = 128usize;
        mem[o0..o0 + 8].copy_from_slice(&anchor_addr.to_le_bytes());
        mem[o0 + 8..o0 + 10].copy_from_slice(&(anchor.len() as u16).to_le_bytes());
        mem[o0 + 10..o0 + 12].copy_from_slice(&((anchor.len() + 1) as u16).to_le_bytes());
        mem[o0 + 12..o0 + 16].copy_from_slice(&[1, 0, 0, 0]);

        let o1 = o0 + ENTRY;
        let s1 = b"a Willard";
        assert!(s1.len() <= 15);
        mem[o1..o1 + s1.len()].copy_from_slice(s1);
        mem[o1 + 15] = 0x80 | s1.len() as u8;

        let o2 = o0 + 2 * ENTRY;
        let s2 = b"using side";
        mem[o2..o2 + s2.len()].copy_from_slice(s2);
        mem[o2 + 15] = 0x80 | s2.len() as u8;

        let title = [(base, base + mem.len())];
        let regions = readable_regions();
        let found = discover_in(&title, &regions);
        assert_eq!(found.len(), 2, "two vehicle phrases expected");
        assert_eq!(found[0].addr, base + o0);
        assert_eq!(found[1].addr, base + o1);

        // Patch with English, then check idempotence and the language switch.
        let en = 1usize;
        let first = apply_pass(&found, en, &regions);
        assert_eq!(first.stale, 0);
        assert_eq!(first.patched + first.ok, 2);
        let again = apply_pass(&found, en, &regions);
        assert_eq!(again.patched, 0, "second pass is idempotent");
        assert_eq!(again.ok, 2);
        for f in &found {
            assert_eq!(
                read_string(f.addr, &regions).as_deref(),
                Some(labels::DISPATCH[f.key].1[en])
            );
        }

        let de = 0usize;
        let switched = apply_pass(&found, de, &regions);
        assert_eq!(switched.stale, 0);
        for f in &found {
            let t = labels::DISPATCH[f.key].1[de];
            assert_eq!(read_string(f.addr, &regions).as_deref(), Some(t));
            if t.len() <= 15 {
                assert_eq!(
                    unsafe { std::ptr::read_volatile(&mem[f.addr - base + 15]) },
                    0x80 | t.len() as u8
                );
            }
        }
    }

    #[test]
    fn reading_a_short_string_without_the_flag_is_not_short() {
        // The old buggy bytes ("Porsche Co", byte 15 = 0) must NOT read as a
        // short string; the title treats them as a long pointer instead.
        let mut obj = [0u8; STR];
        obj[..10].copy_from_slice(b"Porsche Co");
        assert!(!looks_short(&obj));
        let regions = readable_regions();
        assert_eq!(read_string(obj.as_ptr() as usize, &regions), None);
    }
}
