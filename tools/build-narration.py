#!/usr/bin/env python3
"""Gives Rat of Doom its own announcer calls: one on the character select screen, one on victory.

    python tools/build-narration.py

THE TWO CLIPS are the user's (2026-10-20): `work/announcer/pikachu busted.mp3` for the select
screen and `work/announcer/BOX PIKACHU.mp3` for the victory screen. They are not in the repo --
work/ is gitignored -- because they are the user's files, not this project's.

WHERE THEY GO. Every base-roster call lives in one bank, `sound/bank/narration/
vc_narration_characall` (112 tones, one per label; DLC fighters have their own banks, which the
game loads from a fixed list, so a new bank of ours would never be loaded). The two calls are
APPENDED to it under new labels, exactly as tools/build-sound-bank.py grows the fighter bank:
nothing already in it changes, so every other fighter's call is untouched. The labels:

    vc_narration_characall_ratofdoom            the select call    (characall_label_cNN)
    vc_narration_characall_ratofdoom_article    the victory call   (characall_label_article_cNN)

and plugin/src/charaslot/native.rs points Rat of Doom's ui_chara_db row at them, with
`is_article` on. Why the article label is the victory call is in that file.

THE TONE RECORDS are Pikachu's own call's record (`vc_narration_characall_pikachu`, tone 7), renamed
and with its sample count set to the new clip's, so the call plays at the announcer's own volume,
group and priority. THE AUDIO is encoded by tools/dspadpcm.py to the same 48 kHz mono IDSP the bank's
own calls use, and loudness-matched to Pikachu's call: the source clips sit about 10 dB under and
10 dB over it, and the victory clip clips. Set MATCH_LOUDNESS = False to ship them as they are.
On top of that match goes the user's VOLUME (2.5x), with peaks rounded under the ceiling where a clip has no room.

One more input: the copies of this .nus3audio that other card mods ship (MERGED below), whose
changed calls are carried in so that this file can replace theirs without silencing them.

Reads the vanilla bank from work/sound/arc/sound/bank/narration (pulled with tools/arc-fetch.sh and
tools/arc-pull/paths-sound.txt); writes ship/sound/bank/narration/vc_narration_characall.*.
"""
import importlib.util
import math
import os
import struct
import sys
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ARC = os.path.join(ROOT, "work", "sound", "arc", "sound", "bank", "narration")
SHIP = os.path.join(ROOT, "pikachu-moveset", "ship", "sound", "bank", "narration")
# THE TONE IDS THE PLUGIN NEEDS. A UI sound plays through the game's sound label table,
# sound/param/soundlabelinfo.sli (label -> bank id, tone id), and a label that is not in it never
# reaches a bank: the second build's calls were in the bank and still silent. The plugin adds the
# two labels to that table at load (plugin/src/charaslot/sli.rs), and the tone ids it gives them
# are decided here, so they are generated, never typed.
TONES_RS = os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "charaslot", "narration_tones.rs")
CLIPS = os.path.join(ROOT, "work", "announcer")
BANK = "vc_narration_characall"
TEMPLATE = "vc_narration_characall_pikachu"
CALLS = [
    ("vc_narration_characall_ratofdoom", "pikachu busted.mp3", "the select call"),
    ("vc_narration_characall_ratofdoom_article", "BOX PIKACHU.mp3", "the victory call"),
]
MATCH_LOUDNESS = True
PEAK_LIMIT = 32000
# THE USER'S VOLUME (2026-10-20, after hearing both calls in game: "increase the volume on both by
# 250%", read as 2.5 times what shipped, +8.0 dB). It is applied on top of the loudness match.
# "BOX PIKACHU" has the headroom for it. "pikachu busted" already peaked at full scale, as
# Pikachu's own call does, so plain 2.5x would clip about 2% of its samples. saturate() rounds
# those peaks under the ceiling instead: +7.0 dB of the +8.0, the most it has room for.
VOLUME = 2.5
KNEE = 0.8

# OTHER MODS ON THE CARD THAT REPLACE THIS SAME .nus3audio, folded in (2026-10-20). ARCropolis
# serves ONE file per path: a second mod shipping vc_narration_characall.nus3audio is a conflict
# (its error screen at boot, conflicts.json), and only one copy loads. The first build lost to
# Kermit over Ryu's 112-call copy, so tones 112 and 113 had no audio and both calls were silent.
# So every such mod's changed calls are carried into this file, and its own copy moves to
# /ultimate/disabled/narration-in-rat-of-doom/<mod>/ (work/skins-in/ops_narration_2026-10-20.py).
# Only the calls that differ from vanilla are taken, and their tone records stay vanilla's: those
# mods ship no .nus3bank, so this plays exactly what they played. Their copies are pulled into
# work/narr/card-<mod>/. If one of them is removed from the card, drop its row here.
MERGED = ["Kermit over Ryu"]


def load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(ROOT, "tools", name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


nus3 = load("nus3audio")
blib = load("nus3bank")
dsp = load("dspadpcm")


def hash40(name):
    return (len(name) << 32) | zlib.crc32(name.encode())


def write_tones_rs(template_tone, calls):
    lines = [
        "//! GENERATED by tools/build-narration.py -- do not edit. The announcer calls' tone ids in",
        "//! Rat of Doom's grown " + BANK + " bank; charaslot/sli.rs gives the game's sound",
        "//! label table an entry for each.",
        "",
        "/// hash40(\"%s\"): the call every new tone's record is copied from." % TEMPLATE,
        "pub const TEMPLATE_LABEL: u64 = %#x;" % hash40(TEMPLATE),
        "/// Its tone index in the bank. sli.rs checks the game's own entry for it says the same, which",
        "/// is what makes a bank tone index the right thing to write into the table.",
        "pub const TEMPLATE_TONE: u32 = %d;" % template_tone,
        "/// (hash40 of the label, its tone index in the bank, the label).",
        "pub const CALLS: [(u64, u32, &str); %d] = [" % len(calls),
    ]
    for label, tone in calls:
        lines.append("    (%#x, %d, \"%s\")," % (hash40(label), tone, label))
    lines.append("];")
    text = "".join(line + chr(10) for line in lines)
    old = open(TONES_RS, encoding="utf-8").read() if os.path.isfile(TONES_RS) else None
    if old != text:
        with open(TONES_RS, "w", encoding="utf-8", newline="") as fh:
            fh.write(text)


def saturate(pcm, gain, ceiling):
    """pcm times gain, with everything past KNEE of the ceiling bent smoothly (tanh) under it.

    Measured on "pikachu busted" at 2.5x, against the alternatives:
    - A look-ahead peak limiter came out only +3.8 to +4.8 dB louder. The clip is dense with
      full-scale peaks, so the limiter held the gain down most of the time.
    - Hard clipping came out +7.1 dB louder, but cut 2.35% of the samples flat.
    - This came out +7.0 dB louder, with 4.7% of the samples rounded instead of cut.
    Below the knee it is plain gain, so a clip with the headroom gets exactly VOLUME.
    Returns the samples and how many were bent."""
    k = KNEE * ceiling
    out = []
    bent = 0
    for v in pcm:
        x = v * gain
        a = abs(x)
        if a > k:
            bent += 1
            a = k + (ceiling - k) * math.tanh((a - k) / (ceiling - k))
        out.append(dsp.clamp16(int(round(math.copysign(a, x)))))
    return out, bent


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def rms(pcm):
    return math.sqrt(sum(x * x for x in pcm) / max(1, len(pcm)))


def renamed(rec, name):
    """A plain TONE record with its name replaced; the word run after the name is kept."""
    nl = rec[12]
    words_at = (13 + nl + 3) // 4 * 4
    nb = name.encode("ascii") + b"\0"
    head = bytes(rec[:12]) + bytes([len(nb)]) + nb
    head += b"\0" * ((-len(head)) % 4)
    return head + bytes(rec[words_at:])


def set_count(rec, rate, old_count, new_count):
    """The record with its one `rate, <channels>, count` run re-pointed at the new sample count."""
    b = bytearray(rec)
    n = len(b) // 4
    words = struct.unpack_from("<%dI" % n, b)
    hits = [i for i in range(n - 2) if words[i] == rate and words[i + 2] == old_count]
    if len(hits) != 1:
        die("the template tone does not name its audio's rate and length exactly once (%d places)" % len(hits))
    struct.pack_into("<I", b, 4 * (hits[0] + 2), new_count)
    return bytes(b)


for ext in ("nus3audio", "nus3bank", "tonelabel"):
    if not os.path.isfile(os.path.join(ARC, "%s.%s" % (BANK, ext))):
        die("%s.%s is not in work/sound/arc -- pull it with tools/arc-fetch.sh while Smash runs" % (BANK, ext))
entries = nus3.parse(open(os.path.join(ARC, BANK + ".nus3audio"), "rb").read())
bank = open(os.path.join(ARC, BANK + ".nus3bank"), "rb").read()
tones = blib.tones(bank)
if [t[0].lower() for t in tones] != [e["name"].lower() for e in entries]:
    die("the bank's tones and audio are not in the same order")
if blib.tonelabel([t[0] for t in tones]) != open(os.path.join(ARC, BANK + ".tonelabel"), "rb").read():
    die("the bank's .tonelabel does not rebuild exactly")
if blib.build(bank, [t[1] for t in tones]) != bank:
    die("the bank's .nus3bank does not rebuild exactly")
names = [t[0] for t in tones]
if TEMPLATE not in names:
    die("no %s in the bank" % TEMPLATE)
ti = names.index(TEMPLATE)
template_rec = tones[ti][1]
template_audio = entries[ti]["data"]
t_rate, t_count = struct.unpack(">II", template_audio[0x0C:0x14])
t_coefs = struct.unpack(">16h", template_audio[0x5C:0x7C])
t_pcm = dsp.decode([(t_coefs[i], t_coefs[i + 1]) for i in range(0, 16, 2)], template_audio[0xA0:], t_count)
target = rms(t_pcm)

records = [t[1] for t in tones]
out = list(entries)
report = []
for mod in MERGED:
    path = os.path.join(ROOT, "work", "narr", "card-" + mod, BANK + ".nus3audio")
    if not os.path.isfile(path):
        die("%s is missing -- pull %s's copy from /ultimate/disabled/narration-in-rat-of-doom/%s/sound/bank/narration/"
            % (path, mod, mod))
    theirs = nus3.parse(open(path, "rb").read())
    if [e["name"] for e in theirs] != names:
        die("%s's %s.nus3audio does not hold the vanilla calls in the vanilla order" % (mod, BANK))
    changed = [i for i in range(len(entries)) if theirs[i]["data"] != entries[i]["data"]]
    if not changed:
        die("%s's %s.nus3audio changes nothing; drop it from MERGED" % (mod, BANK))
    for i in changed:
        if out[i]["data"] != entries[i]["data"]:
            die("two merged mods both change %s" % names[i])
        key = entries[i]["key"]
        out[i] = dict(entries[i], data=theirs[i]["data"], key=(key[0], key[1], "new", i))
    report.append("carried from %s: %s" % (mod, ", ".join(names[i][len(BANK) + 1:] for i in changed)))
for label, clip, what in CALLS:
    if label in names:
        die("%s is already in the bank" % label)
    path = os.path.join(CLIPS, clip)
    if not os.path.isfile(path):
        die("%s is missing -- the user's clip for %s" % (path, what))
    pcm = dsp.read_pcm(path)
    gain = 1.0
    if MATCH_LOUDNESS:
        level = rms(pcm)
        peak = max(abs(x) for x in pcm) or 1
        gain = min(target / level if level > 0 else 1.0, PEAK_LIMIT / peak)
    matched = rms(pcm) * gain
    pcm, touched = saturate(pcm, gain * VOLUME, PEAK_LIMIT)
    louder = 20 * math.log10(rms(pcm) / matched) if matched > 0 else 0.0
    blob, n, snr = dsp.idsp(pcm)
    rec = set_count(renamed(template_rec, label), t_rate, t_count, n)
    records.append(rec)
    names.append(label)
    out.append(dict(entries[ti], id=len(out), name=label, data=blob, key=((1 << 40) + len(out), len(blob))))
    report.append("%s <- %s (%.2f s, match %+.1f dB, then x%g: %+.1f dB louder, %.2f%% of samples rounded, peak %d, SNR %.1f dB)"
                  % (label, clip, n / dsp.RATE, 20 * math.log10(gain), VOLUME, louder, 100.0 * touched / max(1, len(pcm)),
                     max(abs(v) for v in pcm), snr))

new_bank = blib.build(bank, records)
back = blib.tones(new_bank)
if [x[0] for x in back] != names:
    die("the grown bank does not reparse to its own tones")
audio = nus3.build(out)
back_audio = nus3.parse(audio)
if [e["name"] for e in back_audio] != names:
    die("the grown audio does not reparse to its own entries")
if [e["data"] for e in back_audio] != [e["data"] for e in out]:
    die("the grown audio does not hold the audio it was built from")
write_tones_rs(ti, [(label, names.index(label)) for label, _, _ in CALLS])
label_file = blib.tonelabel(names)
if blib.read_tonelabel(label_file) != {zlib.crc32(n.lower().encode()): i for i, n in enumerate(names)}:
    die("the grown .tonelabel does not index its own tones")
os.makedirs(SHIP, exist_ok=True)
for ext, data in (("nus3audio", audio), ("nus3bank", new_bank), ("tonelabel", label_file)):
    with open(os.path.join(SHIP, "%s.%s" % (BANK, ext)), "wb") as fh:
        fh.write(data)
print("  %s: %d calls plus Rat of Doom's two, %d in all; %d other mod(s)' copy folded in"
      % (BANK, len(entries), len(names), len(MERGED)))
for r in report:
    print("    " + r)
