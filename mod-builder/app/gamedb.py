"""The Game Database the builder reads (PLAN.md, layer 0): every fact a custom character is built
from, read out of the local corpus and cached as one JSON file.

    python -I mod-builder/app/gamedb.py build      # ~1 minute; writes work/builder/gamedb.json

SOURCES, all already on this machine (handbook/sources-of-truth.md):
  move index    work/move-index/ssbu-moves.sqlite (tools/move-index.py build): motions with their
                animations, cancel frames and intangibility; ACMD scripts; hitboxes; effects;
                sounds; articles; status scripts and the motions each one plays
  stats         extracted/fighter/common/param/fighter_param.prc via tools/prc-tool (prcdump for
                values, getparam for each field's storage type)
  skeletons     extracted/fighter/<f>/model/body/c00/model.nusktb via vendor/ssbh_lib
  scale         tools/scales.tsv (generated from the game's own fighter_param.prc)
  costumes      work/acquire/arc-paths.txt, the archive's own file list

Nothing here is authored: catalog.py names things, this file measures them.
"""
import json
import math
import os
import re
import sqlite3
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import catalog  # noqa: E402

WORK = os.path.join(ROOT, "work", "builder")
CACHE = os.path.join(WORK, "gamedb.json")
SQLITE = os.path.join(ROOT, "work", "move-index", "ssbu-moves.sqlite")
EXTRACTED = os.path.join(ROOT, "extracted")
PRCDUMP = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "prcdump.exe")
GETPARAM = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "getparam.exe")
LABELS = os.path.join(ROOT, "vendor", "param-labels", "ParamLabels.csv")
FIGHTER_PARAM = os.path.join(EXTRACTED, "fighter", "common", "param", "fighter_param.prc")
FIGHTER_PARAM_MOTION = os.path.join(EXTRACTED, "fighter", "common", "param", "fighter_param_motion.prc")
MOTIONPARAM = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "motionparam.exe")
SSBH = os.path.join(ROOT, "vendor", "ssbh_lib", "ssbh_data_json.exe")
SCALES = os.path.join(ROOT, "tools", "scales.tsv")
ARCMAP = os.path.join(ROOT, "work", "acquire", "arc-paths.txt")
STATUS_ROOT = os.path.join(ROOT, "vendor", "ssbu-status-all", "ghidra_scripts")
VERSION = 11

# THE CLASS-3 TEST IS ONE `ls` (handbook/porting-a-move.md): a move whose source has its own
# status/<Status>/ directory is a status machine, not a script. Which directories belong to a slot,
# by the game's own status names.
SLOT_STATUS_DIRS = {
    "jab1": ("Attack",), "jab2": ("Attack",), "jab3": ("Attack",), "rapid": ("Attack100", "Attack"),
    "dash": ("AttackDash",), "ftilt": ("AttackS3",), "utilt": ("AttackHi3",), "dtilt": ("AttackLw3",),
    "fsmash": ("AttackS4",), "usmash": ("AttackHi4",), "dsmash": ("AttackLw4",),
    "nair": ("AttackAir",), "fair": ("AttackAir",), "bair": ("AttackAir",), "uair": ("AttackAir",),
    "dair": ("AttackAir",),
    "grab": ("Catch",), "pummel": ("CatchAttack",), "fthrow": ("Throw",), "bthrow": ("Throw",),
    "uthrow": ("Throw",), "dthrow": ("Throw",),
    "neutralb": ("SpecialN",), "sideb": ("SpecialS",), "upb": ("SpecialHi",), "downb": ("SpecialLw",),
    "getup_u": ("DownStandAttack",), "getup_d": ("DownStandAttack",), "trip": ("SlipAttack",),
    "ledge": ("CliffAttack",), "taunt_up": ("Appeal",), "taunt_side": ("Appeal",), "taunt_down": ("Appeal",),
}


# A NORMAL THAT IS A STATUS MACHINE ANYWAY. Donkey Kong's forward throw is the cargo carry: the
# throw enters his Shoulder statuses (ShoulderStart, ShoulderWalk, ...), and porting only the throw
# script was the most expensive bug in the Pikachu project (handbook/porting-a-move.md). Directories
# with these prefixes make the slot class 3 even though it is not a special.
MACHINE_DIRS = {"fthrow": ("Shoulder",),
                # catalog.COMMAND_SLOTS: Kazuya's four AttackStep2* statuses share one main, which picks
                # the motion by the status it is in.
                "cmd_ewgf": ("AttackStep2f",), "cmd_wgf": ("AttackStep2",), "cmd_dragon_uppercut": ("AttackStep2l",)}


def status_dirs(fighter):
    d = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    try:
        return sorted(x for x in os.listdir(d) if os.path.isdir(os.path.join(d, x)))
    except OSError:
        return None


def log(msg):
    sys.stderr.write("  gamedb: %s\n" % msg)
    sys.stderr.flush()


def fighters_on_disk():
    root = os.path.join(EXTRACTED, "fighter")
    out = []
    for f in sorted(os.listdir(root)):
        if os.path.isfile(os.path.join(root, f, "motion", "body", "c00", "motion_list.bin")):
            out.append(f)
    return out


def read_scales():
    out = {}
    if not os.path.isfile(SCALES):
        return out
    for line in open(SCALES, encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        p = line.rstrip("\n").split("\t")
        if len(p) >= 4:
            out[p[0]] = {"index": int(p[1]), "scale": float(p[2]), "weight": float(p[3])}
    return out


def read_costumes():
    """fighter -> the cNN body costumes the archive has."""
    out = {}
    if not os.path.isfile(ARCMAP):
        return out
    pat = re.compile(r"^fighter/([a-z0-9_]+)/model/body/(c\d\d)/model\.numdlb$")
    for line in open(ARCMAP, encoding="utf-8", errors="replace"):
        m = pat.match(line.strip())
        if m:
            out.setdefault(m.group(1), set()).add(m.group(2))
    return {k: sorted(v) for k, v in out.items()}


def to_game(script_frame, rates):
    """A script frame as the game frame it happens on, under the script's unconditional rate calls.

    FT_MOTION_RATE(r): from that script frame on, each script frame takes r game frames
    (MotionModule::set_rate(x), the motion's speed, is 1/x). A rate set at frame 0 acts from
    frame 1: the first frame always takes one. The frame is the first whole game frame the script
    reaches it on. Checked against Ultimate Frame Data: Captain Falcon's ftilt (0.75 from 1, box at
    9) is startup 7, Link's dtilt (0.7 from 1, box at 13) 10, Cloud's usmash (0.83, then 0.738
    from 7, box at 14) 12; without a rate the script frame is the game frame (Pikachu's ftilt, 6)."""
    if script_frame is None:
        return None
    t, last, per = 0.0, 0.0, 1.0
    for f, p in rates:
        f = max(f, 1.0)
        if f >= script_frame:
            break
        t += (f - last) * per
        last, per = f, p
    t += (script_frame - last) * per
    return int(math.ceil(t - 1e-6))


def read_bones(fighter):
    skel = os.path.join(EXTRACTED, "fighter", fighter, "model", "body", "c00", "model.nusktb")
    cache = os.path.join(WORK, "skel", fighter + ".json")
    if not os.path.isfile(skel) or not os.path.isfile(SSBH):
        return []
    if not os.path.isfile(cache) or os.path.getmtime(cache) < os.path.getmtime(skel):
        os.makedirs(os.path.dirname(cache), exist_ok=True)
        subprocess.run([SSBH, skel, cache], capture_output=True)
    try:
        return [b["name"] for b in json.load(open(cache, encoding="utf-8"))["bones"]]
    except (OSError, ValueError, KeyError):
        return []


def split_last(args):
    """The last argument of a call's argument text ("agent, 0.75" -> "0.75")."""
    return (args or "").rsplit(",", 1)[-1].strip().rstrip(")")


def parse_value(text):
    t = text.strip()
    if t in ("true", "false"):
        return t == "true"
    try:
        if re.fullmatch(r"-?\d+", t):
            return int(t)
        return float(t)
    except ValueError:
        return t


def read_stats(prc=FIGHTER_PARAM, typer=GETPARAM):
    """{fields: [{name, type}], rows: {fighter: {field: value}}} from a per-fighter param table:
    fighter_param.prc's, or fighter_param_motion.prc's (the dodges and rolls)."""
    r = subprocess.run([PRCDUMP, prc, LABELS, "--depth", "4"], capture_output=True, text=True)
    rows = {}
    order = []
    cur = None
    for line in r.stdout.splitlines():
        if re.match(r"^\s{4}\[\d+\] struct", line):
            cur = {}
            continue
        m = re.match(r"^\s{6}([a-z0-9_]+|0x[0-9a-f]+) = (.*)$", line)
        if m and cur is not None:
            key, val = m.group(1), m.group(2)
            if key == "fighter_kind":
                fk = val.strip().replace("fighter_kind_", "")
                rows[fk] = cur
            else:
                if key not in order:
                    order.append(key)
                cur[key] = parse_value(val)
    types = {}
    named = [k for k in order if not k.startswith("0x")]
    if named and os.path.isfile(typer):
        gp = subprocess.run([typer, prc, LABELS, "mario"] + named, capture_output=True, text=True)
        for line in gp.stdout.splitlines():
            p = line.split("\t")
            if len(p) == 3:
                types[p[0]] = p[2]
    fields = []
    for k in order:
        t = types.get(k)
        if t is None:
            sample = next((row[k] for row in rows.values() if k in row), None)
            t = "bool" if isinstance(sample, bool) else "float" if isinstance(sample, float) else \
                "int" if isinstance(sample, int) else "hash40"
        if t not in ("float", "int", "bool"):
            # A hash in the prc: a bone name, or an enum the row stores as the game's 4-byte integer
            # (tools/gen-stats.py enum_value). Offered from the values the roster actually uses.
            t = "hash40"
        fields.append({"name": k, "type": t})
    # A float the dump printed as "2" is still a float: coerce by the field's type.
    for row in rows.values():
        for f in fields:
            v = row.get(f["name"])
            if f["type"] == "float" and isinstance(v, int) and not isinstance(v, bool):
                row[f["name"]] = float(v)
    return {"fields": fields, "rows": rows}


# A SPECIAL'S FAMILY by motion kind: the prefix, the prefix and a suffix (special_n_start), or the
# prefix and a NUMBER -- Marth's Dancing Blade is special_s1 to special_s4_*, Link's boomerang
# special_s1/_s2, Cloud's Cross Slash special_s1..3, Steve's crafting special_n1..3, Sora's magic
# special_n1..3. The numbered ones were missed until 2026-10-22: sixteen playable fighters had no
# side special at all. Terry's side special is special_f_* (Burn Knuckle) and special_b_* (Crack
# Shoot), his own names.
FIGHTER_SPECIAL_PREFIX = {("dolly", "sideb"): ("special_f", "special_air_f", "special_b", "special_air_b")}


def slot_motions(slot_id, kinds, fighter=None):
    """The predicate a motion kind must meet to belong to this slot (on this fighter)."""
    prefixes = catalog.SPECIAL_PREFIX.get(slot_id)
    if prefixes:
        prefixes = tuple(prefixes) + FIGHTER_SPECIAL_PREFIX.get((fighter, slot_id), ())
        return lambda k: any(k == p or k.startswith(p + "_") or (k.startswith(p) and k[len(p):len(p) + 1].isdigit())
                             for p in prefixes)
    return lambda k: k in kinds


def read_moves(db, fighters):
    """fighter -> slot -> a measured summary of that fighter's move in that slot."""
    c = db.cursor()
    out = {}
    status_links = {}
    for f, status, motion in c.execute("select fighter, status, motion from status_motions"):
        status_links.setdefault(f, {}).setdefault(motion, set()).add(status)
    for f in fighters:
        motions = {}
        for row in c.execute(
                "select kind, kind_hash, game_script, flags, cancel_frame, xlu_start, xlu_end, animation, "
                "anim_frames, anim_local from motions where fighter=? and agent='body'", (f,)):
            kind, kh, gs, flags, faf, xs, xe, anim, frames, local = row
            motions[kind] = {"hash": kh, "game": gs, "flags": flags, "faf": faf, "xlu": [xs, xe],
                             "anim": json.loads(anim) if anim else [], "frames": frames,
                             "local": bool(local and os.path.isfile(os.path.join(ROOT, local)))}
        hit = {}
        for script, frame, until, bone, dmg, angle, kbg, bkb, size in c.execute(
                "select script, frame, until, bone, damage, angle, kbg, bkb, size from hitboxes "
                "where fighter=? and agent=?", (f, f)):
            hit.setdefault(script, []).append((frame, until, bone, dmg, angle, kbg, bkb, size))
        # Each script's unconditional rate changes, in order, for to_game.
        rates = {}
        for script, frame, call, args in c.execute(
                "select script, frame, call, args from events where fighter=? and agent=? and cond=0 and loop=0 "
                "and call in ('FT_MOTION_RATE', 'MotionModule::set_rate') order by script, frame, seq", (f, f)):
            try:
                v = float(split_last(args))
            except (TypeError, ValueError):
                continue
            if v > 0 and frame is not None:
                rates.setdefault(script, []).append((frame, v if call == "FT_MOTION_RATE" else 1.0 / v))
        # Grab boxes are CATCH calls, not ATTACKs: a grab's startup is its first CATCH.
        catch = {}
        for script, frame in c.execute("select script, frame from events where fighter=? and agent=? and call='CATCH'", (f, f)):
            if frame is not None:
                catch[script] = min(catch.get(script, frame), frame)
        arts = {}
        for script, art in c.execute("select script, article from articles where fighter=? and agent=?", (f, f)):
            if art:
                arts.setdefault(script, set()).add(art)
        effs = {}
        for script, eff in c.execute("select script, effect from effects where fighter=? and agent=?", (f, f)):
            if eff:
                effs.setdefault(script, set()).add(eff)
        scripts = set(s for (s,) in c.execute("select script from acmd where fighter=? and agent=?", (f, f)))
        dirs = status_dirs(f)
        per = {}
        for slot_id, label, group, kinds in catalog.SLOTS:
            pred = slot_motions(slot_id, kinds, f)
            # The slot's own kinds first, in the catalog's order, so the summary describes the move
            # itself (special_s, not special_air_s_end), then the rest of a special's family.
            rest = sorted((k for k in motions if pred(k) and k not in kinds),
                          key=lambda k: (not k.endswith("_start"), "_air_" in k, k))
            mine = [k for k in kinds if k in motions] + rest
            if not mine:
                continue
            boxes, bones, articles, effects, statuses = [], set(), set(), set(), set()
            starts, catches = [], []
            for k in mine:
                m = motions[k]
                g = m["game"] or ("game_" + k.replace("_", ""))
                for frame, until, bone, dmg, angle, kbg, bkb, size in hit.get(g, []):
                    boxes.append((frame, until, dmg, angle, kbg, bkb, size))
                    # Startup is the move's own: an aerial's landing hit (landing_air_*, frame 1 of
                    # the landing) is not when the aerial comes out (Ultimate Frame Data agrees).
                    if frame is not None and not k.startswith("landing_"):
                        starts.append((to_game(frame, rates.get(g, [])), frame))
                    if bone:
                        bones.add(bone)
                for s in (g, "effect_" + g[5:], "sound_" + g[5:], "expression_" + g[5:]):
                    articles |= arts.get(s, set())
                effects |= effs.get("effect_" + g[5:], set())
                statuses |= status_links.get(f, {}).get("0x%x" % m["hash"], set()) if m["hash"] else set()
                if g in catch and not k.startswith("landing_"):
                    catches.append((to_game(catch[g], rates.get(g, [])), catch[g]))
            dmg_vals = []
            for b in boxes:
                try:
                    dmg_vals.append(float(b[2]))
                except (TypeError, ValueError):
                    pass
            # Startup and FAF in GAME frames, as frame data lists them; the script frame is kept too.
            first, first_script = min(starts, default=None) or min(catches, default=None) or (None, None)
            if first is None:
                first_script = min((b[0] for b in boxes if b[0] is not None), default=None)
                first = first_script
            main_rates = rates.get(motions[mine[0]]["game"] or "", [])
            main = motions[mine[0]]
            special = slot_id in catalog.SPECIAL_PREFIX
            own_dirs = sorted(x for x in (dirs or []) if any(
                x == p or (x.startswith(p) and (special or x[len(p):] in ("Start", "Hold", "Charge", "End")))
                for p in SLOT_STATUS_DIRS.get(slot_id, ())))
            # Aerial and throw directories are shared by the family, so only the family's own
            # name counts: AttackAir for every aerial, Throw for every throw.
            statuses |= set(own_dirs)
            machine = sorted(x for x in (dirs or []) for p in MACHINE_DIRS.get(slot_id, ()) if x.startswith(p))
            statuses |= set(machine)
            per[slot_id] = {
                "motions": mine,
                "frames": main["frames"],
                "faf": to_game(main["faf"], main_rates) if main["faf"] else None,
                "faf_script": main["faf"] or None,
                "rate_scaled": bool(main_rates),
                "xlu": main["xlu"] if main["xlu"][1] else None,
                "anim": main["anim"],
                "anim_local": all(motions[k]["local"] for k in mine if motions[k]["anim"]),
                "hitboxes": len(boxes),
                "first_active": first,
                "first_active_script": first_script,
                "max_damage": max(dmg_vals) if dmg_vals else None,
                "bones": sorted(bones),
                "articles": sorted(articles),
                "fx_own": sorted(e for e in effects if not e.startswith("sys_")),
                "fx_sys": len([e for e in effects if e.startswith("sys_")]),
                "statuses": sorted(statuses),
                "has_script": any((motions[k]["game"] or "") in scripts for k in mine),
                "status_known": dirs is not None,
                # Class 3 is a special with its own status machine. A normal whose source overrides
                # the common status (Fox's Attack, Corrin's AttackAir) is still a script and an
                # animation; the override is reported so it can be read before trusting the port.
                "klass": 3 if (special and statuses) or machine else 2,
                "overrides": [] if special else sorted(statuses),
            }
        out[f] = per
    return out


def build():
    t0 = time.time()
    if not os.path.isfile(SQLITE):
        raise SystemExit("no move index at %s -- run `python tools/move-index.py build` first" % SQLITE)
    os.makedirs(WORK, exist_ok=True)
    fighters = fighters_on_disk()
    log("%d fighters on disk" % len(fighters))
    scales = read_scales()
    costumes = read_costumes()
    stats = read_stats()
    log("fighter_param: %d rows x %d fields" % (len(stats["rows"]), len(stats["fields"])))
    motion = read_stats(FIGHTER_PARAM_MOTION, MOTIONPARAM)
    log("fighter_param_motion: %d rows x %d fields" % (len(motion["rows"]), len(motion["fields"])))
    db = sqlite3.connect(SQLITE)
    moves = read_moves(db, fighters)
    log("moves: %d fighters" % len(moves))
    out_f = []
    for f in fighters:
        name, series = catalog.FIGHTERS.get(f, (f, ""))
        bones = read_bones(f)
        out_f.append({
            "id": f, "name": name, "series": series,
            "scale": scales.get(f, {}).get("scale"), "weight": scales.get(f, {}).get("weight"),
            "index": scales.get(f, {}).get("index"),
            "costumes": costumes.get(f, []),
            "bones": bones,
            # A kind with no roster name (the Mii enemies, ptrainer_low, element) is engine machinery,
            # not a fighter: refused in both roles.
            "host": "refused" if f in catalog.REFUSED_HOST or f not in catalog.FIGHTERS else "caveat" if f in catalog.CAVEAT_HOST else "ok",
            "host_note": catalog.REFUSED_HOST.get(f) or catalog.CAVEAT_HOST.get(f) or
                         (None if f in catalog.FIGHTERS else "not a roster fighter (an engine pseudo-kind)"),
            "source": "refused" if f in catalog.REFUSED_SOURCE or f not in catalog.FIGHTERS else "ok",
            "has_stats": f in stats["rows"],
        })
    data = {
        "version": VERSION,
        "built": time.strftime("%Y-%m-%d %H:%M:%S"),
        "game": "13.0.5",
        "fighters": out_f,
        "slots": [{"id": s[0], "label": s[1], "group": s[2], "kinds": s[3]} for s in catalog.SLOTS],
        "slot_groups": catalog.SLOT_GROUPS,
        "stats": stats,
        "motion": motion,
        "motion_groups": [{"name": n, "prefix": p} for n, p in catalog.MOTION_GROUPS],
        "stat_groups": [{"name": n, "fields": fs, "coupled": c} for n, fs, c in catalog.STAT_GROUPS],
        "coupled": catalog.COUPLED,
        "moves": moves,
    }
    with open(CACHE + ".tmp", "w", encoding="utf-8") as fh:
        json.dump(data, fh)
    os.replace(CACHE + ".tmp", CACHE)
    log("wrote %s in %.1fs" % (os.path.relpath(CACHE, ROOT), time.time() - t0))
    return data


def load(rebuild=False):
    if not rebuild and os.path.isfile(CACHE):
        try:
            data = json.load(open(CACHE, encoding="utf-8"))
            if data.get("version") == VERSION:
                return data
        except ValueError:
            pass
    return build()


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "build":
        build()
    else:
        d = load()
        print("%d fighters, %d stat fields, built %s" % (len(d["fighters"]), len(d["stats"]["fields"]), d["built"]))
