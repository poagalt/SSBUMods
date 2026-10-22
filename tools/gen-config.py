#!/usr/bin/env python3
"""Writes the shipped tree's config.json: the ARCropolis declaration of Rat of Doom's added slots.

The first colour (RAT_COSTUME, c120) holds the files; every other colour in RAT_COSTUMES shares
them. See "the other colours" below.

WHY THIS REPLACED gen-config.sh. The old generator emitted two keys -- `new-dir-files` and
`share-to-added` -- because the mod replaced Pikachu's own costumes and a replacement needs no
declaring beyond the files it adds. An ADDED slot is a different thing: the directory does not
exist until the config says so, and every file the slot needs has to be either shipped or pointed
at a file that already exists. That is four keys and a few hundred entries of bookkeeping, which is
bad shell and fine Python.

THE SHAPE IS READ OFF TWO WORKING MODS, NOT INVENTED. `Documents/switch/Sans Moveset` (palutena
c120-c127) and `Gogeta Moveset` (minmin c103-c110) are the same tool's output and agree structurally,
which is what makes the rules below derivable rather than guessed:

  new-dir-infos       five per slot: `fighter/X/cN`, and `camera/`, `movie/`, `result/`,
                      `kirbycopy/` beside it. This is what brings the directory into existence.
  new-dir-infos-base  five per slot, and NOTE THE DIFFERENT PATH ORDER -- the infos are
                      `fighter/X/camera/cN` while the bases are keyed `fighter/X/cN/camera`.
                      Transcribed from Sans rather than derived; getting it backwards is the kind
                      of thing that produces a slot the game half-knows about.
  new-dir-files       what each of those directories contains, bucketed by family (below).
  share-to-added      every path the slot needs that the mod does NOT ship, pointed at vanilla c00's
                      copy. This is why Sans's c121-c127 cost almost nothing.

THE BUCKETS, also read off Sans's own `new-dir-files`:

  fighter/X/cN            effect/fighter/X/*, fighter/X/model/*, fighter/X/motion/*,
                          sound/bank/fighter/*, sound/bank/fighter_voice/*
  fighter/X/camera/cN     camera/fighter/X/cN/*
  fighter/X/kirbycopy/cN  fighter/kirby/model/copy_X_cap/cN/*, fighter/kirby/motion/Xbody/cN/*
  fighter/X/movie/cN      empty for Pikachu -- he has no per-costume movie paths at all
  fighter/X/result/cN     likewise

THE ORACLE IS THE ARCHIVE MAP. `work/acquire/arc-paths.txt` is all 590,711 real paths;
`extracted/` is a partial mirror and using it mis-declared 308 paths the last time it was trusted
here (see the note this file inherits from gen-config.sh). A missing map is a hard failure now
rather than a fallback, because an added slot declared from a partial list is a slot with holes in
it, and the symptom is a crash on load rather than a missing animation.

Regenerate with:  python tools/gen-config.py

ANOTHER MOD'S ROW (2026-10-20, George's slot on Diddy Kong): the same rules declare any added
row. The fighter, the costume list's name in charaslot/mod.rs, the row's name_id, and a listing of
the mod's files stand in for Rat of Doom's defaults:

    python tools/gen-config.py --fighter diddy --costumes GEORGE_COSTUMES --name george \
        --listing work/george/ship.txt --out work/george/ship/config.json
"""
import argparse
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SHIP = os.path.join(ROOT, "pikachu-moveset", "ship")
ARCMAP = os.path.join(ROOT, "work", "acquire", "arc-paths.txt")
CHARASLOT = os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "charaslot", "mod.rs")
ap = argparse.ArgumentParser(description="Declare an added row's slots for ARCropolis.")
ap.add_argument("--fighter", default="pikachu")
ap.add_argument("--costumes", default="RAT_COSTUMES", help="the costume list's const in charaslot/mod.rs")
ap.add_argument("--name", default="ratofdoom", help="the row's name_id, which names its portraits")
ap.add_argument("--listing", help="the mod's files, one relative path per line, instead of walking ship/")
ap.add_argument("--out", help="where to write config.json (default: ship/config.json)")
ap.add_argument("--cmn-extra", default="",
                help="shipped files, comma-separated, to declare under fighter/<fighter>/cmn so they load with "
                     "every fighter of the kind (mod-builder/app's copies of a donor's vl.prc)")
ap.add_argument("--costume-extra", default="",
                help="shipped files, comma-separated, to declare under each of the row's own costume directories "
                     "(fighter/<fighter>/cNN), which load whenever that costume is in the match: mod-builder/app's "
                     "copies of a donor's vl.prc for a weapon that reads it when it spawns")
ap.add_argument("--host-extra", default="",
                help="the same, under the host's own eight costumes too: for a weapon every fighter of the kind "
                     "carries, whose class reads the copy while the match loads")
ap.add_argument("--costume-list", help="the row's costumes as a comma list (mod-builder/app's characters, "
                "whose rows are data rather than consts in charaslot/mod.rs)")
args = ap.parse_args()
OUT = args.out or os.path.join(SHIP, "config.json")
FIGHTER = args.fighter


def die(msg):
    sys.stderr.write("  %s\n" % msg)
    sys.exit(1)


# ---- the slot number, from the plugin's own declaration -------------------------------------
# Same parse as tools/relocate-slot.sh, on purpose: if the two ever read it differently, the one
# that is wrong ships a declaration for a directory nothing was moved into.
try:
    src = open(CHARASLOT, encoding="utf-8").read()
except OSError:
    die("cannot read %s to get the slot number" % CHARASLOT)
m = re.search(r"^pub const RAT_COSTUME: usize = (\d+);", src, re.M)
if not m:
    die("no `pub const RAT_COSTUME: usize = N;` in plugin/src/charaslot/mod.rs")
slot = int(m.group(1))
if slot > 127:
    die("RAT_COSTUME is %d; 0-127 only" % slot)
# THE COLOURS (2026-10-20: several players may pick Rat of Doom). The first holds the files; the
# rest share them, as Sans's c121-c127 share his c120.
if args.costume_list:
    costumes = [int(x) for x in args.costume_list.split(",") if x.strip()]
    slot = costumes[0] if costumes else -1
else:
    m = re.search(r"^pub const %s: &\[usize\] = &\[([0-9, ]+)\];" % re.escape(args.costumes), src, re.M)
    if not m:
        die("no one-line `pub const %s: &[usize] = &[...];` in plugin/src/charaslot/mod.rs" % args.costumes)
    costumes = [int(x) for x in m.group(1).split(",") if x.strip()]
    if args.costumes != "RAT_COSTUMES":
        slot = costumes[0] if costumes else -1
if not costumes or costumes[0] != slot or any(c > 127 or c < 8 for c in costumes) or len(set(costumes)) != len(costumes):
    die("%s %s must start at its slot (%d), be distinct, and stay within 8-127 (0-7 are the host's own; 127 is this project's ceiling)"
        % (args.costume_list or args.costumes, costumes, slot))
rat = "c%02d" % slot
others = ["c%02d" % c for c in costumes[1:]]

if not os.path.isfile(ARCMAP) or os.path.getsize(ARCMAP) == 0:
    die("no archive map at work/acquire/arc-paths.txt -- an added slot cannot be declared from the "
        "partial extraction; pull it with tools/arc-fetch.sh")

arc = set(open(ARCMAP, encoding="utf-8", errors="replace").read().split("\n"))
arc.discard("")

# ---- what the slot is made of ----------------------------------------------------------------
# Each entry: (bucket suffix, predicate over a vanilla c00 path). The predicates are prefix tests
# rather than globs so that a path family we have not thought about lands nowhere and is counted,
# instead of being silently swept into the main bucket.
MAIN = ""
BUCKETS = [
    (MAIN, (
        "effect/fighter/%s/" % FIGHTER,
        "fighter/%s/model/" % FIGHTER,
        "fighter/%s/motion/" % FIGHTER,
        "sound/bank/fighter/",
        "sound/bank/fighter_voice/",
    )),
    ("camera", ("camera/fighter/%s/" % FIGHTER,)),
    # BOTH SPELLINGS OF THE COPY MOTION, because the two reference mods do not share one.
    # Palutena's is `fighter/kirby/motion/palutenabody/`; Pikachu's is
    # `fighter/kirby/motion/copy_pikachu_cap/`, which the unbucketed report below found by
    # leaving four of his paths out on the first run rather than sweeping them somewhere wrong.
    ("kirbycopy", (
        "fighter/kirby/model/copy_%s_cap/" % FIGHTER,
        "fighter/kirby/motion/copy_%s_cap/" % FIGHTER,
        "fighter/kirby/motion/%sbody/" % FIGHTER,
    )),
    ("movie", ("fighter/%s/movie/" % FIGHTER,)),
    ("result", ("fighter/%s/result/" % FIGHTER,)),
]

# A costume component is a whole path element (`/c00/`) or the `_c00` suffix the sound banks use.
# The leading `c00` in 23 shipped animation FILENAMES (`c00attack11.nuanmb`) is SSBU's animation
# group naming and is not a costume -- rewriting one breaks the motion_list entry that names it,
# so both patterns below are anchored to avoid it.
DIR_C00 = re.compile(r"/c00/")
SFX_C00 = re.compile(r"_c00(\.[A-Za-z0-9]+)$")


# A PATH IS THE HOST'S BY A WHOLE NAME, NOT A SUBSTRING (review, 2026-10-21). The main bucket's
# sound-bank prefixes are every fighter's, and `FIGHTER in p` let a host whose name is inside
# another's take that fighter's banks: `--fighter mario` declared se_mariod_c120, and likewise
# samus/samusd, pit/pitb, link/younglink/toonlink, koopa/koopajr. The host is a whole path element
# (`fighter/mario/`, `effect/fighter/mario/`) or its banks' `se_mario_` / `vc_mario_` prefix (the
# trailing underscore keeps `vc_mariod_` out and `vc_mario_cheer_` in); Kirby's
# copy paths pass on `/kirby/` and their buckets name the host exactly.
OWN = re.compile(r"(^|/)%s(/|$)|(^|/)(se|vc)_%s_" % (re.escape(FIGHTER), re.escape(FIGHTER)))


def belongs(p):
    return "/kirby/" in p or OWN.search(p) is not None


def to_slot(p):
    if DIR_C00.search(p):
        return DIR_C00.sub("/%s/" % rat, p, count=1)
    if SFX_C00.search(p):
        return SFX_C00.sub(r"_%s\1" % rat, p, count=1)
    return None


def bucket_of(p):
    for name, prefixes in BUCKETS:
        if any(p.startswith(x) for x in prefixes):
            return name
    return None


# Every vanilla path that belongs to Pikachu's costume 0, by bucket, as {slot path: vanilla path}.
need = {name: {} for name, _ in BUCKETS}
unbucketed = []
for p in arc:
    if not belongs(p):
        continue
    tgt = to_slot(p)
    if tgt is None or tgt == p:
        continue
    b = bucket_of(p)
    if b is None:
        if OWN.search(p):
            unbucketed.append(p)
        continue
    need[b][tgt] = p

# ---- what we actually ship --------------------------------------------------------------------
shipped = set()
if args.listing:
    for line in open(args.listing, encoding="utf-8"):
        rel = line.strip().lstrip("/")
        if rel and rel != "config.json":
            shipped.add(rel)
else:
    if not os.path.isdir(os.path.join(SHIP, "fighter", FIGHTER)):
        die("no shipped tree at %s -- run tools/relocate-slot.sh first" % SHIP)
    for base, _dirs, files in os.walk(SHIP):
        for f in files:
            rel = os.path.relpath(os.path.join(base, f), SHIP).replace(os.sep, "/")
            if rel != "config.json":
                shipped.add(rel)

# A shipped path under the slot that vanilla has no c00 counterpart for is a genuinely NEW file --
# the grafted articles (bow, cshot, fusionsword, parachute) are all of them. It still has to be
# declared, or the directory the game builds will not contain it.
slot_dir = "/%s/" % rat
extra = sorted(p for p in shipped
               if slot_dir in p and p not in need[MAIN] and bucket_of(p.replace(slot_dir, "/c00/")) == MAIN)

# ---- emit ---------------------------------------------------------------------------------------
infos = ["fighter/%s/%s" % (FIGHTER, rat)]
bases = {}
for name, _ in BUCKETS:
    if name:
        infos.append("fighter/%s/%s/%s" % (FIGHTER, name, rat))
# Transcribed from Sans; see the header on the reversed path order.
for sub in ("camera", "cmn"):
    bases["fighter/%s/%s/%s" % (FIGHTER, rat, sub)] = "fighter/%s/c00/%s" % (FIGHTER, sub)
for sub in ("cmn", "bodymotion", "sound"):
    bases["fighter/%s/kirbycopy/%s/%s" % (FIGHTER, rat, sub)] = \
        "fighter/%s/kirbycopy/c00/%s" % (FIGHTER, sub)

new_dir_files = {}
share_to_added = {}
for name, _ in BUCKETS:
    key = "fighter/%s/%s" % (FIGHTER, rat) if not name \
        else "fighter/%s/%s/%s" % (FIGHTER, name, rat)
    paths = sorted(need[name])
    if not name:
        paths = sorted(set(paths) | set(extra))
    new_dir_files[key] = paths
    for tgt, van in need[name].items():
        if tgt not in shipped:
            share_to_added.setdefault(van, []).append(tgt)

# ---- the other colours ----------------------------------------------------------------------------
#
# EVERY OTHER COLOUR IS THE FIRST ONE AGAIN, DECLARED AND SHARED. Each gets the same directories
# and the same paths, and each path is shared from wherever the first colour gets it: the first
# colour's own shipped file, or the vanilla c00 file the first colour already shares. That is how
# Sans's c121-c127 hold three files each.
#
# EACH COLOUR WEARS THE HOST'S MATCHING COSTUME (the user's call, 2026-10-20: "right now every alt
# is just the default skin, which would make it confusing in a ditto"). Colour K's unshipped files
# come from the host's own costume K -- c03's for the fourth colour -- wherever the host has that
# file, and from c00 where it does not (Pikachu's c07 has no model.nuanmb, for one). George's
# materials name Diddy's own textures, and Diddy's eight costumes keep one set of texture NAMES
# with the colour in the content, so this alone gives George Diddy's eight colourings.
#
# A FILE SHIPPED FOR A COLOUR IS NOT SHARED TO IT. The sound bank is the case that needs this:
# ARCropolis gives an ADDED bank a fresh ID, and a shared copy keeps its source's, so two Rats of
# Doom in different colours in one match would be two banks claiming one ID. build-sound-bank.py
# ships one per colour, and this declares each colour's own.
def to_other(path, colour):
    q = path.replace("/%s/" % rat, "/%s/" % colour, 1)
    if q == path:
        q = re.sub(r"_%s(\.[A-Za-z0-9]+)$" % rat, r"_%s\1" % colour, path, count=1)
    return q


def host_costume(vanilla, k):
    """The host's costume-k copy of a vanilla c00 path, if the archive has one."""
    if k == 0:
        return vanilla
    alt = DIR_C00.sub("/c%02d/" % k, vanilla, count=1) if DIR_C00.search(vanilla) \
        else SFX_C00.sub(r"_c%02d\1" % k, vanilla, count=1)
    return alt if alt != vanilla and alt in arc else vanilla


van_of = {tgt: van for name in need for tgt, van in need[name].items()}
from_host = 0
n_host_only = 0
first_dirs = dict(new_dir_files)
n_own = 0
for k, colour in enumerate(others, start=1):
    infos.append("fighter/%s/%s" % (FIGHTER, colour))
    for name, _ in BUCKETS:
        if name:
            infos.append("fighter/%s/%s/%s" % (FIGHTER, name, colour))
    for sub in ("camera", "cmn"):
        bases["fighter/%s/%s/%s" % (FIGHTER, colour, sub)] = "fighter/%s/c00/%s" % (FIGHTER, sub)
    for sub in ("cmn", "bodymotion", "sound"):
        bases["fighter/%s/kirbycopy/%s/%s" % (FIGHTER, colour, sub)] = \
            "fighter/%s/kirbycopy/c00/%s" % (FIGHTER, sub)
    for key, paths in first_dirs.items():
        new_dir_files[key[:-len(rat)] + colour] = [to_other(x, colour) for x in paths]
        for x in paths:
            q = to_other(x, colour)
            if q == x:
                die("%s has no colour in it to move to %s" % (x, colour))
            if q in shipped:
                n_own += 1
                continue
            if x in shipped:
                source = x
            elif x in van_of:
                source = host_costume(van_of[x], k)
                if source != van_of[x]:
                    from_host += 1
            else:
                die("%s is neither shipped nor shared from c00, so %s has nothing to share" % (x, q))
            share_to_added.setdefault(source, []).append(q)
    # AND WHAT ONLY THE HOST'S COSTUME K HAS. Pikachu's alternates carry their hats' textures
    # (def_pikachuparts_00K), and c07 a lod.xmb, that c00 has no copy of, so the first colour's
    # list cannot name them. Each goes in colour K's directory, shared from the host's file unless
    # the colour ships its own.
    ck = "c%02d" % k
    for x in sorted(arc):
        if not belongs(x):
            continue
        if "/%s/" % ck in x:
            c00 = x.replace("/%s/" % ck, "/c00/", 1)
            q = x.replace("/%s/" % ck, "/%s/" % colour, 1)
        elif re.search(r"_%s\.[A-Za-z0-9]+$" % ck, x):
            c00 = re.sub(r"_%s(\.[A-Za-z0-9]+)$" % ck, r"_c00\1", x)
            q = re.sub(r"_%s(\.[A-Za-z0-9]+)$" % ck, r"_%s\1" % colour, x)
        else:
            continue
        b = bucket_of(c00)
        if c00 in arc or b is None:
            continue
        key = "fighter/%s/%s" % (FIGHTER, colour) if not b else "fighter/%s/%s/%s" % (FIGHTER, b, colour)
        new_dir_files.setdefault(key, [])
        if q in new_dir_files[key]:
            continue
        new_dir_files[key].append(q)
        n_host_only += 1
        if q not in shipped:
            share_to_added.setdefault(x, []).append(q)

# ---- the added articles, for every one of the host's own costumes -----------------------------
#
# THE CRASH THIS IS FOR (2026-10-21: "the game crashed when trying to load into a game with both
# pikachu and rat of doom"). When a fighter is set up for a fight, the game preloads the model of
# EVERY article its kind owns, for that fighter's costume (main 0x17eeaa0 -> 0x17eeee0 -> 0x17dde90
# -> 0x35c2890, from smashline's fighter_initialize_object_data). The articles this mod clones
# (rope, bow, parachute, spikeball, rescue and the fusion sword) are added to the PIKACHU kind, so
# a vanilla Pikachu preloads them too, at c00 -- where nothing existed, and the model lookup read
# a null entry. A fighter that really owned these articles would have them in every costume, so
# that is what is declared: each added article's files in each of the host's own costumes. They
# are REAL FILES there (tools/ship-article-costumes.py): shared from the first colour's copy, the
# names registered and the data did not load (the second crash). A share is the fallback only
# for a costume the copy step did not fill. A vanilla Pikachu loads them and never spawns them.
vanilla_dirs = {m.group(1) for m in (re.match(r"^fighter/%s/((?:model|motion)/[a-z0-9_]+)/" % FIGHTER, x) for x in arc) if m}
host_costumes = sorted({m.group(1) for m in (re.match(r"^fighter/%s/[^/]+/[^/]+/(c0[0-7])/" % FIGHTER, x) for x in arc) if m})
n_articles = 0
added_articles = set()
for x in sorted(shipped):
    m = re.match(r"^fighter/%s/((?:model|motion)/[a-z0-9_]+)/%s/(.+)$" % (FIGHTER, rat), x)
    if not m or m.group(1) in vanilla_dirs:
        continue
    added_articles.add(m.group(1))
    for c in host_costumes:
        q = "fighter/%s/%s/%s/%s" % (FIGHTER, m.group(1), c, m.group(2))
        new_dir_files.setdefault("fighter/%s/%s" % (FIGHTER, c), []).append(q)
        if q not in shipped:
            share_to_added.setdefault(x, []).append(q)
        n_articles += 1

# ---- the CSS art, shared rather than shipped ---------------------------------------------------
#
# THE ROW'S PORTRAITS ARE NAMED AFTER THE ROW. `ui/replace/chara/chara_N/chara_N_<name>_<colour>
# .bntx`, where `<name>` is the `name_id` the plugin registers -- "ratofdoom" -- and `<colour>` is
# the index within the row, which for a one-colour row is 00. `original_ui_chara_hash` redirects
# the FIGHTER a row resolves to and not a texture lookup, so without these the CSS draws nothing;
# the first hardware test reported exactly that ("the second one has no character model on the
# character select screen").
#
# SHARED, NOT SHIPPED, AND THAT IS THE WHOLE POINT OF THE MECHANISM. Rat of Doom looks like
# Pikachu, so the right portrait is Pikachu's own -- already in the archive, already on the
# console. `share-to-added` exists to point a path we need at a file that exists, which means no
# bntx has to be pulled, converted or redistributed. Sans ships its own eight because Sans does not
# look like Palutena.
#
# WHICH chara_N EXIST IS ASKED, NOT ASSUMED. Pikachu has chara_0 through chara_7 for colour 00 but
# only some of them for his other colours, and the set differs per fighter -- hardcoding "0..7"
# would declare a path the archive does not have.
NAME_ID = args.name
ui_shared = 0
for p in sorted(arc):
    m = re.match(r"^(ui/replace(?:_patch)?/chara/chara_\d+/chara_\d+_)%s_00(\.bntx)$" % FIGHTER, p)
    if m:
        # One portrait per colour of the row: the host's portrait of the matching costume, since
        # each colour now wears it (see "the other colours"); _00 where the host has no such image.
        for k in range(len(costumes)):
            alt = "%s%s_%02d%s" % (m.group(1), FIGHTER, k, m.group(2))
            source = alt if alt in arc else p
            share_to_added.setdefault(source, []).append("%s%s_%02d%s" % (m.group(1), NAME_ID, k, m.group(2)))
            ui_shared += 1

# ---- the transplanted effect archive (tools/build-effects.py) ------------------------------------
#
# DECLARED UNDER `fighter/<fighter>/cmn`, not under the slot: smashline's transplant hook loads
# `effect/fighter/<fighter>/transplant/*` for the FIGHTER, whichever costume is loading, and the
# Smash Ultimate Modding Workshop's episode 46 declares its transplant exactly this way
# (`"fighter/chrom/cmn": ["effect/fighter/chrom/transplant/elight/ef_elight.eff"]`).
TRANSPLANT = "effect/fighter/%s/transplant/" % FIGHTER
transplant = sorted(p for p in shipped if p.startswith(TRANSPLANT))
if transplant:
    new_dir_files.setdefault("fighter/%s/cmn" % FIGHTER, []).extend(transplant)

# ---- files every fighter of the kind loads (--cmn-extra) ------------------------------------------
#
# mod-builder/app ships a COPY of a cloned weapon's donor's vl.prc under a new path, so the donor's
# param object can be made while the match loads (templates/donor_params.rs). Only shipped files:
# a vanilla path listed here without the mod shipping it would be rewritten by ARCropolis as an SD
# file and break for every fighter (add_files_to_directory).
for p in [x for x in args.cmn_extra.split(",") if x]:
    if p not in shipped:
        die("--cmn-extra %s is not a shipped file" % p)
    new_dir_files.setdefault("fighter/%s/cmn" % FIGHTER, [])
    if p not in new_dir_files["fighter/%s/cmn" % FIGHTER]:
        new_dir_files["fighter/%s/cmn" % FIGHTER].append(p)

# ---- files a costume loads (--costume-extra, --host-extra) -----------------------------------------
#
# fighter/<fighter>/cmn is NOT loaded with a fighter in a match: Article Test's copy of Mii Gunner's
# vl.prc was declared there, the game found its file id, and it was never resident, so no param
# object could be made from it (2026-10-22). A costume's own directory is loaded with that costume,
# as every model and motion file here proves. Real shipped files only, as for --cmn-extra.
for p, dirs in ([(x, [rat] + others) for x in args.costume_extra.split(",") if x] +
                [(x, host_costumes + [rat] + others) for x in args.host_extra.split(",") if x]):
    if p not in shipped:
        die("--costume-extra/--host-extra %s is not a shipped file" % p)
    for c in dirs:
        key = "fighter/%s/%s" % (FIGHTER, c)
        new_dir_files.setdefault(key, [])
        if p not in new_dir_files[key]:
            new_dir_files[key].append(p)

for v in share_to_added.values():
    v.sort()

cfg = {
    "new-dir-infos": infos,
    "new-dir-infos-base": bases,
    "new-dir-files": new_dir_files,
    "share-to-added": {k: share_to_added[k] for k in sorted(share_to_added)},
}
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    json.dump(cfg, fh, indent=4)
    fh.write("\n")

n_decl = sum(len(v) for v in new_dir_files.values())
n_ship = sum(1 for p in shipped if slot_dir in p)
print("  wrote %s for slots %s: %d declared path(s) across %d directory/ies, "
      "%d shipped for %s, %d shared source file(s)"
      % (os.path.relpath(OUT, ROOT), "-".join(sorted({rat, "c%02d" % costumes[-1]})), n_decl, len(new_dir_files), n_ship, rat, len(share_to_added)))
print("    %d other colour(s) share %s's files; %d per-colour file(s) are their own; %d come from %s's matching costume, "
      "%d more exist only in it" % (len(others), rat, n_own, from_host, FIGHTER, n_host_only))
print("    added articles (%s): %d file(s) declared in %s's own costumes %s"
      % (", ".join(sorted(a.split("/")[1] for a in added_articles if a.startswith("model/"))) or "none",
         n_articles, FIGHTER, "-".join(host_costumes[::len(host_costumes) - 1]) if host_costumes else "-"))
print("    CSS art: %d portrait(s) shared from %s's matching costumes as chara_*_%s_NN.bntx"
      % (ui_shared, FIGHTER, NAME_ID))
print("    effect transplant: %d file(s) declared under fighter/%s/cmn" % (len(transplant), FIGHTER))
if unbucketed:
    print("  NOTE %d %s c00 path(s) matched no bucket and were left out:" % (len(unbucketed), FIGHTER))
    for p in sorted(unbucketed)[:6]:
        print("       %s" % p)
