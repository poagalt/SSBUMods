#!/usr/bin/env python3
"""Builds Rat of Doom's effect archive -- every donor effect his scripts name, and nothing else --
and ships it as a smashline effect transplant.

    python tools/build-effects.py

Writes, into the generated shipped tree:

    ship/effect/fighter/pikachu/transplant/ratofdoom/ef_ratofdoom.eff
    ship/effect/fighter/pikachu/transplant/ratofdoom/trail/<tex>.nutexb     sword-trail textures

and work/effects/ratofdoom-manifest.txt, the list of names the archive provides, which gate 4o
(tools/check-effects.py) checks every effect request against.

HOW THE ARCHIVE REACHES THE GAME. smashline's `load_fighter_effects` hook (main 0x60bfd8) loads
each folder under `effect/fighter/<fighter>/transplant/` as an extra effect archive for that
fighter, and the game's loader (main 0x355fea0) finds a folder's `.eff` and `.nutexb` files by
extension -- so the names in this folder are free. One merged archive rather than fourteen donor
ones because each donor's is 9-15 MB, and fourteen would add ~150 MB of effects to every match
with a Pikachu in it; this one carries only the emitter sets named.

WHERE THE NAMES COME FROM: the plugin source itself. Every `Hash40::new("<donor>_...")` that sits
in an effect call -- the generated move scripts and hand-written status code alike -- is a name the
archive must provide, so nothing is listed by hand and nothing can drift.

AND THE CLONED ARTICLES' OWN SCRIPTS, which are not in the plugin source at all: a clone runs its
donor's scripts, so a name only the article plays never appeared in the scan. Piranha Plant's
spikeball was the first to need it -- its Loop status plays `packun_spikeball_wind` while the ball
is being blown upward, and nothing of Pikachu's names it. Every ENABLED row of the Candidates table
in src/articles/mod.rs contributes the effect calls in its donor article's dumped scripts whose name
is the article's own (`packun_spikeball_*`) -- not every donor name, or the Cloud sword clone would
drag in his whole Final Smash (`cloud_final2_*`), which its scripts name and Rat of Doom never plays.

HOW IT IS MERGED, with KillzXGaming's EffectConverter v1.9 (vendor/tools/EffectConverter; VFX
version 22 is inside its supported range) to DUMP, and tools/effmerge to BUILD -- the converter's
own folder-to-archive path plus the texture-bank and model-bank re-saves v1.9 leaves commented out. Each donor archive is dumped once to
work/effects/dump/ef_<donor>/: a folder per emitter set (emitters with their own texture, model
and shader), `EmitterSetInfo.txt` for the order, and `NamcoFile.json` mapping each effect NAME to
a 1-based emitter-set ID. This copies the named sets into one folder, renumbers the name table to
the new order, and rebuilds. The result is re-dumped with the stock converter and every name
checked to resolve to the emitter set it was copied from, with every texture, model and shader in
that set byte-identical to the donor's (see `same_files`), or the build stops.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# ANY CHARACTER, NOT ONLY RAT OF DOOM (2026-10-21, mod-builder/app). The defaults are Rat of Doom's
# and its build is unchanged; the builder passes its own character's plugin source, mod tree, host
# and archive name, and --lenient, which skips a name or trail the local archives do not have
# instead of stopping (the builder's effects are an option, not a requirement).
_ap = argparse.ArgumentParser(description="Build a smashline effect transplant from the plugin source's donor effects.")
_ap.add_argument("--src", default=os.path.join(ROOT, "pikachu-moveset", "plugin", "src"))
# A weapon the plugin clones whose effects come with it (mod-builder/app's cloned articles):
# "donor:article". Every donor-prefixed effect its own scripts name is carried -- Mii Gunner's
# forward-air bullet is nothing but `miigunner_atk_air_bullet`, which the donor_article prefix
# test below would miss.
_ap.add_argument("--weapon", action="append", default=[])
_ap.add_argument("--ship", default=os.path.join(ROOT, "pikachu-moveset", "ship"))
_ap.add_argument("--fighter", default="pikachu", help="the host, whose own effects are not donors")
_ap.add_argument("--name", default="ratofdoom", help="the transplant folder and archive name (ef_<name>.eff)")
_ap.add_argument("--no-articles", action="store_true", help="the source has no src/articles/mod.rs Candidates table")
_ap.add_argument("--lenient", action="store_true", help="skip names and trails the local archives lack")
ARGS = _ap.parse_args()
SRC = ARGS.src
SHIP = ARGS.ship
HOST = ARGS.fighter
ARC = os.path.join(ROOT, "work", "effects", "arc", "effect", "fighter")
DUMP = os.path.join(ROOT, "work", "effects", "dump")
BUILD = os.path.join(ROOT, "work", "effects", "build-%s" % ARGS.name) if ARGS.name != "ratofdoom" else \
    os.path.join(ROOT, "work", "effects", "build")
MANIFEST = os.path.join(ROOT, "work", "effects", "%s-manifest.txt" % ARGS.name)
TOOL = os.path.join(ROOT, "vendor", "tools", "EffectConverter", "v1.9", "EffectConverter.exe")
OUT_DIR = os.path.join(SHIP, "effect", "fighter", HOST, "transplant", ARGS.name)
NAME = "ef_%s" % ARGS.name
SKIPPED = []


DOTNET = os.path.join(ROOT, "vendor", "tools", "dotnet", "dotnet.exe")
MERGE = os.path.join(ROOT, "vendor", "tools", "effmerge", "effmerge.dll")


def same_files(src, got, name):
    """EVERY FILE of an emitter set, compared byte for byte against its re-dump.

    Textures, models and shaders must be identical. Emitter data may differ ONLY in
    ShaderReferences -- the rebuild gives each emitter's shader a new index in the merged shader
    list, and that index points at a byte-identical shader. This is the check that caught both of
    EffectConverter v1.9's skipped re-saves (its texture and model banks came out as the BASE
    file's), so it is not optional.
    """
    for base, _dirs, files in os.walk(src):
        for f in files:
            a = os.path.join(base, f)
            b = os.path.join(got, os.path.relpath(a, src))
            if not os.path.isfile(b):
                die("%s: %s is missing after the rebuild" % (name, os.path.relpath(a, src)))
            A, B = open(a, "rb").read(), open(b, "rb").read()
            if A == B:
                continue
            if f == "EmitterData.json":
                ja = json.load(open(a, encoding="utf-8"))
                jb = json.load(open(b, encoding="utf-8"))
                ja.pop("ShaderReferences", None)
                jb.pop("ShaderReferences", None)
                if ja == jb:
                    continue
            elif f == "EmitterData.bin" and len(A) == len(B) and sum(x != y for x, y in zip(A, B)) <= 4:
                continue
            die("%s: %s changed in the rebuild" % (name, os.path.relpath(a, src)))


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def shader_banks(path):
    """[(section, variations, memory pool size)] of an archive's two shader banks: the GRSN
    section's BNSH and its GRSC child's (the compute shaders). Read from the file the way the game
    reads it (main 0x9a6e0 TraceShaderBinaryArray), so the check below sees what the game will."""
    b = open(path, "rb").read()
    vfx = struct.unpack_from("<h", b, 0xE)[0] * 0x1000
    off, out = vfx + struct.unpack_from("<H", b, vfx + 0x16)[0], []

    def bank(sec):
        binoff = struct.unpack_from("<I", b, sec + 0x14)[0]
        s = sec + binoff
        if binoff == 0xFFFFFFFF or b[s:s + 4] != b"BNSH":
            return None
        g = s + struct.unpack_from("<H", b, s + 0x16)[0]
        count = struct.unpack_from("<I", b, g + 0x1C)[0]
        pool = struct.unpack_from("<Q", b, g + 0x28)[0]
        return count, struct.unpack_from("<I", b, s + pool + 4)[0]

    while True:
        child, nxt = struct.unpack_from("<II", b, off + 8)
        if b[off:off + 4] == b"GRSN":
            out.append(("GRSN",) + (bank(off) or (0, 0)))
            c = off + child if child != 0xFFFFFFFF else None
            while c:
                if b[c:c + 4] == b"GRSC":
                    out.append(("GRSC",) + (bank(c) or (0, 0)))
                cn = struct.unpack_from("<I", b, c + 12)[0]
                c = c + cn if cn != 0xFFFFFFFF else None
        if nxt == 0xFFFFFFFF:
            return out
        off += nxt


def donors_available():
    return sorted(d for d in os.listdir(ARC) if os.path.isfile(os.path.join(ARC, d, "ef_%s.eff" % d)))


def wanted_names(donors):
    """Effect names the plugin requests whose prefix is a donor -- by call SHAPE, like gate 4o."""
    names, trails = set(), set()
    call = re.compile(r"(macros::[A-Za-z0-9_]*(?:EFFECT|AFTER_IMAGE)[A-Za-z0-9_]*|EffectModule::\w+)\(")
    for base, _dirs, files in os.walk(SRC):
        for f in files:
            if not f.endswith(".rs"):
                continue
            # WHOLE CALLS, ACROSS LINES: a call written over several lines (the Revenge aura's
            # EFFECT_FOLLOW) puts its name on a later line than the macro, and a per-line scan
            # missed it. Comments are blanked first so a quoted example cannot count.
            text = re.sub(r"//[^\n]*", "", open(os.path.join(base, f), encoding="utf-8").read())
            spans = []
            for m in call.finditer(text):
                depth, i = 1, m.end()
                while i < len(text) and depth:
                    depth += {"(": 1, ")": -1}.get(text[i], 0)
                    i += 1
                spans.append(text[m.end():i])
            # AND THE RAW FORM mod-builder/app writes for a macro the crate lacks: `{ clear_lua_stack();
            # push_lua_stack(&mut (Hash40::new("x")).into()); ... sv_animcmd::EFFECT_FOLLOW_NO_SCALE(..) }`
            # on one line, the names pushed BEFORE the call.
            spans += [ln for ln in text.split("\n") if re.search(r"sv_animcmd::[A-Z0-9_]*(?:EFFECT|AFTER_IMAGE)[A-Z0-9_]*\(", ln)]
            for span in spans:
                for n in re.findall(r'Hash40::new\("([a-z0-9_]+)"\)', span):
                    if n.startswith("tex_"):
                        trails.add(n)
                    elif n.split("_")[0] in donors and n.split("_")[0] != HOST:
                        names.add(n)
    for spec in ARGS.weapon:
        donor, _, article = spec.partition(":")
        scripts = os.path.join(ROOT, "vendor", "SSBU-Dumped-Scripts", "smashline", "lua2cpp_%s" % donor,
                               "%s_%s" % (donor, article))
        if donor not in donors or not os.path.isdir(scripts):
            continue
        for f in sorted(os.listdir(scripts)):
            text = open(os.path.join(scripts, f), encoding="utf-8").read()
            for m in call.finditer(text):
                depth, i = 1, m.end()
                while i < len(text) and depth:
                    depth += {"(": 1, ")": -1}.get(text[i], 0)
                    i += 1
                for n in re.findall(r'Hash40::new\("([a-z0-9_]+)"\)', text[m.end():i]):
                    if n.startswith(donor + "_"):
                        names.add(n)
    for donor, article in cloned_articles():
        scripts = os.path.join(ROOT, "vendor", "SSBU-Dumped-Scripts", "smashline", "lua2cpp_%s" % donor,
                               "%s_%s" % (donor, article))
        if not os.path.isdir(scripts):
            continue
        for f in sorted(os.listdir(scripts)):
            text = open(os.path.join(scripts, f), encoding="utf-8").read()
            for m in call.finditer(text):
                depth, i = 1, m.end()
                while i < len(text) and depth:
                    depth += {"(": 1, ")": -1}.get(text[i], 0)
                    i += 1
                for n in re.findall(r'Hash40::new\("([a-z0-9_]+)"\)', text[m.end():i]):
                    if n.startswith("%s_%s" % (donor, article)) and donor in donors:
                        names.add(n)
    return names, trails


def cloned_articles():
    """(donor, donor_article) for every ENABLED row of src/articles/mod.rs's Candidates table."""
    rows = []
    if ARGS.no_articles or not os.path.isfile(os.path.join(SRC, "articles", "mod.rs")):
        return rows
    for line in open(os.path.join(SRC, "articles", "mod.rs"), encoding="utf-8"):
        t = line.strip()
        if not t.startswith("Candidate {") or "enabled: true" not in t:
            continue
        d = re.search(r'donor: "([a-z0-9_]+)"', t)
        a = re.search(r'donor_article: "([a-z0-9_]+)"', t)
        if d and a:
            rows.append((d.group(1), a.group(1)))
    return rows


def dump(donor):
    d = os.path.join(DUMP, "ef_%s" % donor)
    if os.path.isfile(os.path.join(d, "NamcoFile.json")):
        return d
    os.makedirs(DUMP, exist_ok=True)
    shutil.copyfile(os.path.join(ARC, donor, "ef_%s.eff" % donor), os.path.join(DUMP, "ef_%s.eff" % donor))
    subprocess.run([TOOL, "ef_%s.eff" % donor], cwd=DUMP, capture_output=True)
    if not os.path.isfile(os.path.join(d, "NamcoFile.json")):
        die("EffectConverter did not dump ef_%s.eff" % donor)
    return d


def load_dump(d):
    names = json.load(open(os.path.join(d, "NamcoFile.json"), encoding="utf-8"))
    order = json.load(open(os.path.join(d, "EmitterSetInfo.txt"), encoding="utf-8"))["Order"]
    return names, order


def main():
    if not os.path.isfile(TOOL):
        die("no EffectConverter at %s" % TOOL)
    if not os.path.isdir(os.path.join(SHIP, "fighter")):
        die("no shipped tree -- run tools/relocate-slot.sh first")
    donors = donors_available()
    names, trails = wanted_names(donors)
    if not names:
        die("no donor effect names found in the plugin source")

    # ---- gather: each name -> (donor, its entry, the emitter-set folder it points at) --------------
    picked = []
    by_donor = {}
    for n in sorted(names):
        donor = n.split("_")[0]
        if donor not in by_donor:
            by_donor[donor] = (dump(donor),) + load_dump(dump(donor))
        d, table, order = by_donor[donor]
        entry = next((e for e in table if e["Name"].lower() == n), None)
        if entry is None:
            if ARGS.lenient:
                SKIPPED.append("%s (not in ef_%s.eff)" % (n, donor))
                continue
            die("%s is not in ef_%s.eff" % (n, donor))
        if entry["ExternalModelFlag"] or entry["Variants"]:
            if ARGS.lenient:
                SKIPPED.append("%s (external models or variants)" % n)
                continue
            die("%s uses external models or variants, which this merge does not carry" % n)
        sid = entry["EmitterSet_ID"]
        if not 0 < sid <= len(order):
            die("%s points at emitter set %d of %d" % (n, sid, len(order)))
        picked.append((n, donor, entry, order[sid - 1]))

    # ---- assemble one dump folder -----------------------------------------------------------------
    work = os.path.join(BUILD, NAME)
    shutil.rmtree(BUILD, ignore_errors=True)
    os.makedirs(work)
    # THE LARGEST DONOR'S Base.ptcl, not the first one's. The converter clears every emitter,
    # shader, texture and model out of the base before rebuilding, but the base's own containers
    # still frame the result -- built on Cloud's (the alphabetically first), a merged archive
    # came back with a Kazuya texture listed in its descriptor table and missing from its BNTX,
    # which the converter itself then refused to read. Each donor round-trips cleanly on its own.
    base = max((v[0] for v in by_donor.values()),
               key=lambda d: os.path.getsize(os.path.join(d, "Base.ptcl")))
    for f in ("Base.ptcl", "PtclHeader.txt"):
        shutil.copyfile(os.path.join(base, f), os.path.join(work, f))
    new_order, set_index, new_table = [], {}, []
    for n, donor, entry, folder in picked:
        key = (donor, folder)
        if key not in set_index:
            dst = folder if folder not in new_order else "%s_%s" % (donor, folder)
            shutil.copytree(os.path.join(by_donor[donor][0], folder), os.path.join(work, dst))
            new_order.append(dst)
            set_index[key] = len(new_order)          # 1-based, as the game's table is
        e = dict(entry)
        e["EmitterSet_ID"] = set_index[key]
        new_table.append(e)
    json.dump({"Order": new_order}, open(os.path.join(work, "EmitterSetInfo.txt"), "w"), indent=2)
    json.dump(new_table, open(os.path.join(work, "NamcoFile.json"), "w"), indent=2)

    # ---- rebuild with tools/effmerge (EffectConverter's own path plus the re-saves it skips) -------
    # Rebuilt when its source is newer than the build, so a fix to it is never silently skipped.
    src_cs = os.path.join(ROOT, "tools", "effmerge", "Program.cs")
    if not os.path.isfile(MERGE) or os.path.getmtime(src_cs) > os.path.getmtime(MERGE):
        r = subprocess.run([DOTNET, "build", "-c", "Release", "-o", os.path.dirname(MERGE)],
                           cwd=os.path.join(ROOT, "tools", "effmerge"), capture_output=True, text=True)
        if not os.path.isfile(MERGE):
            die("could not build tools/effmerge:\n%s" % r.stdout[-2000:])
    built = os.path.join(BUILD, NAME + "_NEW.eff")
    r = subprocess.run([DOTNET, MERGE, NAME, built], cwd=BUILD, capture_output=True, text=True)
    if r.returncode != 0 or not os.path.isfile(built):
        die("effmerge failed:\n%s" % (r.stdout[-2000:] + r.stderr[-2000:]))

    # ---- verify the shader banks: neither may be empty -------------------------------------------
    # An empty bank's memory pool has size 0, which NVN refuses, and the game aborts on the next call
    # into it while it loads the match (crash report 01792615761, 2026-10-21: Article Test, a
    # Mii Gunner bullet that uses no compute shader). tools/effmerge keeps the base file's compute
    # shaders for that case; this is the backstop for anything else that produces one.
    banks = shader_banks(built)
    if len(banks) != 2 or any(count == 0 or pool == 0 for _s, count, pool in banks):
        die("a shader bank in the merged archive is empty (%s): the game would crash loading it"
            % ", ".join("%s %d variation(s), pool 0x%x" % x for x in banks))

    # ---- verify by re-dumping: every name resolves to the set it was copied from ------------------
    check = os.path.join(BUILD, "verify")
    os.makedirs(check)
    shutil.copyfile(built, os.path.join(check, NAME + ".eff"))
    subprocess.run([TOOL, NAME + ".eff"], cwd=check, capture_output=True)
    vt, vo = load_dump(os.path.join(check, NAME))
    for n, donor, entry, folder in picked:
        e = next((x for x in vt if x["Name"].lower() == n), None)
        if e is None or vo[e["EmitterSet_ID"] - 1] not in (folder, "%s_%s" % (donor, folder)):
            die("verification failed for %s" % n)
        same_files(os.path.join(by_donor[donor][0], folder),
                   os.path.join(check, NAME, vo[e["EmitterSet_ID"] - 1]), n)

    # ---- ship -------------------------------------------------------------------------------------
    shutil.rmtree(OUT_DIR, ignore_errors=True)
    os.makedirs(OUT_DIR)
    shutil.copyfile(built, os.path.join(OUT_DIR, NAME + ".eff"))
    shipped_trails = []
    for t in sorted(trails):
        donor = t[len("tex_"):].split("_")[0]
        p = os.path.join(ARC, donor, "trail", t + ".nutexb")
        if not os.path.isfile(p):
            if ARGS.lenient:
                SKIPPED.append("%s (trail texture not pulled)" % t)
                continue
            die("trail texture %s is not in work/effects/arc (pull effect/fighter/%s/trail)" % (t, donor))
        os.makedirs(os.path.join(OUT_DIR, "trail"), exist_ok=True)
        shutil.copyfile(p, os.path.join(OUT_DIR, "trail", t + ".nutexb"))
        shipped_trails.append(t)
    with open(MANIFEST, "w", encoding="utf-8", newline="\n") as fh:
        for n, *_ in picked:
            fh.write(n + "\n")
        for t in shipped_trails:
            fh.write(t + "\n")
    size = os.path.getsize(os.path.join(OUT_DIR, NAME + ".eff"))
    print("  %s.eff: %d effects from %d donors in %d emitter sets, %.1f MB; %d trail texture(s)"
          % (NAME, len(picked), len(by_donor), len(new_order), size / 1e6, len(shipped_trails)))
    for x in SKIPPED:
        print("  skipped %s" % x)


if __name__ == "__main__":
    main()
