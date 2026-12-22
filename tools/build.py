#!/usr/bin/env python3
"""Build src/labels.rs from data/vehicles_full.tsv, makes.csv, models.csv and labels_extra.csv.

Every edited label carries three name formats (make + model, make + model
(year), make + model (type, year)) in three languages (de, en, pt-BR)."""
import csv
import re
import unicodedata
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


# --- Police dispatch callout phrases (data/dispatch_names.txt) -------------
# The title keeps its own pool of callout phrases (vehicle names such as
# "a Pegassi Tempesta" and "Ubermacht Cypher", plus places, crimes and
# phrases). We rewrite the vehicle ones: the make always becomes real, the
# model when the CSV tables know it. The replacement stays the short
# "Make + Model" form (no year, no type) so it reads naturally in a sentence.

def fold(s: str) -> str:
    s = unicodedata.normalize("NFKD", s.strip().lower())
    s = "".join(c for c in s if not unicodedata.combining(c)).replace("ß", "ss")
    return re.sub(r"\s+", " ", s).strip()


def compact(s: str) -> str:
    return re.sub(r"[^a-z0-9]", "", fold(s))


def strip_year(s: str) -> str:
    s = re.sub(r"^'\d\d\s+", "", s.strip())
    return re.sub(r"\s*\((19|20)\d\d\)\s*$", "", s).strip()


dispatch_index: dict[str, list[tuple[int, str]]] = {}


def add_dispatch_cand(text: str, prio: int, model: str) -> None:
    k = compact(text)
    if k:
        dispatch_index.setdefault(k, []).append((prio, model))


for r in veh:
    model = (r["model"] or "").strip()
    if model not in model_row:
        continue
    mk = (r["make"] or "").strip()
    gta = (r["gta_name"] or "").strip()
    pt = (r["pt_text"] or "").strip()
    has_year = bool(re.match(r"^'\d\d\s", gta))
    gta_short = strip_year(gta)
    pt_short = strip_year(pt)
    part = gta_short
    if mk and fold(part).startswith(fold(mk)):
        part = part[len(mk):].strip()
    add_dispatch_cand(gta_short, 2 if has_year else 0, model)
    if pt_short:
        add_dispatch_cand(f"{mk} {pt_short}", 1, model)
        add_dispatch_cand(pt_short, 2, model)
    if part:
        add_dispatch_cand(f"{mk} {part}", 2, model)
        add_dispatch_cand(part, 3, model)


def best_dispatch_model(body: str) -> str | None:
    hits = dispatch_index.get(compact(body))
    if not hits:
        return None
    minp = min(p for p, _ in hits)
    for p, m in hits:
        if p == minp:
            return m
    return None


all_makes = {r["make"].strip() for r in makes if r["make"].strip()}
all_makes |= {r["make"].strip() for r in veh if r["make"].strip()}
make_by_fold = {fold(m): m for m in all_makes}


def split_make(body: str) -> tuple[str, str]:
    words = body.split()
    for n in range(min(3, len(words)), 0, -1):
        cand = " ".join(words[:n])
        hit = make_by_fold.get(fold(cand))
        if hit:
            return hit, " ".join(words[n:])
    return "", body


def article_for(name: str) -> str:
    return "an" if name[:1].lower() in "aeiou" else "a"


dispatch_map: dict[str, list[str]] = {}
dispatch_kinds = {"model": 0, "make": 0, "skip": 0}
dispatch_skipped: list[str] = []
dn_path = ROOT / "data" / "dispatch_names.txt"
if dn_path.exists():
    for line in dn_path.read_text().splitlines():
        s = line.strip()
        if not s:
            continue
        m = re.match(r"^(an|a) ", s, re.I)
        art = m.group(1).lower() if m else ""
        body = s[m.end():] if m else s
        model_id = best_dispatch_model(body)
        targets: list[str] = []
        kind = "model"
        if model_id:
            mk_real, parts = model_display(model_id)
            for lang in LANGS:
                t = add_make(mk_real, model_variants(parts, lang), lang)[0]
                if art:
                    t = f"{article_for(t)} {t}"
                targets.append(t)
        else:
            kind = "make"
            mk, rest = split_make(body)
            if mk and mk in make_real:
                if rest and fold(rest).startswith(fold(mk) + " "):
                    rest = rest[len(mk):].strip()
                for lang in LANGS:
                    mk_t = localize(make_real[mk], lang)
                    t = f"{mk_t} {rest}".strip() if rest else mk_t
                    if art:
                        t = f"{article_for(t)} {t}"
                    targets.append(t)
            else:
                dispatch_kinds["skip"] += 1
                dispatch_skipped.append(s)
                continue
        if targets == [s, s, s]:
            dispatch_kinds["skip"] += 1
            dispatch_skipped.append(s)
            continue
        dispatch_map[s] = targets
        dispatch_kinds[kind] += 1


def rust_str(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


lines = [
    "// GENERATED from the CSV tables - edit the CSVs, not this file.",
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
lines.append("")
lines.append("/// Police dispatch phrases: the title's phrase -> real-name replacement")
lines.append("/// for [language: de, en, pt-BR] (short make + model, no year/type).")
lines.append("pub static DISPATCH: &[(&str, [&str; 3])] = &[")
for k in sorted(dispatch_map, key=lambda x: x.encode("utf-8")):
    langs = ", ".join(rust_str(x) for x in dispatch_map[k])
    lines.append(f"    ({rust_str(k)}, [{langs}]),")
lines.append("];")
OUT.write_text("\n".join(lines) + "\n")

kinds = {"make": 0, "model": 0, "combined": 0}
for kind, _item in entries.values():
    kinds[kind] += 1
print(f"dispatch: {len(dispatch_map)} phrases rewritten "
      f"({dispatch_kinds['model']} make+model, {dispatch_kinds['make']} make only), "
      f"{dispatch_kinds['skip']} skipped")
print(f"wrote {OUT.relative_to(ROOT)}: {len(entries)} labels "
      f"({kinds['make']} make, {kinds['model']} model, {kinds['combined']} combined), "
      f"{len(name_index)} override names, {len(not_loaded)} skipped as not loaded")
