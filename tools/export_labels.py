#!/usr/bin/env python3
"""Export every text label that exactly names a make, a model or a combined
"Make Model" (umlaut/accent-insensitive) into data/labels_extra.csv.

Source: data/texts.tsv (runtime text dump, pt-BR). Label hashes are language
independent, so the same hashes carry the English/German names too.
Run once after changing data/makes.csv or data/models.csv.
"""
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
YEAR = re.compile(r"\((19\d\d|20\d\d)\)")


def norm(s: str) -> str:
    s = s.strip().lower()
    for a, b in [("ü", "u"), ("ä", "a"), ("ö", "o"), ("ß", "ss"), ("é", "e"), ("è", "e"),
                 ("ê", "e"), ("ç", "c"), ("í", "i"), ("á", "a"), ("ó", "o"), ("ú", "u"),
                 ("ã", "a"), ("õ", "o")]:
        s = s.replace(a, b)
    return s


texts: dict[str, list[str]] = {}
with (ROOT / "data" / "texts.tsv").open(newline="") as f:
    for r in csv.DictReader(f, delimiter="\t"):
        texts.setdefault(norm(r["text"]), []).append(r["hash"].upper())

veh = list(csv.DictReader((ROOT / "data" / "vehicles_full.tsv").open(), delimiter="\t"))
by_model = {v["model"]: v for v in veh}
by_make = {}
for v in veh:
    if v["make"]:
        by_make.setdefault(v["make"], v)

makes = {r["make"].strip(): r["real"].strip() for r in csv.DictReader((ROOT / "data" / "makes.csv").open()) if r["make"].strip()}
models = {r["model"].strip(): r["real"].strip() for r in csv.DictReader((ROOT / "data" / "models.csv").open()) if r["model"].strip()}


def real_model(v: dict) -> str | None:
    real = models.get(v["model"])
    if not real:
        return None
    if real.endswith("!"):
        return real[:-1].strip()
    m = YEAR.search(v["pt_text"] or "")
    if m and "(" not in real:
        return f"{real} ({m.group(1)})"
    return real


out: dict[tuple[int, str, str], str] = {}

# Make names: every label whose text is exactly the make name.
for make, real in makes.items():
    for h in texts.get(norm(make), []):
        out[(int(h, 16), "make", make)] = real

# Model names: every label whose text is exactly the model name.
# Some vehicles have no pt-BR model text (pt_text empty, e.g. Toros, Dubsta,
# Itali RSX); for those the model part of the English GTA name is used, so
# their model labels ("Toros" -> "Urus (2018)") are covered too.
def model_part(v: dict) -> str:
    name = v["gta_name"].strip()
    m = re.match(r"^'\d\d .*? (.+)$", name)
    if m:
        return m.group(1)
    if v["make"] and norm(name).startswith(norm(v["make"])):
        return name[len(v["make"]):].strip()
    return name


# Candidate labels per hash; a text that several models share ("Mustang" is
# both the 1965 and the S550) is ambiguous and left out.
model_cand: dict[int, dict[str, str]] = {}
for model in models:
    v = by_model.get(model)
    if not v:
        continue
    rm = real_model(v)
    if not rm:
        continue
    names = set()
    if v["pt_text"].strip():
        names.add(norm(v["pt_text"]))
    else:
        mp = model_part(v)
        if mp:
            names.add(norm(mp))
    for n in names:
        for h in texts.get(n, []):
            model_cand.setdefault(int(h, 16), {})[model] = rm
for h, cand in model_cand.items():
    if len(set(cand.values())) == 1:
        model, rm = next(iter(cand.items()))
        out[(h, "model", model)] = rm

# Combined "Make Model": every label whose text is exactly that.
# One value per hash; a model with a real-name mapping beats one without
# (e.g. "Whiffler Ônibus" is both the Bus and the damaged/wrecked Bus).
comb: dict[int, tuple[str, int, str]] = {}
for v in veh:
    if not v["make"]:
        continue
    gta_model = v["pt_text"].strip()
    if not gta_model:
        # fall back to the model part of the English GTA name ("Ubermacht Cypher" -> "Cypher")
        name = v["gta_name"].strip()
        m = re.match(r"^'\d\d .*? (.+)$", name)
        if m:
            gta_model = m.group(1)
        elif norm(name).startswith(norm(v["make"])):
            gta_model = name[len(v["make"]):].strip()
    if not gta_model:
        continue
    mk = makes.get(v["make"], v["make"])
    rm = real_model(v)
    real_ml = rm if rm else gta_model
    full = f"{mk} {real_ml}".strip()
    if full == f"{v['make']} {gta_model}".strip():
        continue
    prio = 1 if rm else 0
    for h in texts.get(norm(f"{v['make']} {gta_model}"), []):
        hi = int(h, 16)
        cur = comb.get(hi)
        if cur is None or prio > cur[1]:
            comb[hi] = (full, prio, v["model"])
for hi, (full, _prio, model) in comb.items():
    out[(hi, "combined", model)] = full

# The hash from vehicles.tsv (label / make_label) is added by build.py from
# vehicles_full.tsv; here only the extra labels that carry the same text.
with (ROOT / "data" / "labels_extra.csv").open("w", newline="") as f:
    w = csv.writer(f)
    w.writerow(["hash", "kind", "source", "real"])
    for (h, kind, source), real in sorted(out.items()):
        w.writerow([f"{h:08X}", kind, source, real])

print(f"wrote data/labels_extra.csv: {len(out)} labels "
      f"({sum(1 for k in out if k[1] == 'make')} make, {sum(1 for k in out if k[1] == 'model')} model, "
      f"{sum(1 for k in out if k[1] == 'combined')} combined)")
