#!/usr/bin/env bash
# Rat of Doom's colours 1-7: each of Pikachu's alternate costumes with Rat of Doom's weapons merged in.
#
# THE USER'S CALL (2026-10-20): "right now every alt is just the default skin, which would make it
# confusing in a ditto". Colour K wears Pikachu's costume K. Pikachu's alternates are not
# recolours: c01-c06 add their hats as meshes of their own ("pikachuparts"), and c07 is another
# model again. So a colour cannot share c00's merged model and swap textures; it needs its own
# costume's model with the same weapons merged in. That is exactly what merge-weapons.sh does to
# c00, so this runs it once per costume, on the costume's own vanilla model, into
# mod/fighter/pikachu/model/body/c0K. relocate-slot.sh then ships c0K as colour K (c120 + K).
#
# Everything else a colour needs is shared, not shipped: the weapon textures from the first
# colour, and the costume's own textures and the rest from Pikachu's matching costume
# (gen-config.py).
#
# The models come from the running game:
#   bash tools/arc-fetch.sh tools/arc-pull/paths-pikachu-alts.txt work/pikachu-alts
# Regenerate with:  bash tools/merge-colours.sh
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ALTS="$ROOT/work/pikachu-alts/fighter/pikachu/model/body"
OUT="$ROOT/pikachu-moveset/mod/fighter/pikachu/model/body"
rc=0
for k in 1 2 3 4 5 6 7; do
    c=$(printf 'c%02d' "$k")
    if [ ! -f "$ALTS/$c/model.numshb" ]; then
        echo "  $c: no vanilla model at work/pikachu-alts -- pull it with tools/arc-pull/paths-pikachu-alts.txt" >&2
        rc=1
        continue
    fi
    printf '  %s: ' "$c"
    if ! MERGE_BASE="$ALTS/$c" MERGE_OUT="$OUT/$c" bash "$ROOT/tools/merge-weapons.sh" > "$ROOT/work/merge-$c.log" 2>&1; then
        echo "merge FAILED -- see work/merge-$c.log"
        rc=1
        continue
    fi
    tail -1 "$ROOT/work/merge-$c.log"
done
exit $rc
