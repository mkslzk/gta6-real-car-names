# Real Car Names — for PengVIn (GTA VI 1.0.2.1)

Replaces the fictional vehicle **make** and **model** names of GTA VI with their real-world names — natively on PengVIn, as a VISE Luau script inside a regular PengVIn launcher mod.

| In-game | Real |
|---|---|
| Pegassi Tempesta | **Lamborghini Huracán** |
| Pegassi Infernus (1996) | **Lamborghini Diablo (1996)** |
| Granforma Zorrusso | **Italdesign Zerouno** |
| Piccia Furia | **Pininfarina Battista** |
| Truffade Thrax | **Bugatti Divo** |
| Progen Emerus | **McLaren Senna** |
| Pfister Comet S2 | **Porsche 911 (992)** |
| Vapid Dominator | **Ford Mustang** |
| Grotti Cheetah (1995) | **Ferrari Testarossa** |
| … | 55 makes, 256 models, 321 combined labels = **963 text labels**, each real model with its year/generation (e.g. Corvette C8 (2020), Ram 1500 (2. Gen, 1995)) |

It changes the names everywhere the game shows them as text labels: the vehicle catalog (combined "Make Model" labels), the vehicle scanner, garage lists and HUD prompts.

This is the **PengVIn-native** counterpart of *Real Brands* (Vodka `.asi`), *Real Car Logos* (carswap `.dll`) and *Real Places* — those are for Windows runners. This one is a VISE Luau script with a tiny native bridge so it can be toggled in the PengVIn launcher.

## Requirements

- PengVIn (native Linux, unstable channel), game build **1.0.2.1**
- **VISE** installed and enabled
- Rust/cargo when installing from source (the PengVIn Mod Browser builds the mod itself)

## Install

### As a PengVIn source (recommended, builds from source)

In PengVIn: **Mods → Sources → add** `https://github.com/mkslzk/gta6-real-car-names`, then install
**Real Car Names** from the browser. The launcher clones the repo and builds it with cargo
(`cargo build --release --locked -p real-car-names`); `sdk/pengvin-mod` and `vise-bridge` are
vendored in the repo, so nothing else is needed.

### From the release ZIP

1. Download `real-car-names-v0.0.3.zip` from [Releases](../../releases/latest).
2. Extract the `real-car-names` folder into `~/.local/share/PengVIn/mods/`.

### First start

1. Start PengVIn once. On load the mod raises VISE's text-label limit in
   `~/.local/share/PengVIn/mods/vise/vise.ini` (749 labels; VISE's default is 256) and logs
   `real-car-names: set VISE text_label_max_overrides = 1024 in … - restart PengVIn once to apply`.
2. Restart PengVIn once (VISE reads `vise.ini` at its own start), then switch **Real Car Names**
   on in the Launcher → Mods page.

No manual config edit is needed — the mod writes the `vise.ini` keys itself. If a VISE mod update
replaces `vise.ini`, the next start raises the limit again.

The VISE log (`~/.local/share/PengVIn/mods/.pengvin/logs/vise.log`) shows:

```
real_car_names: loaded, 140 make + 502 model + 321 combined labels (719 names), 0 overrides
real_car_names: done, all 963 labels set
```

**Toggle off:** switch it off in the Launcher. Labels already set stay until the game exits (VISE restores the game's words on restart). Restart the game to get the original names back.

## How it works

The game shows vehicle names as **text labels** (a joaat hash → words). VISE's `VISE::_SET_TEXT_LABEL` native points a label at a mod's own words; VISE re-applies them about once a second if the game reloads its tables. The script sets three groups and retries missing labels every 3 seconds (some tables load later):

| Group | Labels | Example |
|---|---|---|
| `MAKES` | 140 | `9F5DEAEA` Übermacht → BMW (all three "Übermacht" labels) |
| `MODELS` | 502 | `1044926F` Tempesta → Huracán |
| `FULLS` | 321 | `0D9F285D` Pegassi Tempesta → Lamborghini Huracán, `79E49649` Übermacht Cypher → BMW M2 |

Label hashes: [shyncf-source/gta6-runtime-hashes](https://github.com/shyncf-source/gta6-runtime-hashes) (`data/vehicles.tsv`, `data/texts.tsv`, Xbox 1.0.2.1, read from the running game). Vehicle list and English GTA names: `crates/pengvin-mod/src/vehicles.rs` from the PengVIn checkout. Labels are language-independent, so the script works in every game language.

## Custom names (overrides)

You can add or change names yourself — no rebuild needed. On first run the script creates

```
~/.local/share/PengVIn/mods/.pengvin/data/vise/scripts/.data/real_car_names.json
```

(VISE keeps script storage under `.pengvin/data/vise/scripts/.data/`, not inside the mod folder) with
`"overrides": {}`. Put your names there, GTA name on the left, real name on the right:

```json
{
  "overrides": {
    "Pegassi Tempesta": "Lamborghini Huracán",
    "Schafter S": "S-Klasse",
    "Benefactor Schafter V12": "Mercedes-AMG S 65"
  }
}
```

- Left side: the in-game name — a make (`Pegassi`), a model (`Tempesta`, `Schafter S`) or the combined name (`Pegassi Tempesta`, `Ubermacht Cypher`). Case, umlauts and extra spaces don't matter (`Ubermacht` = `Übermacht`).
- Right side: any text up to 511 bytes.
- Overrides beat the built-in table. Unknown left sides are logged (`real_car_names: unknown override names: …`).
- Save the file and restart PengVIn (or toggle the mod off/on) to apply.

The names known to the script are the makes in `data/makes.csv` and the models in `data/models.csv` (plus their English GTA names).

## Data and rebuilding

The generated script is `scripts/real_car_names.luau`. Edit the CSVs, not the script:

| File | Content |
|---|---|
| `data/makes.csv` | `make,real,confidence,note` — GTA make → real make |
| `data/models.csv` | `model,real,confidence,note` — GTA model id → real model (`!` at the end = do not append the year from the GTA name) |
| `data/labels_extra.csv` | `hash,kind,source,real` — every extra label found in `texts.tsv` (make / model / combined), exported by `tools/export_labels.py` |
| `data/vehicles_full.tsv` | merged vehicle table (model, gta_name, category, label, make_label, make) |

```bash
python3 tools/export_labels.py   # re-scans texts.tsv for extra make/model/combined labels (needs data/texts.tsv)
python3 tools/build.py           # writes scripts/real_car_names.luau, checks for hash conflicts
```

Real-life matches are community identifications (gtapoint.com, gtabites.com, thegta6map.com, GTA Wiki, GTA V knowledge); Rockstar never names real cars. `confidence` marks how sure a match is (`high` / `medium`).

## Build from source

```bash
cargo build --release --locked -p real-car-names   # -> target/release/libreal_car_names.so
cargo test --release -p real-car-names             # vise.ini logic tests
```

The `.so` is only a VISE bridge: `src/lib.rs` registers `scripts/` with VISE (via `vise-bridge`) and
raises the `vise.ini` label limit once. Install by copying `mod.toml`, the `.so` and `scripts/` into
`~/.local/share/PengVIn/mods/real-car-names/`.

## Limits (v0.0.4)

- **Buckingham** is both a car and an aircraft make in GTA VI; its label maps to **Rolls-Royce** (Jubilee → Cullinan, Windsor Drop → Dawn), so helicopters and jets from that make read "Rolls-Royce …" too.
- Boats, aircraft, trains, trailers and industrial vehicles: makes are mapped where known, model names are left alone.
- A few labels are not loaded at game start (e.g. Infernus, Tempesta); the script keeps retrying and reports how many are still missing every 100 attempts.
- Police callouts and description texts ("a Porsche Comet") are not changed yet.

## License and credits

- Script, data and tooling: **MIT** (see `LICENSE`); the native bridge links `vise-bridge` (GPL-3.0-or-later).
- The mod (and the vendored `sdk/pengvin-mod` + `vise-bridge`) is **GPL-3.0-or-later**. See `THIRD-PARTY.md`.
- Credits: shyncf-source (runtime hashes), letilav0 (VISE), PengVIn contributors (`pengvin-mod` SDK, `vise-bridge`), and the community mapping sources above.

No game files are included. You need your own copy of the game. Offline single-player only.
