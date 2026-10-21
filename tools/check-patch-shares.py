#!/usr/bin/env python3
"""No added colour depends on a patch file it does not physically hold (check.sh gate 4t).

    python -I tools/check-patch-shares.py

A PATCH FILE APPLIES ONLY WHERE IT IS A REAL FILE (2026-10-21: "George's up b and monado art
don't appear to work, and instead freeze the character"). ARCropolis hands .yml, .motdiff, .prcx,
.prcxml, .stdatx, .stprmx, .xmsbt and .patch3audio files to its patch handlers from the files a
mod holds; a config.json share of one is just a name, and the file it stands beside keeps its
vanilla content. George's motion_list.yml was shipped in c120 and shared to c121-c127, so those
colours ran Diddy Kong's motion list. Every colour but the first is all shares, so a slot may ship
no patch file under fighter/, and no share may name one.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TREES = sys.argv[1:] or [os.path.join(ROOT, "pikachu-moveset", "ship"), os.path.join(ROOT, "work", "george", "ship")]
PATCH = (".yml", ".motdiff", ".prcx", ".prcxml", ".stdatx", ".stdatxml", ".stprmx", ".stprmxml",
         ".xmsbt", ".patch3audio")

rc = 0
for tree in TREES:
    if not os.path.isdir(tree):
        continue
    name = os.path.relpath(tree, ROOT).replace(os.sep, "/")
    bad = []
    fighter = os.path.join(tree, "fighter")
    for base, _dirs, files in os.walk(fighter):
        for f in files:
            if f.endswith(PATCH):
                bad.append("ships " + os.path.relpath(os.path.join(base, f), tree).replace(os.sep, "/"))
    cfg = os.path.join(tree, "config.json")
    n = 0
    if os.path.isfile(cfg):
        c = json.load(open(cfg, encoding="utf-8"))
        for key in ("share-to-added", "share-to-vanilla"):
            for src, dsts in c.get(key, {}).items():
                for p in [src] + (dsts if isinstance(dsts, list) else [dsts]):
                    n += 1
                    if p.endswith(PATCH):
                        bad.append("%s names %s" % (key, p))
    if bad:
        rc = 1
        print("  FAIL %s: %d patch file(s) a colour cannot read through a share:" % (name, len(bad)))
        for b in bad[:12]:
            print("         " + b)
        if len(bad) > 12:
            print("         ... and %d more" % (len(bad) - 12))
    else:
        print("  ok  %s: no patch file under fighter/, none among %d shared path(s)" % (name, n))
sys.exit(rc)
