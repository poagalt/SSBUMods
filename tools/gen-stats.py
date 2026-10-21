#!/usr/bin/env python3
"""The per-costume stats: each added row's own fighter_param values, for the plugin to write into
that fighter's own copy of the table (plugin/src/stats).

    python tools/gen-stats.py

WHY THE PATCH FILES STOPPED SHIPPING (the user's call, 2026-10-20: "pikachu should have normal
pikachu stats, rat of doom should have all the other ones", and the same for Diddy Kong and
George). fighter/common/param/fighter_param.prcxml patches the host's ROW, and every fighter of
that kind reads its row, so a vanilla Pikachu next to a Rat of Doom ran with weight 135. Now the
values ship inside the plugin instead, and the plugin writes them only into a Rat of Doom's or a
George's own copy of the table. Every instance's param record holds a private copy of the whole
table (main 0x77d100 copies it into record+0x38), so vanilla fighters of the same kind keep theirs.

THE SOURCES, each the file that used to ship:
  Rat of Doom   pikachu-moveset/stats/fighter_param.prcxml and fighter_param_motion.prcxml,
                written by tools/gen-params.sh and tools/gen-motion-params.sh as before.
  George        his own fighter/common/param/fighter_param.prcx (work/george/card, pulled by
                tools/george-slot.py). A prcx carries values but not their types, so each field's
                type is read off Diddy's vanilla row.

The motion values (Rat of Doom's air dodges) are a different table, read by kind and only by the
status scripts, so the plugin answers them in its script-param hook instead.
"""
import os
import re
import subprocess
import sys
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GET = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "getparam.exe")
DUMP = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "prcdump.exe")
LBL = os.path.join(ROOT, "vendor", "param-labels", "ParamLabels.csv")
VANILLA = os.path.join(ROOT, "extracted", "fighter", "common", "param", "fighter_param.prc")
STATS = os.path.join(ROOT, "pikachu-moveset", "stats")
GEORGE_PRCX = os.path.join(ROOT, "work", "george", "card", "fighter", "common", "param", "fighter_param.prcx")
OUT = os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "stats", "generated.rs")
DIDDY_ROW = 36


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def h40(s):
    return (len(s) << 32) | zlib.crc32(s.encode())


def from_prcxml(path):
    """[(key, type, value)] from a generated prcxml's typed entries."""
    if not os.path.isfile(path):
        die("%s is missing -- run tools/gen-params.sh / tools/gen-motion-params.sh" % path)
    out = []
    for tag, key, val in re.findall(r'<(float|int|bool|hash40)\s+hash="([a-z0-9_]+)">([^<]*)</', open(path, encoding="utf-8").read()):
        out.append((key, tag, val.strip()))
    return out


def vanilla_types(fighter, keys):
    r = subprocess.run([GET, VANILLA, LBL, fighter] + keys, capture_output=True, text=True)
    return {p[0]: p[2] for p in (line.split("\t") for line in r.stdout.splitlines()) if len(p) == 3}


def from_prcx(path, row):
    """[(key, type, value)] from a prcx's row, typed from the vanilla row of the same fighter."""
    if not os.path.isfile(path):
        die("%s is missing -- run `python -I tools/george-slot.py pull`" % path)
    r = subprocess.run([DUMP, path, LBL, "--depth", "4"], capture_output=True, text=True)
    lines = r.stdout.splitlines()
    try:
        at = next(i for i, l in enumerate(lines) if l.strip().startswith("[%d] struct" % row))
    except StopIteration:
        die("no row %d in %s" % (row, path))
    pairs = []
    for line in lines[at + 1:]:
        m = re.match(r"^\s{6}([a-z0-9_]+) = (\S+)$", line)
        if not m:
            break
        pairs.append(m.groups())
    types = vanilla_types("diddy", [k for k, _ in pairs])
    out = []
    for key, val in pairs:
        t = types.get(key)
        if t not in ("float", "int", "bool"):
            die("George's %s has no scalar vanilla type (%r)" % (key, t))
        out.append((key, t, val))
    return out


def enum_value(v):
    """An enum-typed field's integer, from the game's own constant of the same name.

    THE ROW STORES AN ENUM AS A 4-BYTE INTEGER, NOT THE HASH THE PRC SPELLS IT WITH (2026-10-21).
    attack_combo_type is `fighter_combo_type_hit` in the prc, and its row accessor (main vtable
    0x4f8a8f0) reads and writes 32 bits. Writing the 8-byte hash there put garbage in it and its
    top half into the next field, the aerial type: a Rat of Doom's aerial jump went into the FLY
    status, which reads fly_data a Pikachu does not have, and the game crashed. The game's parser
    converts the name; this does the same, through the lua constant of the same name."""
    name = v.strip().upper()
    r = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "ssbu.py"), "const", name],
                       capture_output=True, text=True)
    for line in r.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) >= 2 and parts[1] == name:
            return int(parts[0], 16)
    die("no game constant %s for the enum value %r" % (name, v))


def rust_value(t, v):
    if t == "float":
        return "V::F(%s)" % repr(float(v))
    if t == "int":
        return "V::I(%d)" % int(v)
    if t == "bool":
        return "V::B(%s)" % ("true" if v.lower() == "true" else "false")
    if t == "hash40":
        return "V::E(%d)" % enum_value(v)
    die("no Rust form for type %s" % t)


def table(name, rows, doc):
    lines = ["/// %s" % doc, "pub const %s: &[(u64, V, &str)] = &[" % name]
    for key, t, v in rows:
        lines.append("    (%#x, %s, \"%s\")," % (h40(key), rust_value(t, v), key))
    lines.append("];")
    return lines


rat = from_prcxml(os.path.join(STATS, "fighter_param.prcxml"))
rat_motion = from_prcxml(os.path.join(STATS, "fighter_param_motion.prcxml"))
george = from_prcx(GEORGE_PRCX, DIDDY_ROW)
text = [
    "//! GENERATED by tools/gen-stats.py -- do not edit. Each added row's own fighter_param values.",
    "",
    "/// A value, in the type the vanilla row stores it as.",
    "#[derive(Clone, Copy, Debug)]",
    "pub enum V {",
    "    F(f32),",
    "    I(i32),",
    "    B(bool),",
    "    /// An enum: the prc names it with a hash, the row stores the game's 4-byte integer.",
    "    E(i32),",
    "}",
    "",
]
text += table("RAT_FIELDS", rat, "Rat of Doom's fighter_param row, from pikachu-moveset/stats/fighter_param.prcxml.")
text += [""]
text += table("RAT_MOTION", rat_motion, "Rat of Doom's fighter_param_motion values (his air dodges), from the motion prcxml.")
text += [""]
text += table("GEORGE_FIELDS", george, "George's fighter_param row, from his fighter_param.prcx (row %d, Diddy Kong's)." % DIDDY_ROW)
body = "".join(line + "\n" for line in text)
os.makedirs(os.path.dirname(OUT), exist_ok=True)
old = open(OUT, encoding="utf-8").read() if os.path.isfile(OUT) else None
if old != body:
    with open(OUT, "w", encoding="utf-8", newline="") as fh:
        fh.write(body)
print("  stats: Rat of Doom %d row field(s) + %d air-dodge value(s), George %d row field(s) -> plugin/src/stats/generated.rs"
      % (len(rat), len(rat_motion), len(george)))
