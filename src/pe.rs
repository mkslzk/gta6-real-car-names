//! Finds the loaded title image (reported by the PengVIn host) and the
//! text-label functions in it (same hook steps as VISE's 1.0.2.1 profile).

use pengvin_mod::Host;

pub const IMAGE_SIZE: u64 = 184_995_840;
pub const COFF_TIMESTAMP: u32 = 0x6AF7_83D4;

pub struct Image {
    pub base: u64,
    pub size: u64,
}

/// A pattern byte: Some(value) or None for a wildcard.
pub type PatByte = Option<u8>;

pub fn parse_pattern(text: &str) -> Vec<PatByte> {
    text.split_whitespace()
        .map(|tok| {
            if tok == "?" || tok == "??" {
                None
            } else {
                Some(u8::from_str_radix(tok, 16).expect("pattern hex"))
            }
        })
        .collect()
}

/// The loaded title image: base, size and PE timestamp come from the host,
/// which owns the mapping. No /proc/self/maps scan or pointer probing.
pub fn find_image(host: &Host) -> Option<Image> {
    let base = host.title_base() as u64;
    let size = host.title_image_size() as u64;
    if base == 0 || size == 0 {
        return None;
    }
    if host.title_timestamp() != COFF_TIMESTAMP || size != IMAGE_SIZE {
        return None;
    }
    Some(Image { base, size })
}

impl Image {
    pub fn bytes(&self) -> &'static [u8] {
        // SAFETY: the image is mapped readable for its whole size in this process.
        unsafe { std::slice::from_raw_parts(self.base as *const u8, self.size as usize) }
    }

    /// Finds every match of `pat` in the image, returns RVAs.
    pub fn scan(&self, pat: &[PatByte]) -> Vec<u32> {
        let data = self.bytes();
        let mut out = Vec::new();
        if pat.is_empty() || pat.len() > data.len() {
            return out;
        }
        let first = pat.iter().position(|b| b.is_some()).unwrap_or(0);
        let first_val = pat[first].unwrap();
        let mut i = 0usize;
        let end = data.len() - pat.len();
        while i <= end {
            // fast skip to the next first concrete byte
            match data[i + first..=end + first].iter().position(|&b| b == first_val) {
                Some(off) => i += off,
                None => break,
            }
            if i > end {
                break;
            }
            let mut ok = true;
            for (k, pb) in pat.iter().enumerate() {
                if pb.is_some_and(|v| data[i + k] != v) {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push(i as u32);
                i += 1;
            } else {
                i += 1;
            }
        }
        out
    }

    /// The rel32 target at RVA `at`: at + 4 + disp32.
    pub fn rel32_target(&self, at: u32) -> Option<u32> {
        let data = self.bytes();
        let at = at as usize;
        if at + 4 > data.len() {
            return None;
        }
        let disp = i32::from_le_bytes(data[at..at + 4].try_into().ok()?);
        let target = at as i64 + 4 + disp as i64;
        if target <= 0 || target as u64 >= self.size {
            return None;
        }
        Some(target as u32)
    }

    /// The rel32 target of an `E8` call whose displacement starts at RVA `at`.
    pub fn call32_target(&self, at: u32) -> Option<u32> {
        let data = self.bytes();
        if at == 0 || data.get((at - 1) as usize).copied() != Some(0xE8) {
            return None;
        }
        self.rel32_target(at)
    }

    pub fn matches_at(&self, rva: u32, pat: &[PatByte]) -> bool {
        let data = self.bytes();
        let rva = rva as usize;
        if rva + pat.len() > data.len() {
            return false;
        }
        pat.iter()
            .enumerate()
            .all(|(k, pb)| pb.is_none_or(|v| data[rva + k] == v))
    }
}

/// The text-label function RVAs resolved from the 1.0.2.1 hook steps.
pub struct TextHooks {
    pub text_lock: u32,
    pub lock: u32,
    pub unlock: u32,
    pub find_entry: u32,
    pub get_words: u32,
}

const P_EXISTS: &str = "56 57 53 48 83 EC 30 48 8D 3D ?? ?? ?? ?? 89 CE 48 89 F9 E8 ?? ?? ?? ?? 48 B8 00 00 00 00 FF FF FF FF";
const P_LOCK_EXPECT: &str = "41 57 41 56 56 57 55 53 48 83 EC 28 8B 69 1C 48";
const P_UNLOCK_EXPECT: &str = "48 8B 01 FF 49 10 75 ?? 49 B8 00 00 00 00 FF FF";
const P_GET_WORDS: &str = "48 8B 41 08 C5 F8 57 C0 49 89 40 18 C4 C1 78 11 00 66 41 C7 40 10 00 00 48 83 79 08 00 0F 95 C0 C3";

fn single(img: &Image, pat: &str, name: &str) -> Result<u32, String> {
    let p = parse_pattern(pat);
    let hits = img.scan(&p);
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(format!("{name}: pattern not found")),
        n => Err(format!("{name}: pattern matches {n} places")),
    }
}

pub fn resolve_text_hooks(img: &Image) -> Result<TextHooks, String> {
    let exists = single(img, P_EXISTS, "exists")?;
    // `lea reg, [rip+disp]`: the displacement sits at `rel`, no call opcode.
    let from_lea = |base: u32, rel: u32, name: &str| -> Result<u32, String> {
        img.rel32_target(base + rel)
            .ok_or_else(|| format!("{name}: rel32 target outside the image"))
    };
    // `E8 rel32`: the opcode must sit at `rel - 1`, the displacement at `rel`.
    let from_call = |base: u32, rel: u32, expect: &str, name: &str| -> Result<u32, String> {
        let at = base
            .checked_add(rel)
            .ok_or_else(|| format!("{name}: rel32 offset overflows"))?;
        let target = img
            .call32_target(at)
            .ok_or_else(|| format!("{name}: E8 call or rel32 target not at +{rel:#x}"))?;
        if !expect.is_empty() && !img.matches_at(target, &parse_pattern(expect)) {
            return Err(format!("{name}: expected bytes differ"));
        }
        Ok(target)
    };
    // words_of is detoured by PengVIn itself (CText::Get patches its first 7 bytes;
    // the E8 call to find_entry at +0x0C stays intact), and find_entry is detoured by
    // VISE when it runs. Both are still the right addresses (the detours pass
    // through to the original), so no expect check on them - same as VISE does.
    let text_lock = from_lea(exists, 0x0A, "text_lock")?;
    let lock = from_call(exists, 0x14, P_LOCK_EXPECT, "lock")?;
    let words_of = from_call(exists, 0x30, "", "words_of")?;
    let unlock = from_call(exists, 0x3E, P_UNLOCK_EXPECT, "unlock")?;
    let find_entry = from_call(words_of, 0x0D, "", "find_entry")?;
    let get_words = single(img, P_GET_WORDS, "get_words")?;
    Ok(TextHooks { text_lock, lock, unlock, find_entry, get_words })
}
