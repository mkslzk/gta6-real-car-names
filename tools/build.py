#!/usr/bin/env python3
"""Build scripts/real_car_names.luau from data/vehicles_full.tsv + makes.csv + models.csv."""
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src" / "labels.rs"

veh = list(csv.DictReader((ROOT / "data" / "vehicles_full.tsv").open(), delimiter="\t"))
by_model = {r["model"]: r for r in veh}
by_make = {}
for r in veh:
    if r["make"]:
        by_make.setdefault(r["make"], r)

makes = list(csv.DictReader((ROOT / "data" / "makes.csv").open()))
models = list(csv.DictReader((ROOT / "data" / "models.csv").open()))
uniques = list(csv.DictReader((ROOT / "data" / "uniques.csv").open()))

YEAR = re.compile(r"\((19\d\d|20\d\d)\)")


def luau_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


make_map: dict[int, str] = {}
problems: list[str] = []
for row in makes:
    make = row["make"].strip()
    real = row["real"].strip()
    if not make:
        continue
    v = by_make.get(make)
    if not v:
        problems.append(f"make {make!r} not in vehicles_full.tsv")
        continue
    h = int(v["make_label"], 16)
    if h == 0:
        problems.append(f"make {make!r} has no make_label")
        continue
    if h in make_map and make_map[h] != real:
        problems.append(f"make_label {h:08X} conflict: {make_map[h]!r} vs {real!r}")
    make_map[h] = real

model_map: dict[int, str] = {}
skipped = []
for row in models:
    model = row["model"].strip()
    real = row["real"].strip()
    if not model:
        continue
    v = by_model.get(model)
    if not v:
        problems.append(f"model {model!r} not in vehicles_full.tsv")
        continue
    h = int(v["label"], 16)
    if h == 0:
        problems.append(f"model {model!r} has no label")
        continue
    if real.endswith("!"):
        real = real[:-1].strip()
    else:
        m = YEAR.search(v["pt_text"] or "")
        if m and "(" not in real:
            real = f"{real} ({m.group(1)})"
    if h in model_map and model_map[h] != real:
        problems.append(f"label {h:08X} conflict: model {model} {real!r} vs {model_map[h]!r}")
        continue
    model_map[h] = real

# Extra labels exported from the runtime text dump (data/labels_extra.csv):
# every label whose text exactly names a make, a model or a combined "Make Model"
# (umlaut/accent-insensitive), e.g. the three "Übermacht" labels and "Übermacht Cypher".
full_map: dict[int, str] = {}
with (ROOT / "data" / "labels_extra.csv").open(newline="") as f:
    for r in csv.DictReader(f):
        hi = int(r["hash"], 16)
        kind, real = r["kind"].strip(), r["real"].strip()
        if kind == "make":
            if hi in make_map and make_map[hi] != real:
                problems.append(f"extra make {hi:08X} conflict: {make_map[hi]!r} vs {real!r}")
                continue
            make_map[hi] = real
        elif kind == "model":
            if hi in model_map and model_map[hi] != real:
                problems.append(f"extra model {hi:08X} conflict: {model_map[hi]!r} vs {real!r}")
                continue
            model_map[hi] = real
        elif kind == "combined":
            if hi in full_map and full_map[hi] != real:
                problems.append(f"combined label {hi:08X} conflict: {full_map[hi]!r} vs {real!r}")
                continue
            full_map[hi] = real

# A label used as both a make and a model name would fight itself.
for h in set(make_map) & set(model_map):
    problems.append(
        f"hash {h:08X} is both make ({make_map[h]!r}) and model ({model_map[h]!r}) - drop one side"
    )
for h in set(full_map) & (set(make_map) | set(model_map)):
    problems.append(f"hash {h:08X} is both combined ({full_map[h]!r}) and make/model - drop one side")

if problems:
    raise SystemExit("problems:\n  " + "\n  ".join(problems))


def norm_name(s: str) -> str:
    s = s.strip().lower()
    for a, b in [("ü", "u"), ("ä", "a"), ("ö", "o"), ("ß", "ss"), ("é", "e"), ("è", "e"),
                 ("ê", "e"), ("ç", "c"), ("í", "i"), ("á", "a"), ("ó", "o"), ("ú", "u"),
                 ("ã", "a"), ("õ", "o")]:
        s = s.replace(a, b)
    return re.sub(r"\s+", " ", s)


def model_part(gta_name: str, make: str) -> str:
    name = gta_name.strip()
    m = re.match(r"^'\d\d (.+)$", name)
    if m:
        name = m.group(1)
    if make and norm_name(name).startswith(norm_name(make)):
        name = name[len(make):].strip()
    return name


# Name index for user overrides: normalized GTA name -> label hashes.
name_index: dict[str, set[int]] = {}


def add_name(name: str, h: int) -> None:
    k = norm_name(name or "")
    if k and h:
        name_index.setdefault(k, set()).add(h)


for row in makes:
    make = row["make"].strip()
    if make and make in by_make:
        add_name(make, int(by_make[make]["make_label"], 16))

for row in models:
    model = row["model"].strip()
    v = by_model.get(model)
    if not v:
        continue
    h = int(v["label"], 16)
    if v["pt_text"]:
        add_name(v["pt_text"], h)
    add_name(model_part(v["gta_name"], v["make"]), h)

with (ROOT / "data" / "labels_extra.csv").open(newline="") as f:
    for r in csv.DictReader(f):
        hi = int(r["hash"], 16)
        kind, source = r["kind"].strip(), r["source"].strip()
        if kind == "make":
            add_name(source, hi)
        elif kind == "model":
            v = by_model.get(source)
            if v:
                if v["pt_text"]:
                    add_name(v["pt_text"], hi)
                add_name(model_part(v["gta_name"], v["make"]), hi)
        elif kind == "combined":
            v = by_model.get(source)
            if v:
                add_name(v["gta_name"], hi)
                if v["pt_text"]:
                    add_name(f"{v['make']} {v['pt_text']}", hi)

all_labels: dict[int, str] = {}
for m in (make_map, model_map, full_map):
    all_labels.update(m)

# Labels the game never resolves (data/nonexistent.txt): the running title's find_entry
# returns null for them, so setting them is pointless and only feeds a retry loop.
not_loaded: set[int] = set()
nl_path = ROOT / "data" / "nonexistent.txt"
if nl_path.exists():
    for line in nl_path.read_text().splitlines():
        line = line.split("#", 1)[0].strip()
        for tok in line.split():
            not_loaded.add(int(tok, 16))
for h in not_loaded:
    all_labels.pop(h, None)
for k in list(name_index):
    name_index[k] = {h for h in name_index[k] if h not in not_loaded}
    if not name_index[k]:
        del name_index[k]


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


lines = ["// GENERATED by tools/build.py from data/*.csv - edit the CSVs, not this file.", "",
         "/// label hash -> words", "pub static LABELS: &[(u32, &str)] = &["]
for h in sorted(all_labels):
    lines.append(f"    (0x{h:08X}, {rust_str(all_labels[h])}),")
lines.append("];")
lines.append("")
lines.append("/// normalized GTA name -> label hashes (for overrides.txt)")
lines.append("pub static NAMES: &[(&str, &[u32])] = &[")
for k in sorted(name_index):
    hs = ", ".join(f"0x{h:08X}" for h in sorted(name_index[k]))
    lines.append(f"    ({rust_str(k)}, &[{hs}]),")
lines.append("];")
lines.append("")
lines.append("/// unique vehicle variant names: (hash, model token in the game text, real model name)")
lines.append("pub static UNIQUE: &[(u32, &str, &str)] = &[")
for r in uniques:
    if r["token"].strip():
        lines.append(f"    (0x{int(r['hash'], 16):08X}, {rust_str(r['token'].strip())}, {rust_str(r['replacement'].strip())}),")
lines.append("];")
lines.append("")
lines.append("/// fictional make -> real make, applied to the unique variant names")
lines.append("pub static MAKE_REPL: &[(&str, &str)] = &[")
for row in makes:
    make, real = row["make"].strip(), row["real"].strip()
    if make and real and make != real:
        lines.append(f"    ({rust_str(make)}, {rust_str(real)}),")
lines.append("];")
OUT.write_text("\n".join(lines) + "\n")
print(f"wrote {OUT.relative_to(ROOT)}: {len(all_labels)} labels ({len(make_map)} make, {len(model_map)} model, "
      f"{len(full_map)} combined), {len(name_index)} override names, {len(not_loaded)} skipped as not loaded, "
      f"{sum(1 for r in uniques if r['token'].strip())} unique tokens")
