#!/usr/bin/env python3
"""Export every text label that exactly names a make, a model or a combined
"Make Model" (accent-insensitive) into data/labels_extra.csv.

Source: data/texts.tsv (runtime text dump, pt-BR). Label hashes are language
independent, so the same hashes carry the English/German/Portuguese names too.

Single-word matches are only accepted for hashes the vehicle table lists as a
vehicle's own label (`label` / `make_label` in vehicles_full.tsv). Generic UI
words ("como", "Ônibus", "Caiaque", "Shuttle", ...) would otherwise be renamed
to a car name. Models with no pt-BR model text take their bare label from the
model part of the English in-game name (e.g. "Tempesta"); those labels never
match a vehicle-table hash, so all text hashes of that bare name are used.
Run once after changing data/makes.csv or data/models.csv.
"""
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def norm(s: str) -> str:
    s = s.strip().lower()
    for a, b in [("ü", "u"), ("ä", "a"), ("ö", "o"), ("ß", "ss"), ("é", "e"), ("è", "e"),
                 ("ê", "e"), ("ç", "c"), ("í", "i"), ("á", "a"), ("ó", "o"), ("ú", "u"),
                 ("ã", "a"), ("õ", "o")]:
        s = s.replace(a, b)
    return re.sub(r"\s+", " ", s)


texts: dict[str, list[str]] = {}
raw: dict[str, str] = {}
with (ROOT / "data" / "texts.tsv").open(newline="") as f:
    for r in csv.DictReader(f, delimiter="\t"):
        h = r["hash"].upper()
        texts.setdefault(norm(r["text"]), []).append(h)
        raw[h] = r["text"]

veh = list(csv.DictReader((ROOT / "data" / "vehicles_full.tsv").open(), delimiter="\t"))
by_model = {v["model"]: v for v in veh}

# Hashes the vehicle table itself names: the only trusted owners of a single word.
confirmed: set[str] = set()
for v in veh:
    for col in ("label", "make_label"):
        h = v[col].strip().upper()
        if h and h != "0":
            confirmed.add(h)


def match_hashes(n: str, allow_single: bool = False) -> list[str]:
    """Hashes whose text normalizes to n. A single word only counts when the
    vehicle table confirms it as a vehicle label, unless allow_single is set
    (bare model-name labels of models without a pt-BR model text)."""
    hits = texts.get(n, [])
    if " " in n or allow_single:
        return hits
    return [h for h in hits if h in confirmed]


makes = {r["make"].strip(): r for r in csv.DictReader((ROOT / "data" / "makes.csv").open()) if r["make"].strip()}
models = {r["model"].strip(): r for r in csv.DictReader((ROOT / "data" / "models.csv").open()) if r["model"].strip()}


def model_part(v: dict) -> str:
    name = v["gta_name"].strip()
    m = re.match(r"^'\d\d .*? (.+)$", name)
    if m:
        return m.group(1)
    make = v["make"].strip()
    if make and norm(name).startswith(norm(make)):
        return name[len(make):].strip()
    return name


def model_canon(model: str) -> str | None:
    row = models.get(model)
    if not row:
        return None
    real = row["real"].strip()
    if not real:
        return None
    if real.endswith("!"):
        return real[:-1].strip()
    if "(" not in real:
        v = by_model.get(model)
        m = re.search(r"\((19\d\d|20\d\d)\)", (v or {}).get("pt_text", "") or "")
        if m:
            return f"{real} ({m.group(1)})"
    return real


out: dict[tuple[int, str, str], str] = {}  # (hash, kind, source) -> matched text

# Make names: every label whose text is exactly the make name.
for make in makes:
    for h in match_hashes(norm(make)):
        out[(int(h, 16), "make", make)] = raw[h]

# Model names: every label whose text is exactly the model name. Some vehicles
# have no pt-BR model text (pt_text empty); for those the model part of the
# English in-game name is used.
model_cand: dict[int, dict[str, str]] = {}
for model in models:
    v = by_model.get(model)
    if not v:
        continue
    canon = model_canon(model)
    if not canon:
        continue
    names = set()
    bare_fallback = not v["pt_text"].strip()
    if bare_fallback:
        mp = model_part(v)
        if mp:
            names.add(norm(mp))
    else:
        names.add(norm(v["pt_text"]))
    for n in names:
        for h in match_hashes(n, allow_single=bare_fallback):
            model_cand.setdefault(int(h, 16), {})[model] = canon
for h, cand in model_cand.items():
    if len(set(cand.values())) == 1:
        model = next(iter(cand))
        out[(h, "model", model)] = raw[f"{h:08X}"]

# Combined "Make Model": every label whose text is exactly that. One value per
# hash; a model with a real-name mapping beats one without.
comb: dict[int, tuple[str, int]] = {}
for v in veh:
    if not v["make"]:
        continue
    gta_model = v["pt_text"].strip()
    if not gta_model:
        name = v["gta_name"].strip()
        m = re.match(r"^'\d\d .*? (.+)$", name)
        if m:
            gta_model = m.group(1)
        elif norm(name).startswith(norm(v["make"])):
            gta_model = name[len(v["make"]):].strip()
    if not gta_model:
        continue
    mapped_make = v["make"] in makes
    mapped_model = v["model"] in models and bool(models[v["model"]]["real"].strip())
    if not (mapped_make or mapped_model):
        continue
    prio = 1 if mapped_model else 0
    for h in match_hashes(norm(f"{v['make']} {gta_model}")):
        hi = int(h, 16)
        cur = comb.get(hi)
        if cur is None or prio > cur[1]:
            comb[hi] = (v["model"], prio)
for hi, (model, _prio) in comb.items():
    out[(hi, "combined", model)] = raw[f"{hi:08X}"]

with (ROOT / "data" / "labels_extra.csv").open("w", newline="") as f:
    w = csv.writer(f)
    w.writerow(["hash", "kind", "source", "text"])
    for (h, kind, source), text in sorted(out.items()):
        w.writerow([f"{h:08X}", kind, source, text])

print(f"wrote data/labels_extra.csv: {len(out)} labels "
      f"({sum(1 for k in out if k[1] == 'make')} make, {sum(1 for k in out if k[1] == 'model')} model, "
      f"{sum(1 for k in out if k[1] == 'combined')} combined)")
