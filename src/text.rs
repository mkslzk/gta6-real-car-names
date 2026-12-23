//! Text-label overrides, done the way VISE does it: look a label up with the
//! game's own `find_entry` under its text lock and point the entry's words at
//! our copy. No VISE needed, no slot limit.

use std::ffi::c_void;
use std::sync::Mutex;

use crate::pe::{Image, TextHooks};

pub const ANY_TABLE: u64 = 0xFFFF_FFFF_0000_0000;

#[repr(C)]
struct TextEntry {
    vtable: *const *const c_void,
    words: *const u8,
}

type LockFn = unsafe extern "win64" fn(*mut c_void);
type FindEntryFn = unsafe extern "win64" fn(*mut u64, u32, bool, *mut c_void) -> *mut TextEntry;

pub struct TextLabels {
    lock: LockFn,
    unlock: LockFn,
    find_entry: FindEntryFn,
    lock_obj: *mut c_void,
    get_words: *const c_void,
    state: Mutex<Vec<Slot>>,
}

// SAFETY: the game function pointers and lock object are process-wide and valid for the
// whole session; state is behind a Mutex and game memory is only touched under the game's lock.
unsafe impl Send for TextLabels {}
unsafe impl Sync for TextLabels {}

struct Slot {
    label: u32,
    ours: *const u8,
    original: *const u8,
}

impl TextLabels {
    pub fn new(img: &Image, hooks: &TextHooks) -> Self {
        let at = |rva: u32| -> *const c_void { (img.base + rva as u64) as *const c_void };
        Self {
            // SAFETY: the RVAs were resolved from the 1.0.2.1 hook pattern and checked.
            lock: unsafe { std::mem::transmute::<*const c_void, LockFn>(at(hooks.lock)) },
            unlock: unsafe { std::mem::transmute::<*const c_void, LockFn>(at(hooks.unlock)) },
            find_entry: unsafe {
                std::mem::transmute::<*const c_void, FindEntryFn>(at(hooks.find_entry))
            },
            lock_obj: (img.base + hooks.text_lock as u64) as *mut c_void,
            get_words: at(hooks.get_words),
            state: Mutex::new(Vec::new()),
        }
    }

    /// The label's entry, looked up now under the game's lock. `default` when the
    /// label is not loaded or not a plain text entry.
    fn with_entry<T>(&self, label: u32, f: impl FnOnce(*mut TextEntry) -> T, default: T) -> T {
        let mut sel: u64 = ANY_TABLE;
        // SAFETY: game calls are made under the game's own text lock, as VISE does.
        unsafe {
            (self.lock)(self.lock_obj);
            let entry = (self.find_entry)(&mut sel, label, true, std::ptr::null_mut());
            let out = if !entry.is_null() {
                let vt = (*entry).vtable;
                if !vt.is_null() && *vt.add(1) == self.get_words {
                    f(entry)
                } else {
                    default
                }
            } else {
                default
            };
            (self.unlock)(self.lock_obj);
            out
        }
    }

    /// Points `label` at `words` (a NUL-terminated string kept alive by the
    /// caller). Returns true when the label was found and set. Calling it again
    /// for the same label swaps our words in place (language / format change).
    /// A known slot is updated even when the label is not loaded right now, so
    /// a later table reload keeps the new words.
    pub fn set(&self, label: u32, words: *const u8) -> bool {
        let mut state = self.state.lock().unwrap();
        let existing = state.iter().position(|s| s.label == label);
        let applied = self.with_entry(
            label,
            |entry| {
                unsafe {
                    let current = (*entry).words;
                    let original = match existing {
                        Some(i) if state[i].ours == current => state[i].original,
                        _ => current,
                    };
                    (*entry).words = words;
                    match existing {
                        Some(i) => {
                            state[i].original = original;
                            state[i].ours = words;
                        }
                        None => state.push(Slot { label, ours: words, original }),
                    }
                }
                true
            },
            false,
        );
        if let Some(i) = existing.filter(|_| !applied) {
            state[i].ours = words;
        }
        applied
    }

    /// Re-applies every override whose words the game replaced (table reload)
    /// and keeps trying labels that are not loaded right now.
    pub fn keep(&self) {
        let labels: Vec<(u32, *const u8)> = {
            let state = self.state.lock().unwrap();
            state.iter().map(|s| (s.label, s.ours)).collect()
        };
        for (label, ours) in labels {
            let mut state = self.state.lock().unwrap();
            let Some(i) = state.iter().position(|s| s.label == label) else { continue };
            self.with_entry(
                label,
                |entry| unsafe {
                    if (*entry).words != ours {
                        state[i].original = (*entry).words;
                        (*entry).words = ours;
                    }
                },
                (),
            );
        }
    }

    /// Puts the game's own words back and forgets every override (unload).
    pub fn restore_all(&self) {
        let slots: Vec<(u32, *const u8, *const u8)> = {
            let state = self.state.lock().unwrap();
            state.iter().map(|s| (s.label, s.ours, s.original)).collect()
        };
        for (label, ours, original) in slots {
            self.with_entry(
                label,
                |entry| unsafe {
                    if (*entry).words == ours {
                        (*entry).words = original;
                    }
                },
                (),
            );
        }
        self.state.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    static ENTRY_ADDR: AtomicUsize = AtomicUsize::new(0);
    static LABEL: AtomicU32 = AtomicU32::new(0);

    unsafe extern "win64" fn fake_lock(_: *mut c_void) {}
    unsafe extern "win64" fn fake_unlock(_: *mut c_void) {}
    unsafe extern "win64" fn fake_get_words() {}

    unsafe extern "win64" fn fake_find_entry(
        _sel: *mut u64,
        label: u32,
        _exists: bool,
        _res: *mut c_void,
    ) -> *mut TextEntry {
        if label != LABEL.load(Ordering::SeqCst) {
            return std::ptr::null_mut();
        }
        ENTRY_ADDR.load(Ordering::SeqCst) as *mut TextEntry
    }

    #[test]
    fn keep_stays_active_and_set_swaps_words() {
        static GAME: &[u8] = b"game\0";
        static FIRST: &[u8] = b"first\0";
        static SECOND: &[u8] = b"second\0";

        let vtable: Box<[*const c_void; 2]> =
            Box::new([std::ptr::null(), fake_get_words as *const c_void]);
        let vtable_ptr: *const *const c_void = Box::leak(vtable).as_ptr();
        let entry = Box::leak(Box::new(TextEntry { vtable: vtable_ptr, words: GAME.as_ptr() }));
        let label = 0x1234_5678;
        LABEL.store(label, Ordering::SeqCst);
        ENTRY_ADDR.store(entry as *mut TextEntry as usize, Ordering::SeqCst);

        let labels = TextLabels {
            lock: fake_lock,
            unlock: fake_unlock,
            find_entry: fake_find_entry,
            lock_obj: std::ptr::null_mut(),
            get_words: fake_get_words as *const c_void,
            state: Mutex::new(Vec::new()),
        };

        assert!(labels.set(label, FIRST.as_ptr()));
        assert_eq!(entry.words, FIRST.as_ptr());

        // keep() must not disable the slot and must re-apply after a table reload.
        labels.keep();
        entry.words = GAME.as_ptr();
        labels.keep();
        assert_eq!(entry.words, FIRST.as_ptr());
        labels.keep();
        entry.words = GAME.as_ptr();
        labels.keep();
        assert_eq!(entry.words, FIRST.as_ptr());

        // A language or format change points the same label at new words.
        assert!(labels.set(label, SECOND.as_ptr()));
        assert_eq!(entry.words, SECOND.as_ptr());
        entry.words = GAME.as_ptr();
        labels.keep();
        assert_eq!(entry.words, SECOND.as_ptr());

        // A switch while the label is not loaded updates the slot too, so a
        // table reload afterwards does not bring the old words back.
        entry.words = GAME.as_ptr();
        LABEL.store(0, Ordering::SeqCst);
        assert!(!labels.set(label, FIRST.as_ptr()));
        LABEL.store(label, Ordering::SeqCst);
        assert_eq!(entry.words, GAME.as_ptr());
        labels.keep();
        assert_eq!(entry.words, FIRST.as_ptr());

        // restore_all() puts the game's own words back.
        labels.restore_all();
        assert_eq!(entry.words, GAME.as_ptr());

        ENTRY_ADDR.store(0, Ordering::SeqCst);
        LABEL.store(0, Ordering::SeqCst);
    }
}
