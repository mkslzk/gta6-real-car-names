# Third-party

| Component | Source | License |
|---|---|---|
| Label hashes and text dump (1.0.2.1) | https://github.com/shyncf-source/gta6-runtime-hashes | public data dump, credits to shyncf-source |
| Vehicle list and English GTA names | PengVIn `crates/pengvin-mod/src/vehicles.rs` | GPL-3.0-or-later (PengVIn) |
| `pengvin-mod` SDK (vendored under `sdk/pengvin-mod`) | https://git.gtahub.st/pengvin-community/pengvin-community-mods (`sdk/pengvin-mod/`) | GPL-3.0-or-later |
| VISE (VI Script Extender) — the text-label hook steps (patterns for `exists`, `lock`, `unlock`, `words_of`, `find_entry`, `get_words`) are modelled on its 1.0.2.1 profile | https://github.com/letilav0/VISE | MIT |
| Real-life vehicle matches | gtapoint.com, gtabites.com, thegta6map.com, GTA Wiki, gtabase, tracker.gg | community identifications, not official Rockstar data |

Because the mod links `pengvin-mod`, the built `libreal_car_names.so` is distributed under
GPL-3.0-or-later. The CSV data and the build tooling are MIT (see `LICENSE`).

This project contains no game files and no Rockstar assets. You need your own copy of
the game. Offline single-player only.
