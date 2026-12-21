# Third-party

| Component | Source | License |
|---|---|---|
| Label hashes and text dump (1.0.2.1) | https://github.com/shyncf-source/gta6-runtime-hashes | public data dump, credits to shyncf-source |
| Vehicle list and English GTA names | PengVIn `crates/pengvin-mod/src/vehicles.rs` | GPL-3.0-or-later (PengVIn) |
| `vise-bridge` (linked into `mod/`) | https://git.gtahub.st/giritsu/pengvin-community-mods (`vise-bridge/`) | GPL-3.0-or-later AND MIT |
| `pengvin-mod` SDK | https://git.gtahub.st/giritsu/pengvin-community-mods (`sdk/pengvin-mod/`) | GPL-3.0-or-later |
| VISE (VI Script Extender) | https://github.com/letilav0/VISE | MIT |
| Real-life vehicle matches | gtapoint.com, gtabites.com, thegta6map.com, GTA Wiki, GTA V community knowledge | community identifications, not official Rockstar data |

Because `mod/` links `vise-bridge`, the built `libreal_car_names.so` is distributed under
GPL-3.0-or-later. The Luau script, the CSV data and the build tooling are MIT.

This project contains no game files and no Rockstar assets. You need your own copy of
the game. Offline single-player only.
