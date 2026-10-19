#!/usr/bin/env bash
# Builds the vl.prc the mod ships for Pikachu, from his own vanilla one.
#
# WHY HE NEEDS A MODIFIED ONE AT ALL. Alolan Whip's victim side is common engine code -- the seven
# FIGHTER_STATUS_KIND_SWING_GAOGAEN_* statuses, which is exactly why the move is portable at all --
# and that code reads its numbers off the GRABBER's `param_special_s`:
#
#   special_s_through_target_speed           11.2   how fast the victim is whipped at the ropes
#   special_s_through_target_return_speed     2.8   how fast they rebound
#   special_s_through_target_cancel_frame      30   how long the outbound leg lasts
#   special_s_through_target_speed_no_rope    1.6   the same throw with no ropes to bounce off
#
# Pikachu ALREADY HAS a `param_special_s`. It is Skull Bash's -- charge rates, flick thresholds --
# and it contains none of those keys, so every lookup the victim's status makes returns 0 and the
# whipped opponent goes nowhere. The object has to be REPLACED with Incineroar's, not merged
# alongside it, which is what vlmerge's --replace is for.
#
# WHAT IS DELIBERATELY NOT COPIED
#   param_special_lw   Revenge is implemented entirely plugin-side and reads nothing from vl.prc,
#                      so overwriting Thunder's params would buy nothing and risk something.
#   param_special_hi   same: the G&W up-B port hardcodes its two multipliers from his own status
#                      code, and Quick Attack's params are not consulted by anything left running.
#   param_spikeball    an ARTICLE param, and article params must track articles/mod.rs exactly
#                      -- see tools/check.sh step 3b. Adding one with no weapon behind it takes
#                      Pikachu from 20 article params to 21, and Training Modpack's save state
#                      walks article indices calling get_article and remove_exist_object_id.
#                      SO IT SHIPS EXACTLY WHEN THE SPIKEBALL ROW IS ENABLED (2026-10-18, below).
#
# Regenerate with:  bash tools/gen-vlprc.sh
#
# ============================================================================================
# DISABLED, AND THIS IS WHY. Shipping this crashed Pikachu on FIGHTER LOAD.
#
# The v0.24 crash report (work/crash/01789067844_*.log) is a null dereference on TaskWorker2 with
# `smashline + 0x1769c (load_fighter_effects + 0x48)` as the top frame. That is the SAME signature
# as the article-clone crash documented in src/articles/mod.rs, and the cause there was also a
# vl.prc disagreement: smashline's params.rs (init_fighter_p_object) reads the HOST fighter's own
# vl.prc to build its param object list, and a layout it does not expect null-derefs during
# fighter init.
#
# And the diff is unambiguous. Between the v0.23 boot and the v0.24 boot, the only param file that
# changed is this one -- `git diff --stat v0.23 v0.24 -- pikachu-moveset/` reports exactly
# `fighter/pikachu/param/vl.prc | Bin 0 -> 7293 bytes`. Incineroar's param_special_s is a list[4]
# of ~50 entries against Pikachu's Skull Bash object; same shape, different size.
#
# NOTHING IS LOST BY TURNING IT OFF ANY MORE, and this file is now kept for the crash it records
# rather than for the numbers it was written to ship.
#
# The numbers reach the engine a better way. `plugin/src/params/mod.rs` hooks
# `WorkModule::get_param_int` and `get_param_float` and answers the twelve `param_special_s`
# lookups the VICTIM's own status makes through the grabber's accessor -- the list is
# disassembled out of lua2cpp_common.nro and checked against this same prc by tools/check.sh step
# 3e2. That is the "plugin-side reader" the previous note asked for, except it needs no
# differently-named object either: it answers for the real key, so the engine's code needs no
# cooperation from us. No file ships, no param layout changes, and there is nothing to load at the
# wrong moment.
#
# The one thing the hook cannot do is give Pikachu an ARTICLE. If the rope is ever wanted, that is
# a weapon clone and a vl.prc article param, and this generator is where that would start.
SHIP_PARAM_SPECIAL_S=0
# ============================================================================================
# THE WHIP'S LEDGE BOX (2026-10-12), the one other thing a vl.prc can give that the hook cannot.
#
# Incineroar's SPECIAL_S main calls `GroundModule::select_cliff_hangdata(boma,
# FIGHTER_GAOGAEN_CLIFF_HANG_DATA_SPECIAL_S)`, and that constant is 1: an INDEX into the fighter's
# own `cliff_hang_data` list in vl.prc, which native GroundModule code reads -- so the param hook
# cannot answer it. Incineroar's list has four boxes; Pikachu's has one, his ordinary ledge grab.
# `vlappend` adds Incineroar's [1] as Pikachu's [1], scaled by 1.00 / 0.96 (tools/scales.tsv) like
# a top-anchored offset, and keeps Pikachu's [0] untouched.
#
# NOT DERIVED FROM A FLAG HERE: it follows `WHIP_CLIFF_HANGDATA` in plugin/src/specials/whip/mod.rs,
# so the plugin's call and the box it selects cannot disagree. Off by default, because the last
# vl.prc this mod shipped crashed on fighter load (above) and that cause is not settled -- see
# check.sh 3b's comment, which reads the same crash differently. Arming it is a single-variable
# experiment for a watched boot, like CLONE_ENABLED.
# ============================================================================================
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VAN="$ROOT/extracted/fighter/pikachu/param/vl.prc"
OUT="$ROOT/pikachu-moveset/mod/fighter/pikachu/param/vl.prc"
VLMERGE="$ROOT/tools/prc-tool/target/release/vlmerge.exe"
VLAPPEND="$ROOT/tools/prc-tool/target/release/vlappend.exe"
VLKEYCOPY="$ROOT/tools/prc-tool/target/release/vlkeycopy.exe"
WHIP_SRC="$ROOT/pikachu-moveset/plugin/src/specials/whip/mod.rs"
SHIP_WHIP_CLIFF_HANG=0
grep -q '^pub const WHIP_CLIFF_HANGDATA: bool = true;' "$WHIP_SRC" && SHIP_WHIP_CLIFF_HANG=1
# ============================================================================================
# PTOOIE'S BALL NEEDS ITS OWN PARAM OBJECT IN HERE, AND THE PLUGIN'S HOOK CANNOT STAND IN FOR IT.
#
# Playtest 2026-10-18: the ball "appears briefly then disappears in a puff of smoke". The ball's
# lua counts WEAPON_INSTANCE_WORK_ID_INT_LIFE down every frame and removes itself
# (notify_event_msc_cmd 0x199c462b5d) at 0 -- and nothing in its lua ever SETS it: no lua2cpp_packun
# code reads `param_spikeball.life` (120). The weapon's native init does, and for a CLONE that
# native read is answered by smashline from the HOST's vl.prc under `param_<new name>`. Pikachu's
# has none, so the ball is born with no life. src/params answers the five keys its lua reads
# through WorkModule; it never sees a native read. So the object ships, from his own vl.prc,
# exactly while the row that clones the ball is enabled -- the pairing 3b checks.
# ============================================================================================
#
# OFF AGAIN (playtest 2026-10-18, build 4297178): with it shipped, loading a TRAINING match with
# Rat of Doom stalled forever -- no crash report, and the log stops before the first article
# object initialises, i.e. during fighter load. It was the only load-time change since the last
# good load (f5fef9d), and it is exactly the case the note above warns about: Pikachu's 21st
# article param, which Training Modpack's save state walks. The ball's life is covered instead by
# src/specials/ptooie's `ball_life_check`, which gives it Piranha Plant's own 120 when the native
# read comes back empty. Re-arm only as its own watched boot.
#
# RE-ARMED 2026-10-19, ON 13.0.5, BECAUSE THE BALL CANNOT BE NATIVE WITHOUT IT. With it off, the ball
# rose and fell at once: its START lua left for FALL on its one ceiling test, and its native class
# reads at least a dozen param_spikeball keys -- life, lower_offset_y, wait_gravity_near,
# pocket_offset_x, out_range_x, to_hop_attack_power, shoot_speed_max_near_range ... (main
# 0x347711c..0x3479fbc) -- through WorkModule's own virtual, which src/params never sees, so every
# one read 0. The stall it was blamed for left no crash report and was blamed by elimination on
# 13.0.4; this boot is the watched one. If the training load stalls again, that is the answer, and
# ptooie's ball probe logs the native reads either way.
ART_SRC="$ROOT/pikachu-moveset/plugin/src/articles/mod.rs"
SHIP_SPIKEBALL=0
SHIP_SPIKEBALL_ARMED=1
if [ "$SHIP_SPIKEBALL_ARMED" = "1" ]; then
    grep -q 'host_name: "spikeball".*enabled: true' "$ART_SRC" && SHIP_SPIKEBALL=1
fi

# REVENGE'S CRITICAL-HIT ZOOM READS ITS NUMBERS OFF THE FIGHTER'S OWN PARAM TABLE, NOT get_param.
#
# Incineroar's attack-hit callback (main 0xab9970, slot 36 of his specializer table) calls main
# 0x696720 for a Revenge-boosted lariat (`param_special_s`) or smash attack (`param_special_lw`),
# and its body (0x695f20) reads critical_frame, _slow_rate, _zoom_rate, _zoom_in_frame,
# _camera_offset_x/_y and _1_on_1 out of FighterParamAccessor2's table for the kind it is handed.
# That is a direct table read, so src/params cannot answer it. src/specials/whip/hit.rs makes the
# same call for a Rat of Doom with Pikachu's kind, so his own two objects carry Incineroar's seven
# keys. ONLY the keys are added (vlkeycopy), never the objects replaced -- replacing
# param_special_s is the fighter-load crash described below. Pikachu's own param_special_s and
# param_special_lw have no critical_* keys, so nothing of his is overwritten.
SHIP_REVENGE_CRITICAL=1
CRITICAL_KEYS="critical_frame critical_slow_rate critical_zoom_rate critical_zoom_in_frame critical_camera_offset_x critical_camera_offset_y critical_1_on_1"
if [ "$SHIP_PARAM_SPECIAL_S" = "0" ] && [ "$SHIP_WHIP_CLIFF_HANG" = "0" ] && [ "$SHIP_SPIKEBALL" = "0" ] && [ "$SHIP_REVENGE_CRITICAL" = "0" ]; then
    rm -f "$OUT"
    echo "  param_special_s override DISABLED -- Pikachu keeps his vanilla vl.prc"
    echo "  (it null-dereferenced in smashline's load_fighter_effects on fighter load)"
    echo "  whip ledge box DISABLED (WHIP_CLIFF_HANGDATA = false in specials/whip/mod.rs)"
    exit 0
fi

[ -f "$VAN" ] || { echo "no extracted vanilla vl.prc at $VAN" >&2; exit 1; }

mkdir -p "$(dirname "$OUT")"
# Always rebuild from the VANILLA file, never from the previous output. Rerunning against our own
# product is how topscale ended up double-scaling every offset.
TMP="$OUT.tmp"
cp "$VAN" "$TMP"
if [ "$SHIP_PARAM_SPECIAL_S" = "1" ]; then
    "$VLMERGE" --replace \
      "$TMP" "$ROOT/extracted/fighter/gaogaen/param/vl.prc" param_special_s "$TMP" | sed 's/^/  /'
fi
if [ "$SHIP_WHIP_CLIFF_HANG" = "1" ]; then
    # Incineroar's scale over Pikachu's, from the game's own fighter_param.prc via tools/scales.tsv.
    ratio=$(awk '$1=="gaogaen"{g=$3} $1=="pikachu"{p=$3} END{printf "%.7f", g/p}' "$ROOT/tools/scales.tsv")
    "$VLAPPEND" "$TMP" "$ROOT/extracted/fighter/gaogaen/param/vl.prc" cliff_hang_data 1 1 "$TMP" \
      --scale "$ratio" | sed 's/^/  /'
fi
if [ "$SHIP_SPIKEBALL" = "1" ]; then
    # ADDED, not replaced: Pikachu has no param_spikeball of his own.
    "$VLMERGE" "$TMP" "$ROOT/extracted/fighter/packun/param/vl.prc" param_spikeball "$TMP" | sed 's/^/  /'
fi
if [ "$SHIP_REVENGE_CRITICAL" = "1" ]; then
    for obj in param_special_s param_special_lw; do
        # shellcheck disable=SC2086
        "$VLKEYCOPY" "$TMP" "$ROOT/extracted/fighter/gaogaen/param/vl.prc" "$obj" "$TMP" $CRITICAL_KEYS \
          | grep -v 'already has' | sed 's/^/  /'
    done
fi
mv "$TMP" "$OUT"
