#!/usr/bin/env bash
# Nothing this mod does reaches a Pikachu that is not Rat of Doom.
#
# THE SIBLING OF GATE 4j, one level in. `check-blastradius.sh` asserts the mod never reaches a
# fighter that is not Pikachu. Since the moveset became its own character slot there is a second
# boundary inside that one: seven of Pikachu's eight costumes are still VANILLA Pikachu, and every
# way this mod has of touching a fighter has to respect it.
#
# THE FOUR WAYS IT CAN LEAK, which is what the four checks below are:
#
#   1. A raw `Agent::new("pikachu")`. smashline installs acmd, status, line and state callbacks
#      under whatever costume list the Agent carries, and `Agent::default()`'s is EMPTY, which means
#      every costume. `crate::charaslot::agent()` is the only constructor that sets one, so a raw
#      call is an ungated registration -- and it compiles, deploys and looks fine until someone
#      picks c03.
#   2. A `skyline::hook`. smashline's costume filter cannot reach one; those are installed globally
#      and see every object in the fight. The two that act on fighter state -- `src/params`' four
#      WorkModule replacements and `src/articles/neutralize.rs`' WEAPON_INITIALIZE -- have to test
#      the costume themselves, which they do through `charaslot::is_rat_costume`.
#   3. A file under a costume directory that is not the rat's. ARCropolis does not care which build
#      step put a file there or whether anything still declares it: if the path matches an arc path,
#      it is served. An animation left in `motion/body/c05` is Rat of Doom's animation playing on
#      vanilla Pikachu, from a file nothing mentions.
#   4. A `new-dir-files` key for a costume that is not the rat's. That is the declaration half of 3,
#      and it can disagree with the tree in either direction.
#
# THE FIFTH WAY, AND IT USED TO BE CALLED UNFIXABLE: `fighter/common/param/fighter_param.prcxml`
# patched PIKACHU'S ROW of the game's table, which every Pikachu reads. It was fixed on 2026-10-20
# by not shipping it: every fighter instance holds its own copy of that table, and plugin/src/stats
# writes Rat of Doom's values into his copy only. check.sh gate 4s fails if a patch ships again.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
PLUGIN="$ROOT/pikachu-moveset/plugin"
# THE SHIPPED TREE, NOT THE AUTHORING ONE. `mod/` is c00 throughout on purpose -- every
# generator and gate reads it in the host's own coordinate system, and tools/relocate-slot.sh
# moves it onto the added slot at the end of the build. `ship/` is what the card mirrors, so
# it is what "no vanilla costume survives" has to be asked of.
MOD="$ROOT/pikachu-moveset/ship"
CHARASLOT="$PLUGIN/src/charaslot/mod.rs"
rc=0

# THE SLOT NUMBER, read from the declaration. Same parse as mirror-costumes.sh, on purpose: if the
# two ever read it differently, the one that is wrong is the one shipping assets to a dead colour.
slot=$(sed -n 's/^pub const RAT_COSTUME: usize = \([0-9]\+\);.*/\1/p' "$CHARASLOT")
if ! [[ "$slot" =~ ^[0-9]+$ ]] || [ "$slot" -gt 127 ]; then
    echo "  FAIL could not read a 0-127 RAT_COSTUME out of plugin/src/charaslot/mod.rs (got '${slot}')"
    exit 1
fi
rat=$(printf "c%02d" "$slot")
# Every colour of the row (2026-10-20: eight). The first ships the files, the rest share them, and
# all of them are the rat's -- the checks below reject any OTHER costume.
rats=$(grep '^pub const RAT_COSTUMES' "$CHARASLOT" | grep -oE '[0-9]+' | awk '{printf "c%02d\n", $1}')
if [ -z "$rats" ] || [ "$(printf '%s\n' "$rats" | head -1)" != "$rat" ]; then
    echo "  FAIL RAT_COSTUMES must be one line that starts at RAT_COSTUME ($rat); got: $(echo $rats)"
    rc=1
fi
if [ "$slot" -lt 8 ]; then
    echo "  FAIL RAT_COSTUME is $slot, which is one of Pikachu's OWN eight colours. That design"
    echo "       was tried and the first hardware test found its wart: the colour stays reachable"
    echo "       from his CSS row too, so both portraits play the moveset. Use an added slot --"
    echo "       the two reference mods use 120 and 103; see plugin/src/charaslot/mod.rs"
    rc=1
fi
echo "  Rat of Doom is Pikachu $rat, an added slot; all eight of his own colours stay vanilla"

# ---- 1. every Pikachu Agent is built through the gate ----------------------------------------
# `charaslot/mod.rs` itself is excluded because it is where the gated constructor calls
# `Agent::new` -- that one call is the gate, not a hole in it.
raw=$(grep -rn 'Agent::new("pikachu")' "$PLUGIN/src" --include=*.rs | grep -v '/charaslot/mod.rs:' || true)
if [ -n "$raw" ]; then
    echo "  FAIL ungated Pikachu agent(s) -- these install on ALL eight costumes:"
    printf '%s\n' "$raw" | sed "s|^$PLUGIN/||" | sed 's/^/         /'
    rc=1
else
    n=$(grep -rc 'crate::charaslot::agent("pikachu")' "$PLUGIN/src" --include=*.rs | awk -F: '{s+=$2} END{print s+0}')
    echo "  ok  all $n Pikachu agent registration(s) are built through charaslot::agent()"
fi
# The generator emits the call too, and a regenerated module overwrites the hand edit every build.
if grep -q 'Agent::new(\\"pikachu\\")' "$ROOT/tools/gen-moves.sh"; then
    echo "  FAIL tools/gen-moves.sh still emits a raw Agent::new -- the generated modules will"
    echo "       lose the gate on the next build"
    rc=1
else
    echo "  ok  tools/gen-moves.sh emits the gated constructor"
fi

# ---- 1b. the module is actually called ----------------------------------------------------------
# THE FAILURE THIS EXISTS FOR ALREADY HAPPENED. `mod charaslot;` was added with the CSK API and
# `charaslot::install()` was never written into `main`, so the roster row was committed, built,
# gated, deployed and never registered -- a dead module that every other check was happy with,
# because nothing else in the harness reads lib.rs for whether an installer is reached. Found by
# noticing its diag line had never once appeared in a capture.
if grep -qE '^\s*charaslot::install\(\);' "$PLUGIN/src/lib.rs"; then
    echo "  ok  lib.rs calls charaslot::install()"
else
    echo "  FAIL plugin/src/lib.rs declares \`mod charaslot\` but never calls charaslot::install()"
    echo "       -- the roster row is compiled and never registered"
    rc=1
fi

# ---- 2. the global hooks test the costume themselves ------------------------------------------
for f in src/params/mod.rs src/articles/neutralize.rs; do
    if grep -q "charaslot::is_rat_costume" "$PLUGIN/$f"; then
        echo "  ok  $f tests the costume (smashline's filter does not reach a skyline::hook)"
    else
        echo "  FAIL $f installs a global hook and never tests charaslot::is_rat_costume"
        rc=1
    fi
done

# ---- 3. no shipped file under another costume's directory --------------------------------------
stray=$(find "$MOD/fighter" -type d -regextype posix-extended -regex ".*/c[0-9]{2,3}$" 2>/dev/null \
        | grep -vE '/(model|motion)/(bow|fusionsword|parachute|rescue|rope|spikeball)/c0[0-7]$' \
        | sed -E 's#.*/(c[0-9]{2,3})$#\1#;' | sort -u | grep -vxF "$rats" || true)
if [ -n "$stray" ]; then
    echo "  FAIL the tree ships costume directory/ies that are not the rat's:"
    for c in $stray; do
        d=$(find "$MOD/fighter" -type d -name "$c" | head -3)
        cnt=$(find "$MOD/fighter" -type d -name "$c" -exec find {} -type f \; | wc -l)
        printf '         %s  (%s file(s)) %s\n' "$c" "$cnt" "$(printf '%s ' $d | sed "s|$MOD/||g")"
    done
    echo "         run tools/relocate-slot.sh -- it rebuilds the shipped tree from scratch"
    rc=1
else
    kept=$(find "$MOD/fighter" -type d -name "$rat" -exec find {} -type f \; | wc -l)
    echo "  ok  the tree ships $rat alone ($kept file(s)); no vanilla costume directory survives"
fi

# ---- 3b. the display name belongs to the ROW, not to the host fighter -------------------------
#
# THE BUG THIS GUARDS AGAINST SHIPPED AND WAS REPORTED FROM HARDWARE: "rat of doom appears over the
# now base pikachu in the character select screen and there's no character name text for the second
# pikachu slot". `msg_name.xmsbt` labels are `nam_chr0_00_<name_id>`, so a label ending `_pikachu`
# renames PIKACHU HIMSELF, and the mod's own row -- registered as `ratofdoom` -- had no entry to
# find. `Documents/switch/Sans Moveset` labels every one of its entries `nam_*_00_sans` against a
# `Name ID: sans`, and renames nothing of Palutena's.
XMSBT="$MOD/ui/message/msg_name.xmsbt"
NAMEID=$(grep 'pub const NAME_ID: &str = "' "$CHARASLOT" | head -1 | awk -F'"' '{print $2}')
if [ -z "${NAMEID:-}" ]; then
    echo "  FAIL cannot read the row's name_id out of plugin/src/charaslot/mod.rs"
    rc=1
elif [ ! -f "$XMSBT" ]; then
    echo "  FAIL no $XMSBT"
    rc=1
else
    # UTF-16LE, so the labels are read by dropping every non-printable byte rather than by
    # decoding. A `tr -d` with an octal escape was the first attempt and it wrote a literal NUL
    # into this script, which made grep treat it as binary and made the filter delete backslashes
    # and zeroes instead. A character class needs no escape and cannot do that.
    labels=$(sed 's/[^[:print:]]//g' "$XMSBT" | grep -oE 'label="[^"]+"' | sed 's/label="//; s/"//' | sort -u)
    hostnamed=$(printf '%s
' "$labels" | grep -E "_pikachu$" || true)
    rownamed=$(printf '%s
' "$labels" | grep -cE "_${NAMEID}$" || true)
    if [ -n "$hostnamed" ]; then
        echo "  FAIL msg_name.xmsbt renames the HOST FIGHTER -- these put the mod's name over vanilla"
        echo "       Pikachu and leave the mod's own row blank:"
        printf '%s
' "$hostnamed" | sed 's/^/         /'
        rc=1
    elif [ "${rownamed:-0}" -lt 1 ]; then
        echo "  FAIL msg_name.xmsbt has no label ending _$NAMEID -- the row will have no name text"
        rc=1
    else
        echo "  ok  msg_name.xmsbt names the row ($rownamed label(s) for _$NAMEID), not the host"
    fi
fi

# ---- 4. config.json declares only the rat's costume ---------------------------------------------
if [ -f "$MOD/config.json" ]; then
    # PIKACHU'S OWN COSTUMES MAY CARRY THE ADDED ARTICLES AND NOTHING ELSE (2026-10-21). Every
    # Pikachu preloads the models of every article his kind owns, the cloned ones included, so
    # gen-config.py declares those in c00-c07 too -- and that crash is why. Anything else in a
    # vanilla costume key (a body file, a sound bank) would be Rat of Doom reaching vanilla
    # Pikachu, which is what this check is for.
    vanilla_keys=$(grep -oE '"fighter/pikachu/c[0-9]{2,3}"' "$MOD/config.json" | tr -d '"' | sed 's|.*/||' | sort -u | grep -vxF "$rats" || true)
    bad=$(python -I - "$MOD/config.json" $vanilla_keys <<'PY'
import json, re, sys
cfg = json.load(open(sys.argv[1]))
vanilla_art = {"body", "dengeki", "dengekidama", "kaminari", "monsterball", "cloud", "specialupdummy",
               "thunder", "thunderjolt", "vortex"}
for c in sys.argv[2:]:
    for p in cfg["new-dir-files"].get("fighter/pikachu/" + c, []):
        m = re.match(r"^fighter/pikachu/(model|motion)/([a-z0-9_]+)/%s/" % c, p)
        if not m or m.group(2) in vanilla_art:
            print("%s: %s" % (c, p))
            break
PY
)
    if [ -n "$bad" ]; then
        echo "  FAIL config.json declares something other than the added articles in Pikachu's own costumes:"
        printf '%s\n' "$bad" | sed 's/^/         /'
        echo "         run python tools/gen-config.py"
        rc=1
    else
        echo "  ok  config.json declares Rat of Doom's $(echo $rats | wc -w) colour(s), $(echo $rats), and in Pikachu's own"
        echo "      costumes ($(echo $vanilla_keys)) only the added articles every Pikachu preloads"
    fi
else
    echo "  FAIL no $MOD/config.json"
    rc=1
fi

exit $rc
