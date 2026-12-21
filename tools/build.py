#!/usr/bin/env python3
"""Build scripts/real_car_names.luau from data/vehicles_full.tsv + makes.csv + models.csv."""
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "scripts" / "real_car_names.luau"

veh = list(csv.DictReader((ROOT / "data" / "vehicles_full.tsv").open(), delimiter="\t"))
by_model = {r["model"]: r for r in veh}
by_make = {}
for r in veh:
    if r["make"]:
        by_make.setdefault(r["make"], r)

makes = list(csv.DictReader((ROOT / "data" / "makes.csv").open()))
models = list(csv.DictReader((ROOT / "data" / "models.csv").open()))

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

# Combined "Make Model" labels (the vehicle catalog and other lists show these).
# data/combined.csv is exported once from the runtime text dump (texts.tsv):
# every label whose text equals "Make Model" gets the real "Make Model".
full_map: dict[int, str] = {}
with (ROOT / "data" / "combined.csv").open(newline="") as f:
    for r in csv.DictReader(f):
        full_map[int(r["hash"], 16)] = r["real"].strip()

# A label used as both a make and a model name would fight itself.
for h in set(make_map) & set(model_map):
    problems.append(
        f"hash {h:08X} is both make ({make_map[h]!r}) and model ({model_map[h]!r}) - drop one side"
    )
for h in set(full_map) & (set(make_map) | set(model_map)):
    problems.append(f"hash {h:08X} is both combined ({full_map[h]!r}) and make/model - drop one side")

if problems:
    raise SystemExit("problems:\n  " + "\n  ".join(problems))

lines = []
for h in sorted(make_map):
    lines.append(f"\t[0x{h:08X}] = {luau_str(make_map[h])},")
make_lines = "\n".join(lines)
lines = []
for h in sorted(model_map):
    lines.append(f"\t[0x{h:08X}] = {luau_str(model_map[h])},")
model_lines = "\n".join(lines)
lines = []
for h in sorted(full_map):
    lines.append(f"\t[0x{h:08X}] = {luau_str(full_map[h])},")
full_lines = "\n".join(lines)

template = (ROOT / "tools" / "real_car_names.template.luau").read_text()
out = (template.replace("-- @@MAKES@@", make_lines).replace("-- @@MODELS@@", model_lines)
       .replace("-- @@FULLS@@", full_lines))
OUT.write_text(out)

print(f"wrote {OUT.relative_to(ROOT)}: {len(make_map)} make, {len(model_map)} model, {len(full_map)} combined labels")
print(f"vehicles with a real model name: {len({m['model'].strip() for m in models if m['model'].strip()})} of {len(veh)}")
