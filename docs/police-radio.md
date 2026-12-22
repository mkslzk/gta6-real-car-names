# Police radio names (v0.2.0) — research and analysis

## How the title's police radio works

From the LeonidaPedia police-radio dataset (built from the 1.0.2.1 game files):

- The dispatcher and field officers speak **pre-recorded sentences**: 1,067,536 clips, about 709 hours, in 512 large dispatcher banks and 529 small officer banks. Every clip is a whole sentence with its details already spoken; nothing is stitched from single words at runtime.
- Vehicle lines use a colour, a vehicle class (`van`, `classic sports car`, …) or a **make and model**: e.g. "Suspects last seen driving an orange Pegasi Tempesta." The name is part of the recording, so the **voice keeps saying the in-game name**.
- The title also keeps a **pool of callout phrases in memory** that builds the dispatch text: make+model names (with and without article), areas/counties/cities, crimes/suspect forms and phrases. In the 1.0.2.1 process it holds 388 phrases; 267 are vehicle phrases (226 make+model, 41 make only). The other 121 are places, areas, crimes and phrases (`using side streets.`, `Vice-Dale County`, `robbery suspect`, …).

The playable feature is therefore the dispatch text/caption side: rewriting the vehicle phrases in that pool. The recorded audio cannot be changed by a memory patch (matching audio would have to be synthesised per sentence).

## The pool layout (1.0.2.1)

Each pool entry is a 24-byte record:

| offset | bytes |
|---|---|
| 0..16 | one small string object of the title |
| 16..24 | zero (padding/trailer; used to validate a record) |

The title's string object is 16 bytes, **not** the standard 32-byte MSVC `std::string`:

- **short** (≤ 15 characters): characters in bytes 0..15, byte 15 = `0x80 | len` (sign bit set)
- **long**: `char*` at 0 (u64), `len` u16 at 8, `capacity` u16 at 10, tag `01 00 00 00` at 12..16 (byte 15 bit 7 clear). Long entries in the pool have `capacity = len + 1`.

The title's runtime proves this layout: `0x141a66930` (string append) tests `byte[15]` for the sign bit to pick inline vs. pointer mode; `0x14047eb00` (string copy-assign) does the same and copies `*(ptr)+oldlen` or the inline object when short.

## Why v0.0.13 crashed the title

v0.0.13 patched 257 pool entries once and crashed 2.5 minutes later. Core dump `75517` (coredumpctl on lab) and the shipped `vcruntime140.dll` show the exact chain:

1. `0x1423fc925` looks up a string in a table and calls `0x14047eb00` (string copy-assign) with that "string".
2. `0x14047eb00` read byte 15 = 0 → took it for a **long** string, so its pointer was `0x2065686373726f50` (ASCII `"Porsche "`) and its length `0x6f43` (ASCII `"Co"`, 28,483).
3. `0x141a66930` called `memcpy(dst=0x1bc18dff0, src="Porsche ", len=0x6f43)` → `vcruntime140!memcpy+0xb` `rep movsb` → access violation `0xc0000005`.

Cause: old `write_entry` wrote short replacements (`len <= 15`, e.g. `Porsche Comet` = 13 chars) as plain inline characters and zeroed the rest of the 16 bytes, leaving byte 15 = 0. The title then read the content as a long string. Writing short strings **with `0x80 | len` on byte 15** fixes the copy; the long layout stays pointer/len/cap/tag as before.

v0.2.0 `src/dispatch.rs` writes the corrected layout and has tests for it:
- short target: byte 15 == `0x80 | len`, reads back, counted as short;
- long target: pointer == leaked buffer, `len`, `cap = len + 1`, tag `01 00 00 00`;
- the old buggy bytes (`"Porsche Co"`, byte 15 = 0) are recognised as **not** a valid short string;
- table discovery + patch + idempotent second pass + language switch on a synthetic 24-byte table.

## Other mods

- **Real Brands** (SFXenzo, `.asi`, for the VODKA runner, `RealBrands_BySFXenzo_1-0-1.zip`): scans process memory with `VirtualQuery`/`ReadProcessMemory`, patches text objects in place when the new text fits or redirects pointers with `VirtualAlloc` memory, and does repeated passes; it has the same "police callouts/descriptions" goal (brand names; models optionally) and hit a crash with 2–3 character names (`BF`) when scanning raw memory. Our native PengVIn approach walks the phrase pool through the anchor phrase instead of scanning raw text, and keeps the pool's own record structure.
- **Real Car Names** (community VODKA/VISE mod): label only (no dispatch).

## Safety notes (PengVIn specifics)

- PengVIn's emulated C runtime (`pengvin-win32/src/crt.rs`) implements `malloc`/`free`/`realloc` with the host **libc** allocator, the same one Rust's `CString` uses; a pointer into our leaked buffer can therefore even be freed or reallocated by the title without crashing. (Buffers are still leaked on purpose; the title holds the pointer.)
- The pool appears some time after the mod loads; a worker thread retries with a 1.5 s throttle and searches only the writable `memfd:title ...` stores (same discovery as v0.0.13, now with fixed read/write).
- The worker never calls game code (no TEB needed). The script thread only publishes the selected language via an atomic.
- Re-apply: every second the worker checks the known entries; if one holds the source phrase again it writes the target, if one holds another language it writes the current language; if entries no longer hold a known phrase the pool moved and the worker rescans.
- Shutdown restores the original 16 bytes where the entry still holds one of our phrases.

## Counts generated (0.2.0)

- 388 phrases in the pool → 267 rewritten (226 make+model, 41 make only), 121 left untouched.
- Languages: de/en/pt-BR, short form only (make + model, no year/type), article `a`/`an` recomputed from the real make.
- Model names the 256-model table lacks (the title has more traffic vehicles) keep the in-game model name and get the real make (`a Benefactor Schafter` → `a Mercedes-Benz Schafter`).
- Missing model translations from the dispatch list are e.g. `Albany Cavalcade`, `Benefactor Schafter`, `Bravado Gauntlet`, `Karin Asterope`, `Willard` (make-only).
