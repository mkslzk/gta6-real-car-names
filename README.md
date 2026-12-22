# Real Car Names — for PengVIn (GTA VI 1.0.2.1)

Replaces the fictional vehicle **make** and **model** names of GTA VI with their real-world names — natively on PengVIn, as a single native mod (`.so`). **No VISE, no config file, no dependencies.**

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
| … | 55 makes, 256 models, **924 text labels** |

It changes the names everywhere the game shows them as text labels: the vehicle catalog (combined "Make Model" labels), the vehicle scanner, garage lists and HUD prompts.

This is the **PengVIn-native** counterpart of *Real Brands* (Vodka `.asi`), *Real Car Logos* (carswap `.dll`) and *Real Places* — those are for Windows runners.

## Requirements

- PengVIn (native Linux, 0.3.0 or newer — ABI v1 native mods)
- That's it. VISE is **not** needed.

## Install

### As a PengVIn source (recommended, builds from source)

In PengVIn: **Mods → Sources → add** `https://github.com/mkslzk/gta6-real-car-names` (or `.../tree/dev` for the dev branch), then install **Real Car Names** from the browser. The launcher clones the repo and builds it with cargo (`cargo build --release --locked -p real-car-names`); the `pengvin-mod` SDK is vendored in the repo.

### From the release ZIP

1. Download `real-car-names-v0.0.16.zip` from [Releases](../../releases/latest).
2. Extract the `real-car-names` folder into `~/.local/share/PengVIn/mods/`.
3. Switch **Real Car Names** on in the Launcher → Mods page.

No configuration needed. The mod log (`~/.local/share/PengVIn/mods/.pengvin/logs/gta6-real-car-names.log`) shows:

```
image at 0x140000000, text hooks resolved
924 labels wanted (924 built-in, 0 from overrides.txt)
done, all 924 labels set
```

The mod carries 924 labels: 68 of the original 963 are not resolvable in the running game (25 do not exist in the runtime text dump, 43 are copies whose text is already set through other labels) and are listed in `data/nonexistent.txt`; the build skips them. Since v0.0.15 the 29 vehicles whose pt-BR model text is empty (Toros, Dubsta, Itali RSX, Tempesta, …) also get their **model** labels through the model part of the English GTA name (Toros → Urus (2018), Dubsta → G-Klasse (2019), Itali RSX → SF90 Stradale (2019)); shared texts like Mustang or Corvette stay out.

## How it works

Vehicle names in the game are **text labels**: a label hash points to a text entry `{ vtable, words }`, and the UI reads `words` each time it shows the name. The mod does exactly what VISE's `_SET_TEXT_LABEL` does, just itself:

- finds the mapped GTA VI 1.0.2.1 image (PE base `0x140000000`, header/size/timestamp checked),
- resolves the text-label functions from the 1.0.2.1 patterns (`exists`, `lock`, `unlock`, `words_of`, `find_entry`, `get_words` — the same steps VISE's profile uses),
- on the title's **script thread** (its `tick`, where the game's TEB/`gs:` is valid): looks each label up with the game's own `find_entry` under its text lock and points `words` at our copy,
- re-applies them once a second if the game reloads its tables.

| Kind | Labels set | Example |
|---|---|---|
| make | 101 | `9F5DEAEA` Übermacht → BMW (2 of the 3 "Übermacht" labels; the third is not resolvable) |
| model | 527 | `832D816C` Pfister Comet S2 → Porsche 911 Turbo S Cabriolet (992, 2019) |
| combined | 296 | `0D9F285D` Pegassi Tempesta → Lamborghini Huracán (2014), `79E49649` Übermacht Cypher → BMW M2 (F87, 2015) |

Label hashes: [shyncf-source/gta6-runtime-hashes](https://github.com/shyncf-source/gta6-runtime-hashes) (`data/vehicles.tsv`, `data/texts.tsv`, Xbox 1.0.2.1, read from the running game). Vehicle list and English GTA names: `crates/pengvin-mod/src/vehicles.rs` from the PengVIn checkout. Labels are language-independent, so the mod works in every game language.

## Custom names (overrides.txt)

On first run the mod creates `overrides.txt` next to `libreal_car_names.so`:

```
# Own names: GTA name = real name
# Left: make, model or "Make Model" as in the game.
# Example: Pegassi Tempesta = Lamborghini Huracán
```

Add your own lines (one `GTA name = real name` per line, `#` comments), save, restart PengVIn.

- Left side: the in-game name — a make (`Pegassi`), a model (`Tempesta`, `Schafter S`) or the combined name (`Pegassi Tempesta`, `Ubermacht Cypher`). Case, umlauts and extra spaces don't matter (`Ubermacht` = `Übermacht`).
- Right side: any text (the game reads it as a plain C string; keep it short).
- Overrides beat the built-in table; unknown left sides are logged (`overrides.txt: N unknown names ignored`).
- The names the mod knows are the makes in `data/makes.csv` and the models in `data/models.csv` (plus their English GTA names).

## Data and rebuilding

The generated table is `src/labels.rs`. Edit the CSVs, not the file:

| File | Content |
|---|---|
| `data/makes.csv` | `make,real,confidence,note` — GTA make → real make |
| `data/models.csv` | `model,real,confidence,note` — GTA model id → real model, with year/generation (`!` at the end = no year appended) |
| `data/labels_extra.csv` | `hash,kind,source,real` — every extra label found in `texts.tsv` (make / model / combined), exported by `tools/export_labels.py` |
| `data/vehicles_full.tsv` | merged vehicle table (model, gta_name, category, label, make_label, make) |

```bash
python3 tools/export_labels.py   # re-scans texts.tsv for extra make/model/combined labels (needs data/texts.tsv)
python3 tools/build.py           # writes src/labels.rs, checks for hash conflicts
cargo build --release --locked -p real-car-names   # -> target/release/libreal_car_names.so
cargo test --release -p real-car-names             # unit tests
```

Real-life matches are community identifications (gtapoint.com, gtabites.com, thegta6map.com, GTA Wiki, gtabase, tracker.gg); Rockstar never names real cars. `confidence` marks how sure a match is (`high` / `medium`).

## Limits (v0.0.16)

- **Buckingham** is both a car and an aircraft make in GTA VI; its label maps to **Rolls-Royce**, so helicopters and jets from that make read "Rolls-Royce …" too (the Jubilee and Windsor Drop model labels are covered since v0.0.15 (Cullinan, Dawn)).
- Boats, aircraft, trains, trailers and industrial vehicles: makes are mapped where known, model names are left alone.
- Police callouts and description texts ("a Porsche Comet") are not changed.

## License and credits

- The native mod is **GPL-3.0-or-later** (it links `pengvin-mod`); the CSV data and the build tooling are **MIT**. See `LICENSE` and `THIRD-PARTY.md`.
- Credits: shyncf-source (runtime hashes), PengVIn contributors (`pengvin-mod` SDK), letilav0 (VISE — the hook steps for the 1.0.2.1 text labels are taken from its profile), and the community mapping sources above.

No game files are included. You need your own copy of the game. Offline single-player only.
