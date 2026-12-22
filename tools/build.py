#!/usr/bin/env python3
"""Build src/labels.rs from data/vehicles_full.tsv, makes.csv, models.csv and labels_extra.csv.

Every edited label carries three name formats (make + model, make + model
(year), make + model (type, year)) in three languages (de, en, pt-BR)."""
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src" / "labels.rs"

# Index order used by the mod: 0 = de, 1 = en, 2 = pt-BR.
LANGS = ("de", "en", "pt")

veh = list(csv.DictReader((ROOT / "data" / "vehicles_full.tsv").open(), delimiter="\t"))
by_model = {r["model"]: r for r in veh}
by_make = {}
for r in veh:
    if r["make"]:
        by_make.setdefault(r["make"], r)

makes = list(csv.DictReader((ROOT / "data" / "makes.csv").open()))
models = list(csv.DictReader((ROOT / "data" / "models.csv").open()))
make_real = {r["make"].strip(): r["real"].strip() for r in makes if r["make"].strip()}
model_row = {r["model"].strip(): r for r in models if r["model"].strip()}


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


def parse_name(real: str, pt_text: str = "") -> tuple[str, str, str]:
    """Split 'Base (Type, Year)', 'Base (Year)' or 'Base' into (base, type, year)."""
    real = real.strip()
    no_year = real.endswith("!")
    if no_year:
        real = real[:-1].strip()
    m = re.match(r"^(.*?)\s*\(([^()]*)\)\s*$", real)
    if not m:
        base, inner = real, ""
    else:
        base, inner = m.group(1).strip(), m.group(2).strip()
    typ, year = "", ""
    if inner:
        ym = re.match(r"^(.+),\s*((?:19|20)\d\d)$", inner)
        if ym:
            typ, year = ym.group(1).strip(), ym.group(2)
        elif re.fullmatch(r"(?:19|20)\d\d", inner):
            year = inner
    if not no_year and not year and not inner and pt_text:
        m2 = re.search(r"\((19\d\d|20\d\d)\)", pt_text)
        if m2:
            year = m2.group(1)
    return base, typ, year


EN_ORD = re.compile(r"\b(\d+)(?:st|nd|rd|th) Gen\b")


def localize(text: str, lang: str) -> str:
    if lang == "de":
        t = EN_ORD.sub(lambda m: f"{m.group(1)}. Gen", text)
        return t.replace("G-Class", "G-Klasse").replace("S-Class", "S-Klasse")
    if lang == "pt":
        t = EN_ORD.sub(lambda m: f"{m.group(1)}ª geração", text)
        return t.replace("G-Class", "Classe G").replace("S-Class", "Classe S")
    return text


def model_variants(parts: tuple[str, str, str], lang: str) -> list[str]:
    base, typ, year = parts
    b = localize(base, lang)
    t = localize(typ, lang) if typ else ""
    v1 = b
    v2 = f"{b} ({year})" if year else b
    if typ and year:
        v3 = f"{b} ({t}, {year})"
    elif year:
        v3 = f"{b} ({year})"
    else:
        v3 = b
    return [v1, v2, v3]


def add_make(make: str, variants: list[str], lang: str) -> list[str]:
    """Prepend the real make unless the model already starts with it (no
    'Hummer Hummer H1' or 'Kawasaki 1199 Panigale')."""
    m = localize(make, lang)
    out = []
    for x in variants:
        low = x.lower()
        if not m or low == m.lower() or low.startswith(m.lower() + " "):
            out.append(x)
        else:
            out.append(f"{m} {x}")
    return out


def gta_model_text(v: dict) -> str:
    s = (v.get("pt_text") or "").strip()
    if s:
        return s
    return model_part(v.get("gta_name") or "", v.get("make") or "")


def make_for_model(model: str) -> str:
    row = model_row.get(model)
    own = (row.get("real_make") or "").strip() if row else ""
    if own:
        return own
    v = by_model.get(model) or {}
    gta_make = (v.get("make") or "").strip()
    return make_real.get(gta_make, gta_make)


def model_display(model: str) -> tuple[str, tuple[str, str, str]]:
    """(real make, model parts) for a mapped or unmapped model id."""
    if model in model_row:
        v = by_model.get(model) or {}
        return make_for_model(model), parse_name(model_row[model]["real"], v.get("pt_text", "") or "")
    v = by_model.get(model) or {}
    return make_for_model(model), parse_name(gta_model_text(v))


make_map: dict[int, str] = {}   # hash -> GTA make
model_map: dict[int, str] = {}  # hash -> model id
full_map: dict[int, str] = {}   # hash -> model id (combined "Make Model")
problems: list[str] = []

for row in makes:
    make = row["make"].strip()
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
    if h in make_map and make_map[h] != make:
        old, new = make_map[h], make
        if make_real.get(old, old) != make_real.get(new, new):
            problems.append(f"make_label {h:08X} conflict: {old!r} vs {new!r}")
    make_map[h] = make

for row in models:
    model = row["model"].strip()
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
    if h in model_map and model_map[h] != model:
        if model_display(model_map[h])[1] != model_display(model)[1]:
            problems.append(f"label {h:08X} conflict: model {model} vs {model_map[h]}")
            continue
    model_map[h] = model

with (ROOT / "data" / "labels_extra.csv").open(newline="") as f:
    for r in csv.DictReader(f):
        hi = int(r["hash"], 16)
        kind, source = r["kind"].strip(), r["source"].strip()
        if kind == "make":
            if source not in make_real:
                problems.append(f"extra make {hi:08X}: unknown make {source!r}")
                continue
            if hi in make_map and make_map[hi] != source:
                old, new = make_map[hi], source
                if make_real.get(old, old) != make_real.get(new, new):
                    problems.append(f"extra make {hi:08X} conflict: {old!r} vs {new!r}")
            make_map[hi] = source
        elif kind == "model":
            if source not in model_row:
                problems.append(f"extra model {hi:08X}: unknown model {source!r}")
                continue
            if hi in model_map and model_map[hi] != source:
                if model_display(model_map[hi])[1] != model_display(source)[1]:
                    problems.append(f"extra model {hi:08X} conflict: {model_map[hi]!r} vs {source!r}")
                    continue
            model_map[hi] = source
        elif kind == "combined":
            if source not in by_model:
                problems.append(f"combined label {hi:08X}: unknown model {source!r}")
                continue
            if hi in full_map and full_map[hi] != source:
                if model_display(full_map[hi]) != model_display(source):
                    problems.append(f"combined label {hi:08X} conflict: {full_map[hi]!r} vs {source!r}")
                    continue
            full_map[hi] = source
        else:
            problems.append(f"labels_extra.csv: unknown kind {kind!r} for {hi:08X}")

# A label used as both a make and a model name would fight itself.
for h in sorted(set(make_map) & set(model_map)):
    problems.append(f"hash {h:08X} is both make ({make_map[h]!r}) and model ({model_map[h]!r}) - drop one side")
for h in sorted(set(full_map) & (set(make_map) | set(model_map))):
    problems.append(f"hash {h:08X} is both combined ({full_map[h]!r}) and make/model - drop one side")

if problems:
    raise SystemExit("problems:\n  " + "\n  ".join(problems))

# Name index for user overrides: normalized in-game name -> label hashes.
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

entries: dict[int, tuple[str, str]] = {}
for h, mk in make_map.items():
    entries[h] = ("make", mk)
for h, m in model_map.items():
    entries[h] = ("model", m)
for h, m in full_map.items():
    entries[h] = ("combined", m)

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
    entries.pop(h, None)
for k in list(name_index):
    name_index[k] = {h for h in name_index[k] if h not in not_loaded}
    if not name_index[k]:
        del name_index[k]


def words_for(kind: str, item: str) -> list[list[str]]:
    """[language: de, en, pt-BR][format: make + model, ..(year), ..(type, year)]."""
    if kind == "make":
        return [[localize(make_real[item], lang)] * 3 for lang in LANGS]
    mk, parts = model_display(item)
    if kind == "model":
        return [model_variants(parts, lang) for lang in LANGS]
    return [add_make(mk, model_variants(parts, lang), lang) for lang in LANGS]


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


lines = [
    "// GENERATED by tools/build.py from data/*.csv - edit the CSVs, not this file.",
    "",
    "/// One edited text label: its hash and its words for",
    "/// [language: de, en, pt-BR][format: make + model, make + model (year), make + model (type, year)].",
    "pub struct Label {",
    "    pub hash: u32,",
    "    pub words: [[&'static str; 3]; 3],",
    "}",
    "",
    "pub static LABELS: &[Label] = &[",
]
for h in sorted(entries):
    words = words_for(*entries[h])
    langs = ", ".join("[" + ", ".join(rust_str(x) for x in words[li]) + "]" for li in range(3))
    lines.append(f"    Label {{ hash: 0x{h:08X}, words: [{langs}] }},")
lines.append("];")
lines.append("")
lines.append("/// normalized in-game name -> label hashes (for overrides.txt)")
lines.append("pub static NAMES: &[(&str, &[u32])] = &[")
for k in sorted(name_index):
    hs = ", ".join(f"0x{h:08X}" for h in sorted(name_index[k]))
    lines.append(f"    ({rust_str(k)}, &[{hs}]),")
lines.append("];")
OUT.write_text("\n".join(lines) + "\n")

kinds = {"make": 0, "model": 0, "combined": 0}
for kind, _item in entries.values():
    kinds[kind] += 1
print(f"wrote {OUT.relative_to(ROOT)}: {len(entries)} labels "
      f"({kinds['make']} make, {kinds['model']} model, {kinds['combined']} combined), "
      f"{len(name_index)} override names, {len(not_loaded)} skipped as not loaded")
