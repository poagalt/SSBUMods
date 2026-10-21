#!/usr/bin/env python3
"""Every sound label Rat of Doom's scripts play resolves in a bank the fighter loads.

    python tools/check-sound-labels.py

WHY. A PLAY_SE whose label is in no loaded bank is SILENT, and nothing else in the harness can
hear it: the script compiles, the call runs, the game drops it. That is how Revenge's stance, the
parachute, Ptooie's blow and Kazuya's pummel hit went unnoticed until the 2026-10-20 audit.

WHAT RESOLVES. A `se_`/`seq_` label must be in the shipped `se_pikachu_<slot>.tonelabel` (the grown
bank) or be common (`se_common_*`, `se_item_*`, `se_system_*`, resolved by the common banks); a `vc_`
label must be in Pikachu's voice bank, which Rat of Doom shares from c00. `seq_` voice sequences are
his own and pass when they name him. Labels are read from every `Hash40::new("...")` passed to a
PLAY_/STOP_SE macro or SoundModule call in plugin/src, plus the BOOST_SE-style raw hashes listed below.
"""
import os
import re
import struct
import sys
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "pikachu-moveset", "plugin", "src")
SHIP = os.path.join(ROOT, "pikachu-moveset", "ship", "sound", "bank")
ARC = os.path.join(ROOT, "work", "sound", "arc", "sound", "bank")
COMMON = ("se_common_", "se_item_", "se_system_", "se_stage_")
CALL = re.compile(r'(?:PLAY_[A-Z_0-9]+|STOP_SE|SoundModule::[a-z_]+)\([^;]*?Hash40::new\("([a-z0-9_]+)"\)')
# Sounds the plugin plays by raw hash; name -> where.
RAW = {"se_gaogaen_special_l04": "src/specials/speciallw BOOST_SE"}


def labels_in(path):
    t = open(path, "rb").read()
    ver, cnt = struct.unpack_from("<II", t, 0)
    return {(struct.unpack_from("<I", t, 12 + 8 * i)[0] & 0xFF, struct.unpack_from("<I", t, 8 + 8 * i)[0])
            for i in range(cnt)}


def key(label):
    b = label.encode()
    return (len(b), zlib.crc32(b))


slot_bank = sorted(f for f in os.listdir(os.path.join(SHIP, "fighter")) if f.startswith("se_pikachu_c") and f.endswith(".tonelabel"))
if not slot_bank:
    sys.exit("  FAIL no shipped se_pikachu_cNNN.tonelabel")
# One bank per colour (build-sound-bank.py), and they must be the same bank: a colour whose labels
# differ would play a different sound for the same script.
copies = {open(os.path.join(SHIP, "fighter", f), "rb").read() for f in slot_bank}
if len(copies) != 1:
    sys.exit("  FAIL the %d per-colour se_pikachu banks are not byte-identical: %s" % (len(slot_bank), slot_bank))
se = labels_in(os.path.join(SHIP, "fighter", slot_bank[0]))
vc_path = os.path.join(ARC, "fighter_voice", "vc_pikachu_c00.tonelabel")
vc = labels_in(vc_path) if os.path.isfile(vc_path) else None
# Without his voice bank pulled, the evidence a vc_pikachu_ label exists is that one of HIS OWN
# vanilla scripts plays it (vendor/SSBU-Dumped-Scripts lua2cpp_pikachu): a label the game ships him
# playing is in the bank he loads.
own_vc = set()
DUMP = os.path.join(ROOT, "vendor", "SSBU-Dumped-Scripts", "smashline", "lua2cpp_pikachu", "pikachu")
if vc is None and os.path.isdir(DUMP):
    for f in os.listdir(DUMP):
        own_vc.update(re.findall(r'"(vc_pikachu_[a-z0-9_]+)"', open(os.path.join(DUMP, f), encoding="utf-8", errors="replace").read()))

used = {}
for dp, _, fs in os.walk(SRC):
    for f in fs:
        if f.endswith(".rs"):
            p = os.path.join(dp, f)
            for n, line in enumerate(open(p, encoding="utf-8", errors="replace"), 1):
                if line.lstrip().startswith("//"):
                    continue
                for m in CALL.finditer(line):
                    used.setdefault(m.group(1), "%s:%d" % (os.path.relpath(p, ROOT), n))
for k, v in RAW.items():
    used.setdefault(k, v)

missing = []
for label, where in sorted(used.items()):
    if label.startswith(COMMON):
        continue
    if label.startswith("vc_"):
        if vc is None:
            if label not in own_vc:
                missing.append((label, where, "no voice bank pulled, and none of Pikachu's own scripts plays it"))
        elif key(label) not in vc:
            missing.append((label, where, "not in Pikachu's voice bank"))
        continue
    if label.startswith("seq_"):
        if not label.startswith("seq_pikachu_"):
            missing.append((label, where, "a donor's voice sequence -- Rat of Doom's voice is Pikachu's"))
        continue
    if key(label) not in se:
        missing.append((label, where, "not in the shipped %s" % slot_bank[0]))

if missing:
    print("  FAIL these labels resolve in no bank Rat of Doom loads, so they play nothing:")
    for label, where, why in missing:
        print("       %-34s %s  (%s)" % (label, where, why))
    sys.exit(1)
print("  ok  all %d sound labels the plugin plays resolve (%d in the grown bank)" % (len(used), len(se)))
