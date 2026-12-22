//! Text-label overrides, done the way VISE does it: look a label up with the
//! game's own `find_entry` under its text lock and point the entry's words at
//! our copy. No VISE needed, no slot limit.

use std::ffi::{c_char, c_void, CStr};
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
    base: u64,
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
    active: bool,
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
            base: img.base,
            state: Mutex::new(Vec::new()),
        }
    }

    /// The label's entry, looked up now under the game's lock. None when the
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

    /// The label's current text, read under the game's lock. None when the
    /// label is not loaded or not a plain text entry.
    pub fn get(&self, label: u32) -> Option<String> {
        self.with_entry(
            label,
            |entry| unsafe {
                let p = (*entry).words;
                if p.is_null() {
                    return None;
                }
                Some(CStr::from_ptr(p as *const c_char).to_string_lossy().into_owned())
            },
            None,
        )
    }

    /// Points `label` at `words` (a NUL-terminated string kept alive by the
    /// caller). Returns true when the label was found and set.
    pub fn set(&self, label: u32, words: *const u8) -> bool {
        let mut state = self.state.lock().unwrap();
        let existing = state.iter().position(|s| s.label == label && s.active);
        let ok = self.with_entry(
            label,
            |entry| {
                unsafe {
                    let current = (*entry).words;
                    let original = match existing.and_then(|i| {
                        let s = &state[i];
                        (s.ours == current).then_some(s.original)
                    }) {
                        Some(orig) => orig,
                        None => current,
                    };
                    (*entry).words = words;
                    if let Some(i) = existing {
                        state[i].original = original;
                        state[i].ours = words;
                    } else {
                        state.push(Slot { label, ours: words, original, active: true });
                    }
                }
                true
            },
            false,
        );
        ok
    }

    /// Re-applies every active override whose words the game replaced (table
    /// reload) and drops labels that are gone.
    pub fn keep(&self) {
        let labels: Vec<(u32, *const u8)> = {
            let state = self.state.lock().unwrap();
            state.iter().filter(|s| s.active).map(|s| (s.label, s.ours)).collect()
        };
        for (label, ours) in labels {
            let mut state = self.state.lock().unwrap();
            let Some(i) = state.iter().position(|s| s.label == label && s.active) else { continue };
            let mut gone = false;
            self.with_entry(
                label,
                |entry| unsafe {
                    if (*entry).words != ours {
                        state[i].original = (*entry).words;
                        (*entry).words = ours;
                    }
                },
                {
                    gone = true;
                },
            );
            if gone {
                state[i].active = false;
            }
        }
    }

    pub fn base(&self) -> u64 {
        self.base
    }
}
