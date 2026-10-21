#!/usr/bin/env python3
"""Builds Rat of Doom's own sound bank and drops it into the shipped tree.

    python tools/build-sound-bank.py

THE BANK IS GROWN, NOT SWAPPED (option B, 2026-10-20). Pikachu's c00 bank is the base, all 61 of
his entries his own and untouched, and every donor label the ported scripts play -- each
tools/sound-map.tsv row whose target is `=` -- is APPENDED under its own name: its audio from the
donor's .nus3audio, its TONE record from the donor's .nus3bank (the game's own volume, length and
mixer groups for exactly that audio), and, when the tone is a container, every tone it plays,
re-indexed. The .tonelabel is rebuilt to match, so a donor's own `PLAY_SE(se_<donor>_..)` resolves
in this bank exactly as it does in the donor's.

WHAT IT REPLACES. Option A (2026-10-18) swapped donor audio into the 21 of Pikachu's entries that
only replaced scripts play, so 59 donor sounds shared 21 slots: Little Mac's three jab swings were
one sound, Byleth's five n-air layers one (four dropped outright to stop a stutter), Incineroar's
eight side-B sounds two, G&W's rising beep one pitch, Revenge's stance and boost sounds absent.
"make a build testing having proper sound effects/noises for every move (expanding pikachu's
banks)" -- this is that build. tools/sound-slots.tsv is retired with it.

WHAT STAYS PIKACHU'S, by decision and through tools/sound-map.tsv rather than here: his voice
(every vc_/seq_ row), and his movement -- steps, landings, squat and rise, dash, dodges -- because
those are his feet.

THE TONE GOES WITH THE AUDIO, which is why the record is copied rather than Pikachu's reused: a
record carries its sound's own sample count, and a donor sound under a shorter record is cut off
(Corrin's u-air under an 18,240-sample record was the "sounds bad" of 2026-10-18). Every appended
record is checked to name its own audio's rate and length before anything is written.

THE BANK IS SHIPPED, NOT SHARED, AND THAT IS DELIBERATE. ARCropolis gives a file a mod ADDS a
fresh bank ID (`src/replacement/addition.rs`: `add_file` sets `unshared_nus3bank`, and
`threads.rs` patches the ID at load), while a `share-to-added` file keeps c00's. A c120 bank with
c00's ID beside vanilla Pikachu's in one match is two banks claiming one ID. The .tonelabel is now
shipped too: the labels are no longer c00's.

Reads Pikachu's c00 bank and the donor banks out of work/sound/arc (pulled from the console with
`bash tools/arc-fetch.sh tools/arc-pull/paths-sound.txt work/sound/arc`). Writes nothing into the
repo: ship/ is generated on every build and gitignored, and the donor audio is Nintendo's.
"""
import importlib.util
import os
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ARC = os.path.join(ROOT, "work", "sound", "arc", "sound", "bank", "fighter")
SHIP = os.path.join(ROOT, "pikachu-moveset", "ship")
MAP = os.path.join(ROOT, "tools", "sound-map.tsv")


def load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(ROOT, "tools", name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


nus3 = load("nus3audio")
blib = load("nus3bank")


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def idsp(blob):
    f = struct.unpack(">8I", blob[4:36])
    return f[2], f[3]


def names_rate_count(rec, rate, count):
    """True when the record's word run holds `rate, <channels>, count` for its audio exactly once."""
    words = struct.unpack_from("<%dI" % (len(rec) // 4), rec)
    return sum(1 for i in range(len(words) - 2) if words[i] == rate and words[i + 2] == count) == 1


src = open(os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "charaslot", "mod.rs"), encoding="utf-8").read()
m = re.search(r"^pub const RAT_COSTUME: usize = (\d+);", src, re.M)
if not m:
    die("no `pub const RAT_COSTUME: usize = N;` in plugin/src/charaslot/mod.rs")
slot = "c%02d" % int(m.group(1))
# EVERY COLOUR GETS ITS OWN COPY (2026-10-20, eight colours). A shared copy would keep the first
# colour's bank ID (see the header), and two Rats of Doom in different colours in one match would
# then be two banks claiming one ID. gen-config.py declares each colour's copy as its own.
m = re.search(r"^pub const RAT_COSTUMES: &\[usize\] = &\[([0-9, ]+)\];", src, re.M)
if not m:
    die("no one-line `pub const RAT_COSTUMES: &[usize] = &[...];` in plugin/src/charaslot/mod.rs")
colours = ["c%02d" % int(x) for x in m.group(1).split(",") if x.strip()]
if not colours or colours[0] != slot:
    die("RAT_COSTUMES must start at RAT_COSTUME (%s), got %s" % (slot, colours))

base = {ext: os.path.join(ARC, "se_pikachu_c00.%s" % ext) for ext in ("nus3audio", "nus3bank", "tonelabel")}
for p in base.values():
    if not os.path.isfile(p):
        die("Pikachu's bank is not in work/sound/arc -- pull it with "
            "`bash tools/arc-fetch.sh tools/arc-pull/paths-sound.txt work/sound/arc` while Smash runs")

labels = []
for line in open(MAP, encoding="utf-8"):
    if line.startswith("#") or not line.strip():
        continue
    parts = line.rstrip("\n").split("\t")
    if len(parts) >= 2 and parts[1] == "=":
        if not parts[0].startswith("se_"):
            die("tools/sound-map.tsv keeps %s as the donor's own, but only se_ labels are grown" % parts[0])
        labels.append(parts[0].lower())
if not labels:
    die("tools/sound-map.tsv keeps no donor label (`=`) -- nothing to grow")

entries = nus3.parse(open(base["nus3audio"], "rb").read())
bank = open(base["nus3bank"], "rb").read()
tones = blib.tones(bank)
if [t[0].lower() for t in tones] != [e["name"].lower() for e in entries]:
    die("Pikachu's tones and audio entries are not in the same order")
if blib.tonelabel([t[0] for t in tones]) != open(base["tonelabel"], "rb").read():
    die("Pikachu's own .tonelabel does not rebuild exactly -- the format reading is wrong")
if blib.build(bank, [t[1] for t in tones]) != bank:
    die("Pikachu's own .nus3bank does not rebuild exactly -- the format reading is wrong")

records = [t[1] for t in tones]
names = [t[0] for t in tones]
lower = [n.lower() for n in names]
out = list(entries)
banks = {}
bank_names = sorted({f[3:-9] for f in os.listdir(ARC) if f.startswith("se_") and f.endswith(".nus3bank")},
                    key=len, reverse=True)


def donor_bank(label):
    """The pulled bank holding `label`: the fighter's c00 bank first, then its base bank."""
    for b in bank_names:
        fighter = b[:-4] if b.endswith("_c00") else b
        if fighter == "pikachu" or not label.startswith("se_%s_" % fighter):
            continue
        for name in ("se_%s_c00" % fighter, "se_%s" % fighter):
            if not os.path.isfile(os.path.join(ARC, name + ".nus3bank")):
                continue
            if name not in banks:
                d = open(os.path.join(ARC, name + ".nus3bank"), "rb").read()
                a = nus3.parse(open(os.path.join(ARC, name + ".nus3audio"), "rb").read())
                t = blib.tones(d)
                if [x[0].lower() for x in t] != [e["name"].lower() for e in a]:
                    die("%s: tones and audio out of order" % name)
                banks[name] = (t, a, {x[0].lower(): i for i, x in enumerate(t)})
            if label in banks[name][2]:
                return name
        return None
    return None


grown = []
for label in labels:
    if label in lower:
        continue
    name = donor_bank(label)
    if name is None:
        die("%s is in no pulled donor bank" % label)
    t, a, idx = banks[name]
    order, seen = [], set()

    def visit(i):
        if i in seen:
            return
        seen.add(i)
        if t[i][3]:
            for c in blib.children(t[i][1], t[i][3]):
                visit(c)
        order.append(i)
    visit(idx[label])
    mapping = {}
    for i in order:
        nm = t[i][0]
        if nm.lower() in lower:
            mapping[i] = lower.index(nm.lower())
            continue
        mapping[i] = len(records)
        names.append(nm)
        lower.append(nm.lower())
        records.append(None)
        # A key of its own that sorts after every base blob (nus3audio.build orders blobs by key
        # and expects int pairs), so Pikachu's blobs keep their places.
        out.append(dict(a[i], id=len(out), key=((1 << 40) + len(out), len(a[i]["data"]))))
    for i in order:
        j = mapping[i]
        if records[j] is None:
            rec, kids = t[i][1], t[i][3]
            records[j] = blib.reindex(rec, kids, mapping) if kids else rec
            if not kids and out[j]["data"][:4] == b"IDSP" and not names_rate_count(records[j], *idsp(out[j]["data"])):
                die("%s: its copied tone does not describe its own audio %s" % (t[i][0], idsp(out[j]["data"])))
    grown.append((label, name, len(order)))

new_bank = blib.build(bank, records)
back = blib.tones(new_bank)
if [x[0] for x in back] != names or len(back) != len(out):
    die("the grown bank does not reparse to its own tone list")
for x in back:
    if x[3]:
        for c in blib.children(x[1], x[3]):
            if c >= len(back):
                die("%s plays tone %d of %d" % (x[0], c, len(back)))
audio = nus3.build(out)
reparsed = nus3.parse(audio)
if [e["name"] for e in reparsed] != names or any(r["data"] != e["data"] for r, e in zip(reparsed, out)):
    die("the grown audio does not reparse to its own entries")
label_file = blib.tonelabel(names)
if blib.read_tonelabel(label_file) != {__import__("zlib").crc32(n.lower().encode()): i for i, n in enumerate(names)}:
    die("the grown .tonelabel does not index its own tones")

out_dir = os.path.join(SHIP, "sound", "bank", "fighter")
if not os.path.isdir(os.path.join(SHIP, "fighter")):
    die("no shipped tree -- run tools/relocate-slot.sh first")
os.makedirs(out_dir, exist_ok=True)
for colour in colours:
    for ext, data in (("nus3audio", audio), ("nus3bank", new_bank), ("tonelabel", label_file)):
        with open(os.path.join(out_dir, "se_pikachu_%s.%s" % (colour, ext)), "wb") as fh:
            fh.write(data)
donors = sorted({g[1] for g in grown})
containers = [g for g in grown if g[2] > 1]
print("  se_pikachu_%s (one copy per colour, %d): Pikachu's %d entries plus %d donor sound(s) under their own labels, %d tone(s) "
      "in all, from %d donor bank(s)%s"
      % (slot, len(colours), len(entries), len(grown), len(names), len(donors),
         "" if not containers else "; %d container(s) brought their children" % len(containers)))
