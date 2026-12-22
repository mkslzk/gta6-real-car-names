# Real Car Names — for PengVIn (version 1.0.2.1)

Replaces the fictional vehicle **make** and **model** names of the title with their real-world names — natively on PengVIn, as a single native mod (`.so`). **No VISE, no config file, no dependencies.**

| In-game | Real |
|---|---|
| Pegassi Tempesta | **Lamborghini Huracán (2014)** |
| Pegassi Infernus (1996) | **Lamborghini Diablo (1996)** |
| Granforma Zorrusso | **Italdesign Zerouno (2017)** |
| Piccia Furia | **Pininfarina Battista (2019)** |
| Truffade Thrax | **Bugatti Divo (2018)** |
| Progen Emerus | **McLaren Senna (2018)** |
| Pfister Comet S2 | **Porsche 911 Turbo S Cabriolet (992, 2019)** |
| Vapid Dominator | **Ford Mustang (S550, 2015)** |
| … | 55 makes, 256 models, **743 text labels**, 267 police callout phrases |

It changes the names everywhere the title shows them as text labels: the vehicle catalog (combined "Make Model" labels), the vehicle scanner, garage lists and HUD prompts — and the police dispatch callout phrases ("a Pegassi Tempesta" → "a Lamborghini Huracán").

## Three languages, three formats

The real names are available in **German, English and Brazilian Portuguese** and in **three formats**:

| Format | Example |
|---|---|
| Make + Model | Porsche 911 Turbo S Cabriolet |
| Make + Model (year) | Porsche 911 Turbo S Cabriolet (2019) |
| Make + Model (type, year) | Porsche 911 Turbo S Cabriolet (992, 2019) |

Settings live in the **Mod Menu** (PengVIn → Mods → Real Car Names):

- **Name language** — `Automatic (game language)`, `Deutsch`, `English`, `Português (Brasil)`. Automatic follows the title's language: German and Brazilian Portuguese are matched, every other language gets English. Changing the setting switches the names live.
- **Name format** — the three formats above (default: `Make + Model (type, year)`). Changing it also switches the names live.

Language matters only for a few parts of a name: `Mercedes-Benz G-Klasse` / `G-Class` / `Classe G` and generation markers `6. Gen` / `6th Gen` / `6ª geração`. The label hashes are the same in every language.

## Police radio names

The title keeps its police dispatch in its own pool of phrases (not text labels): vehicle names such as `a Pegassi Tempesta` or `Ubermacht Cypher`, plus places, crimes and phrases like `using side streets.`. The mod rewrites the vehicle phrases to their real names:

| In-game phrase | Real phrase |
|---|---|
| `a Pegassi Tempesta` | `a Lamborghini Huracán` |
| `Ubermacht Cypher` | `BMW M2` |
| `an Albany Devanity` | `a Cadillac Eldorado` |
| `a Willard` | `a Buick` |

- 267 phrases are covered: 226 with make and model, 41 with the make only. 121 phrases are places, crimes or other words and stay untouched.
- Callouts always use the short **Make + Model** form (no year, no type) and the **Name language** setting; the article `a`/`an` is recomputed for the real make (`an Obey Drafter` → `an Audi Drafter`).
- A vehicle whose model is not in the built-in table (the title has more traffic vehicles than listed models) keeps its in-game model name and gets the real make: `a Benefactor Schafter` → `a Mercedes-Benz Schafter`.
- The recorded dispatcher voice comes from the title's audio banks and keeps the in-game name; what the mod changes is the dispatch text the title builds from this phrase pool.

## Requirements

- PengVIn (native Linux, 0.3.0 or newer — ABI v1 native mods)
- That's it. VISE is **not** needed.

## Install

### As a PengVIn source (recommended, builds from source)

In PengVIn: **Mods → Sources → add** `https://github.com/mkslzk/gta6-real-car-names` (or `.../tree/dev` for the dev branch), then install **Real Car Names** from the browser. The launcher clones the repository and builds it with cargo (`cargo build --release --locked`); the `pengvin-mod` SDK is vendored there.

### From the release ZIP

1. Download `real-car-names-v0.2.0.zip` from [Releases](../../releases/latest).
2. Extract the `real-car-names` folder into `~/.local/share/PengVIn/mods/`.
3. Switch **Real Car Names** on in the Launcher → Mods page.

No configuration needed. The mod log (`~/.local/share/PengVIn/mods/.pengvin/logs/gta6-real-car-names.log`) shows:

```
image at 0x140000000, text hooks resolved
743 labels wanted (743 built-in, 0 from overrides.txt)
dispatch: 267 callout phrases found
done, all 743 labels set (language en, format Make + Model (type, year))
dispatch: 267 callout phrases patched (language en)
```

The table carries 743 labels: 56 make, 366 model and 321 combined "Make Model" labels. Single-word text matches are accepted only for hashes the vehicle table itself names (`label` / `make_label`), so generic interface words keep their text. 68 labels the running title never resolves are skipped.

## How it works

Vehicle names in the title are **text labels**: a label hash points to a text entry `{ vtable, words }`, and the UI reads `words` each time it shows the name. The mod does exactly what VISE's `_SET_TEXT_LABEL` does, just itself:

- finds the mapped 1.0.2.1 image (PE base `0x140000000`, header/size/timestamp checked) from `/proc/self/maps` (device mappings skipped),
- resolves the text-label functions from the 1.0.2.1 patterns (`exists`, `lock`, `unlock`, `words_of`, `find_entry`, `get_words` — the same steps VISE's profile uses; the `E8` call opcodes are verified),
- on the title's **script thread** (its `tick`, where the game's TEB/`gs:` is valid): looks each label up with the game's own `find_entry` under its text lock and points `words` at our copy,
- re-applies them once a second if the game reloads its tables,
- reads `LOCALIZATION::GET_CURRENT_LANGUAGE` every 5 seconds when the language setting is `Automatic`.

| Kind | Labels | Example |
|---|---|---|
| make | 56 | `9F5DEAEA` Übermacht → BMW |
| model | 366 | `832D816C` Pfister Comet S2 → Porsche 911 Turbo S Cabriolet |
| combined | 321 | `0D9F285D` Pegassi Tempesta → Lamborghini Huracán (2014) |

Police dispatch phrases live in a **separate pool of raw strings** in the title's heap (`memfd:title ...`, not text labels): 24-byte records whose first 16 bytes are one of the title's small string objects — either inline text with `0x80 | len` in byte 15 (up to 15 characters) or a pointer with `len`/`capacity` at bytes 8..12. A worker thread (plain memory, no game calls) finds the pool through the `a Pegassi Tempesta` phrase and its string pointer, patches the vehicle phrases, and re-applies them once a second so a rebuilt pool gets the names again. Getting byte 15 wrong made the title read a short replacement as a long string and crash in `memcpy`; the layout is covered by tests.

Label hashes: [shyncf-source/gta6-runtime-hashes](https://github.com/shyncf-source/gta6-runtime-hashes) (its vehicles and texts tables, read from the running title). Vehicle list and English in-game names: PengVIn's own vehicle list. Labels are language-independent, so the same hashes carry every language.

## Custom names (overrides.txt)

On first run the mod creates `overrides.txt` in its data directory (the mod's data folder inside PengVIn's mods directory):

```
# Own names: in-game name = real name
# Left: make, model or "Make Model" as in the game.
# Example: Pegassi Tempesta = Lamborghini Huracán
```

Add your own lines (one `in-game name = real name` per line, `#` comments), save, restart PengVIn.

- Left side: the in-game name — a make (`Pegassi`), a model (`Tempesta`, `Schafter S`) or the combined name (`Pegassi Tempesta`, `Ubermacht Cypher`). Case, umlauts and extra spaces don't matter (`Ubermacht` = `Übermacht`).
- Right side: any text (the game reads it as a plain C string; keep it short). An override replaces the name in every language and every format.
- Overrides beat the built-in table; unknown left sides are logged (`overrides.txt: N unknown names ignored`).
- Stored in the mod's data directory, so mod updates do not overwrite them.

## Limits (v0.2.0)

- **Buckingham** is both a car and an aircraft make in the title; its label maps to **Rolls-Royce**, so helicopters and jets from that make read "Rolls-Royce …" too (the Jubilee and Windsor Drop model labels are covered: Cullinan, Dawn).
- Boats, aircraft, trains, trailers and industrial vehicles: makes are mapped where known, model names are left alone.
- Police dispatch: the recorded radio voice still speaks the in-game names; the dispatch phrases the title shows are rewritten. Vehicles missing from the built-in model table keep their in-game model name in callouts (make only).
- `overrides.txt` applies to the text labels; dispatch phrases follow the built-in table.

## Data and rebuilding

The label table (`src/labels.rs`) is generated. The CSV lists (makes, models, extra labels), the text dump and the generator scripts live in the development repository (not in this package):
`https://github.com/mkslzk/gta6-real-car-names`

Real-life matches are community identifications (gtapoint.com, gtabites.com, thegta6map.com, gtabase, tracker.gg, community wikis); the publisher never names real cars. `confidence` marks how sure a match is (`high` / `medium`).

## License and credits

- The native mod is **GPL-3.0-or-later** (it links `pengvin-mod`); see `LICENSE`. The CSV data and the build tooling in the development repository are **MIT**.
- Credits: shyncf-source (runtime hashes), PengVIn contributors (`pengvin-mod` SDK), letilav0 (VISE — the hook steps for the 1.0.2.1 text labels are taken from its profile), and the community mapping sources above.

No game files are included. You need your own copy of the title. Offline single-player only.
