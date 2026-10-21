"""A move in motion: the source fighter's own skeleton posed by its own animation, frame by frame,
with the move's hitboxes placed on the bones they are anchored to.

THE CONVENTIONS, each from the file formats (ssbh_data) and the move index:
  * matrices are row-vector: a point p maps to p * M, the translation in the last row
  * a bone's world matrix is its local matrix times its parent's world matrix
  * an animated bone's local matrix is scale * rotation * translation, from its track's frame;
    a bone the animation does not name keeps its rest (skeleton) transform
  * the fighter faces +Z, so the side view is (z, y)
  * the move index's frames are the frame data's: a box issued at frame N is out on frames
    N .. until-1 (checked against Ultimate Frame Data: Pikachu's ftilt, frame 6 to 9, is listed
    as startup 6, active 6-8), and frame f is drawn with the animation's frame f
The view is the fighter's own frame: Trans, the root motion the game moves the fighter by, is
held at the origin, and `top`-anchored boxes sit relative to it, as the game places them.
FT_MOTION_RATE is not applied (the move index records it, and so does this: `rate`).
"""
import json
import os
import re
import sqlite3
import subprocess

import gamedb

CACHE = os.path.join(gamedb.WORK, "anim")
# Face rigs, helpers and attachment points: not the body a reader looks at.
HIDDEN = re.compile(r"^(Trans|Throw|Have|Hat|Face|Mouth|Jaw|Tongue|Eye|Brow|Cheek|Teeth|H_|S_|O_|J_|C_|P_)"
                    r"|lip|_offset|_null|_eff|Null|Uplip|Downlip|Eyelid|Pupil", re.I)
_POSES = {}
_KEEP = 200   # poses held in memory, oldest out first: a long browse does not grow the server forever


def identity():
    return [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]


def mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(4)) for j in range(4)] for i in range(4)]


def trs(v):
    """A track value's local matrix, row-vector: scale, then rotation, then translation."""
    s, q, t = v["scale"], v["rotation"], v["translation"]
    x, y, z, w = q["x"], q["y"], q["z"], q["w"]
    # The column-vector rotation; the row-vector matrix is its transpose, each row scaled.
    r = [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
         [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
         [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
    sc = (s["x"], s["y"], s["z"])
    m = [[sc[i] * r[j][i] for j in range(3)] + [0.0] for i in range(3)]
    m.append([t["x"], t["y"], t["z"], 1.0])
    return m


def point(p, m):
    return [p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j] for j in range(3)]


def num(text):
    """A number from the move index's text: "3.5", or an optional's "Some(7.5)"; None otherwise."""
    m = re.fullmatch(r"\s*Some\((.*)\)\s*", text or "")
    try:
        return float(m.group(1) if m else text)
    except (TypeError, ValueError):
        return None


def skeleton(fighter):
    gamedb.read_bones(fighter)   # makes sure the cached JSON exists and is current
    path = os.path.join(gamedb.WORK, "skel", fighter + ".json")
    if not os.path.isfile(path):
        return None
    return json.load(open(path, encoding="utf-8"))["bones"]


def animation(anim_local):
    src = os.path.join(gamedb.ROOT, anim_local)
    if not os.path.isfile(src):
        return None
    out = os.path.join(CACHE, anim_local.replace("/", "_").replace("\\", "_") + ".json")
    if not os.path.isfile(out) or os.path.getmtime(out) < os.path.getmtime(src):
        os.makedirs(CACHE, exist_ok=True)
        subprocess.run([gamedb.SSBH, src, out], capture_output=True)
    try:
        return json.load(open(out, encoding="utf-8"))
    except (OSError, ValueError):
        return None


def move_pose(fighter, kind):
    """{frames, bones, pos, boxes, bounds, ...} for one motion kind of one fighter, or {error}."""
    key = (fighter, kind)
    if key in _POSES:
        return _POSES[key]
    sq = sqlite3.connect(gamedb.SQLITE)
    row = sq.execute("select game_script, anim_local, anim_frames from motions where fighter=? and agent='body' and kind=?",
                     (fighter, kind)).fetchone()
    if not row:
        return {"error": "%s has no motion %s" % (fighter, kind)}
    script, anim_local, anim_frames = row
    bones = skeleton(fighter)
    if not bones:
        return {"error": "no skeleton for %s (extracted/fighter/%s/model/body/c00/model.nusktb)" % (fighter, fighter)}
    anim = animation(anim_local) if anim_local else None
    if not anim:
        return {"error": "the animation for %s could not be read" % kind}
    tracks = {}
    for g in anim.get("groups", []):
        if g.get("group_type") != "Transform":
            continue
        for n in g["nodes"]:
            if n.get("tracks"):
                vals = n["tracks"][0]["values"].get("Transform")
                if vals:
                    tracks[n["name"]] = vals
    count = int(anim.get("final_frame_index", (anim_frames or 1) - 1)) + 1
    names = [b["name"] for b in bones]
    by_lower = {n.lower(): i for i, n in enumerate(names)}
    shown = [i for i, n in enumerate(names) if not HIDDEN.search(n)]
    # The nearest shown ancestor, so hiding a helper does not cut a limb in two.
    def shown_parent(i):
        p = bones[i]["parent_index"]
        while p is not None and p not in shown_set:
            p = bones[p]["parent_index"]
        return p
    shown_set = set(shown)
    draw = [(i, shown_parent(i)) for i in shown]
    index_of = {i: k for k, (i, _p) in enumerate(draw)}
    boxes = []
    for r in sq.execute("select frame, until, id, bone, damage, angle, size, x, y, z, x2, y2, z2, cond, kbg, bkb "
                        "from hitboxes where fighter=? and agent=? and script=? order by frame", (fighter, fighter, script)):
        frame, until, bid, bone, dmg, angle, size, x, y, z, x2, y2, z2, cond, kbg, bkb = r
        off = [num(x), num(y), num(z)]
        if None in off or num(size) is None or frame is None:
            continue
        end = [num(x2), num(y2), num(z2)]
        boxes.append({"frame": frame, "until": until, "id": bid, "bone": bone, "damage": num(dmg), "angle": angle,
                      "r": num(size), "off": off, "off2": end if None not in end else None, "cond": bool(cond),
                      "kbg": kbg, "bkb": bkb})
    # The body's hurtboxes: vl.prc hit_data, each a capsule (or sphere) between two offsets on a bone.
    hurt_rows = {}
    for path, value in sq.execute("select path, value from params where fighter=? and source='vl.prc' and path like 'hit_data.[%'", (fighter,)):
        m = re.match(r"hit_data\.\[(\d+)\]\.(\w+)$", path)
        if m:
            hurt_rows.setdefault(int(m.group(1)), {})[m.group(2)] = value
    hurt = []
    for _i, hr in sorted(hurt_rows.items()):
        o1 = [num(hr.get("offset1_" + a)) for a in "xyz"]
        o2 = [num(hr.get("offset2_" + a)) for a in "xyz"]
        if None in o1 or num(hr.get("size")) is None or (hr.get("node_id") or "").lower() not in by_lower:
            continue
        if "sphere" in (hr.get("check_type") or ""):
            o2 = o1
        hurt.append({"bone": by_lower[hr["node_id"].lower()], "o1": o1, "o2": o2 if None not in o2 else o1,
                     "r": num(hr["size"]), "part": (hr.get("part") or "").replace("collision_part_", "")})
    hurt_pos = []
    pos, live, lo, hi = [], [], [1e9, 1e9], [-1e9, -1e9]
    missing = set()
    for f in range(count):
        world = [None] * len(bones)

        # A parent can follow its child in the skeleton's list: resolved on demand, each once.
        def resolve(i):
            if world[i] is None:
                b = bones[i]
                vals = tracks.get(b["name"])
                local = trs(vals[min(f, len(vals) - 1)]) if vals else [list(x) for x in b["transform"]]
                if b["name"] == "Trans":
                    local = identity()
                p = b["parent_index"]
                world[i] = mul(local, resolve(p)) if p is not None else local
            return world[i]
        for i in range(len(bones)):
            resolve(i)
        pts = []
        for i, _p in draw:
            w = world[i][3]
            pts.append([round(w[2], 2), round(w[1], 2)])
        pos.append(pts)
        hp = []
        for hb in hurt:
            a, b2 = point(hb["o1"], world[hb["bone"]]), point(hb["o2"], world[hb["bone"]])
            hp.append([round(a[2], 2), round(a[1], 2), round(b2[2], 2), round(b2[1], 2)])
            for zz, yy in ((a[2], a[1]), (b2[2], b2[1])):
                lo = [min(lo[0], zz - hb["r"]), min(lo[1], yy - hb["r"])]
                hi = [max(hi[0], zz + hb["r"]), max(hi[1], yy + hb["r"])]
        hurt_pos.append(hp)
        on = []
        for k, bx in enumerate(boxes):
            if not (bx["frame"] <= f and (bx["until"] is None or f < bx["until"])):
                continue
            if bx["bone"] == "top":
                m = identity()
            elif bx["bone"].lower() in by_lower:
                m = world[by_lower[bx["bone"].lower()]]
            else:
                missing.add(bx["bone"])
                continue
            c = point(bx["off"], m)
            c2 = point(bx["off2"], m) if bx["off2"] else None
            on.append([k, round(c[2], 2), round(c[1], 2)] + ([round(c2[2], 2), round(c2[1], 2)] if c2 else []))
            for (zz, yy) in [(c[2], c[1])] + ([(c2[2], c2[1])] if c2 else []):
                lo = [min(lo[0], zz - bx["r"]), min(lo[1], yy - bx["r"])]
                hi = [max(hi[0], zz + bx["r"]), max(hi[1], yy + bx["r"])]
        live.append(on)
        for zz, yy in pts:
            lo = [min(lo[0], zz), min(lo[1], yy)]
            hi = [max(hi[0], zz), max(hi[1], yy)]
    rate = [list(e) for e in sq.execute("select frame, args from events where fighter=? and agent=? and script=? and call like '%MOTION_RATE%'",
                                        (fighter, fighter, script))]
    res = {"fighter": fighter, "kind": kind, "script": script, "anim": os.path.basename(anim_local), "frames": count,
           "bones": [[names[i], index_of.get(p)] for i, p in draw], "pos": pos, "boxes": boxes, "live": live,
           "hurt": [{"r": hb["r"], "part": hb["part"], "bone": names[hb["bone"]]} for hb in hurt], "hurt_pos": hurt_pos,
           "bounds": [round(lo[0], 2), round(lo[1], 2), round(hi[0], 2), round(hi[1], 2)],
           "missing_bones": sorted(missing), "rate": rate}
    _POSES[key] = res
    while len(_POSES) > _KEEP:
        _POSES.pop(next(iter(_POSES)))
    return res
