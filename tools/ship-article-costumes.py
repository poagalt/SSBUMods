#!/usr/bin/env python3
"""Ships the added articles' files in every one of Pikachu's own costumes, as real files.

    python tools/ship-article-costumes.py      (build.sh 3c4, after relocate-slot.sh)

WHY (2026-10-21, two crashes loading a match with a vanilla Pikachu and a Rat of Doom). When a
fighter is set up for a fight, the game preloads the model of every article its KIND owns, for that
fighter's costume (main 0x17eeaa0 -> 0x17eeee0 -> 0x17dde90 -> 0x35c2890). This mod's cloned
articles are added to the Pikachu kind, so a vanilla Pikachu preloads them too, at his own costume.

  1. Nothing there: the model.numdlb lookup read a null entry (crash report 01792569856).
  2. Declared as shares of the first colour's files: the numdlb was found, its mesh and skeleton
     were found by name, and building the model read a null (01792570995, main 0x35c7aa0). Shares
     into one of Pikachu's EXISTING costume folders register the name and not the data, although
     the same shares into the added c121-c127 load fine.

So each vanilla costume gets real copies, the way the c00-based config of the first builds
shipped real files into c00, and gen-config.py declares them. A vanilla Pikachu loads them and
never spawns them. Copied from the first colour (c120), after relocation, so the copies are the
files that colour ships.
"""
import os
import re
import shutil
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SHIP = os.path.join(ROOT, "pikachu-moveset", "ship")
ARCMAP = os.path.join(ROOT, "work", "acquire", "arc-paths.txt")
FIGHTER = "pikachu"
FIRST = "c120"

if not os.path.isfile(ARCMAP):
    sys.exit("  REFUSING: no archive map at work/acquire/arc-paths.txt")
arc = open(ARCMAP, encoding="utf-8", errors="replace").read().split("\n")
vanilla_dirs = {m.group(1) for m in (re.match(r"^fighter/%s/((?:model|motion)/[a-z0-9_]+)/" % FIGHTER, x) for x in arc) if m}
host_costumes = sorted({m.group(1) for m in (re.match(r"^fighter/%s/[^/]+/[^/]+/(c0[0-7])/" % FIGHTER, x) for x in arc) if m})

copied = 0
articles = set()
for kind in ("model", "motion"):
    base = os.path.join(SHIP, "fighter", FIGHTER, kind)
    if not os.path.isdir(base):
        continue
    for art in sorted(os.listdir(base)):
        src = os.path.join(base, art, FIRST)
        if "%s/%s" % (kind, art) in vanilla_dirs or not os.path.isdir(src):
            continue
        articles.add(art)
        for c in host_costumes:
            dst = os.path.join(base, art, c)
            os.makedirs(dst, exist_ok=True)
            for f in os.listdir(src):
                shutil.copyfile(os.path.join(src, f), os.path.join(dst, f))
                copied += 1
print("  added articles (%s): %d file(s) copied into %s's own costumes %s"
      % (", ".join(sorted(articles)), copied, FIGHTER, " ".join(host_costumes)))
