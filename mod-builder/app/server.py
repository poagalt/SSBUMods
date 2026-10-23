"""The builder's GUI server: a local web app over the Game Database and the generator.

    python -I mod-builder/app/server.py [--port 8765] [--no-browser]

Serves mod-builder/app/web and a JSON API on 127.0.0.1 only. Characters are saved as specs in
work/builder/characters/<id>.json; generated output goes to work/builder/out/<id>/.
"""
import argparse
import json
import mimetypes
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
import traceback
import urllib.parse
import webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import catalog  # noqa: E402
import gamedb  # noqa: E402
import generate  # noqa: E402
import deploy  # noqa: E402
import pose  # noqa: E402
import needs  # noqa: E402

WEB = os.path.join(HERE, "web")
CHARS = os.path.join(ROOT, "work", "builder", "characters")
os.makedirs(CHARS, exist_ok=True)

DB = {"data": None, "json": None}
DB_LOCK = threading.Lock()
JOBS = {}
JOBS_LOCK = threading.Lock()


# Seeded at import, so the first edit after launch is seen as an edit (an empty table would only
# record it, and the edit would wait for a second one).
# needs before generate, which imports it.
_RELOADABLE = ("catalog", "needs", "generate", "deploy", "pose")
_MTIMES = {sys.modules[n].__file__: os.path.getmtime(sys.modules[n].__file__) for n in _RELOADABLE}


def fresh():
    """Reload the generator modules when their source changed, so an edit to generate.py, deploy.py,
    catalog.py or pose.py takes effect on the next request without restarting the server.
    gamedb.py is not reloaded: the database it built is held in memory (Rebuild the database)."""
    import importlib
    global generate, deploy, catalog, pose, needs
    for name in _RELOADABLE + ("parity",):
        mod = sys.modules.get(name)
        if mod is None:
            continue
        path = mod.__file__
        m = os.path.getmtime(path)
        if _MTIMES.get(path) not in (None, m):
            importlib.reload(mod)
            FITS.clear()
        _MTIMES[path] = m
    generate, deploy, catalog, pose, needs = (sys.modules["generate"], sys.modules["deploy"], sys.modules["catalog"],
                                              sys.modules["pose"], sys.modules["needs"])


# (host, slot) -> {source: {fit, why}}: which class-3 moves of a slot can run natively on a host,
# for the move browser. Cleared when the generator's modules reload.
FITS = {}
FITS_LOCK = threading.Lock()


def fits(host, slot):
    """Every class-3 move of `slot` judged for `host` as the generator would: "native" (it runs as
    it is), "remap" (with "Install them at free numbers"), or "blocked" and the first reason."""
    key = (host, slot)
    with FITS_LOCK:
        if key in FITS:
            return FITS[key]
    # On disk too, for as long as the code that judges them and the article audit are unchanged:
    # judging every special for a body takes a minute, and the answer is the same next time.
    import hashlib
    times = [os.path.getmtime(os.path.join(HERE, x)) for x in ("needs.py", "generate.py", "server.py")]
    times.append(os.path.getmtime(generate.ARTICLE_AUDIT) if os.path.isfile(generate.ARTICLE_AUDIT) else 0)
    # And the shape of an answer: a server started before a change still writes the old shape under
    # the new files' times (`missing` was added 2026-10-22).
    times.append("fits 2")
    stamp = hashlib.sha1(repr(times).encode()).hexdigest()
    cache = os.path.join(ROOT, "work", "builder", "fits", "%s_%s.json" % (host, slot))
    try:
        saved = json.load(open(cache, encoding="utf-8"))
        if saved.get("stamp") == stamp:
            with FITS_LOCK:
                FITS[key] = saved["fits"]
            return saved["fits"]
    except (OSError, ValueError, KeyError):
        pass
    out = {}
    for src, moves in db()["moves"].items():
        m = moves.get(slot)
        if src == host or not m or m.get("klass") != 3:
            continue
        need = needs.analyse(src, slot, m)
        plan = needs.native_plan(src, slot, host, need, clone_articles=True)
        # The experimental paths a fit leans on, each with its own hardware test (mod-builder/TESTS.md).
        via = (["objects cloned"] if plan.get("clone") else []) + (
            ["its item made through ItemModule"] if plan.get("items") else []) + (
            ["its resets made on %d common status line(s)" % len({(r["kind"], r["line"]) for r in plan["resets"]})] if plan.get("resets") else []) + (
            ["helpers in main that touch only what every fighter has"] if need.get("specializer") else [])
        names = {f["id"]: f["name"] for f in db()["fighters"]}
        # A PART ITS SOURCE'S FIGHTER CALLBACKS DRIVE (needs.native_entries, needs.callback_reads):
        # Marth's counter hit, Meta Knight's loop. It runs, and that part may never happen here.
        cb = list(need.get("native_entry") or []) + [w.split("_STATUS_", 1)[-1].lower() for w in need.get("callback_reads") or []]
        missing = ("Part of it may not happen on %s: it relies on %s's own engine code, which runs only for %s (it enters "
                   "or sets %s)" % (names.get(host, host), names.get(src, src), names.get(src, src), ", ".join(cb[:3]))) if cb else None
        if plan["problems"]:
            out[src] = {"fit": "blocked", "why": plan["problems"][0], "plain": plain_problem(plan["problems"][0], names.get(src, src))}
        elif needs.collisions(host, {slot: (src, need)}):
            out[src] = {"fit": "remap", "why": "its statuses land on the host's own: needs remapping" + "".join("; " + v for v in via),
                        "plain": "Works (new: not yet tested on a console)", "beta": True, "missing": missing}
        else:
            beta = bool(via)
            out[src] = {"fit": "native", "why": "its own code runs here" + "".join(", " + v for v in via),
                        "plain": "Works" + (" (new: not yet tested on a console)" if beta else ""), "beta": beta, "missing": missing}
    with FITS_LOCK:
        FITS[key] = out
    try:
        os.makedirs(os.path.dirname(cache), exist_ok=True)
        json.dump({"stamp": stamp, "fits": out}, open(cache, "w", encoding="utf-8"))
    except OSError:
        pass
    return out


def plain_problem(p, src):
    """Why a special cannot run on the chosen body, for someone who has never modded: what the move
    does that is not carried over yet, not how the builder knows."""
    m = re.match(r"^article ([a-z0-9_]+): (.*)$", p)
    if m:
        art, why = m.group(1).replace("_", " "), m.group(2)
        if "modders report" in why and "DLC" in why:
            return "Its %s is from a fighter whose projectiles modders report crash when carried over" % art
        if "modders report" in why:
            return "This body can't take another fighter's projectiles: modders report a crash"
        if "not on disk" in why:
            return "Needs its %s's files from your copy of the game first: Fetch article files, with Smash running" % art
        if "an item" in why:
            return "Uses an item (%s), which can't be carried over yet" % art
        if "itself" in why:
            return "Its %s makes another object, which can't be carried over yet" % art
        if "of its own" in why:
            return "This body has its own %s, and the newer Smashline won't take a second one of that name" % art
        if "reads" in why and "param entry" in why:
            return "Its %s only works with %s in the match" % (art, src)
        if "not been audited" in why:
            return "Its %s hasn't been checked yet" % art
        return "Its %s can't be carried over yet" % art
    if p.startswith("unmapped"):
        # work/rea/<fighter>-statusmap.txt has no address for its statuses: Sora's code file was never
        # extracted, and Olimar's map stops before his own statuses.
        return "%s's code hasn't been indexed yet, so the builder can't check this move" % src
    if p.startswith("grab") and "leads into a grab" in p:
        return "It can lead into one of %s's grabs, which aren't supported yet" % src
    if p.startswith("grab"):
        return "It grabs the opponent, which isn't supported yet"
    if p.startswith("fighter-system") and "own kinetic types" in p:
        # needs.analyse, own_kinetics: Rush Coil fell instead of jumping on Fox (2026-10-22).
        return "It moves by %s's own physics, which only %s's engine sets up: here it would not move right" % (src, src)
    if p.startswith("fighter-system"):
        return "It relies on something only %s has (a meter, a form, or a gimmick)" % src
    if "double jump" in p and "hold still" in p:
        return "Out of a double jump it follows %s's double jump, which this body doesn't have" % src
    if "only %s's own code sets" % src in p or "own code sets" in p:
        return "It reads a value only %s's own code keeps (a meter's limit, a size, a position), which would be 0 on this body" % src
    if "is also used by" in p:
        return "It shares a setting with %s's other moves, which can't be carried over yet" % src
    if "statuses outside this move" in p:
        return "It changes into another form or fighter, which isn't supported"
    return "Not supported yet"


def db():
    with DB_LOCK:
        if DB["data"] is None:
            DB["data"] = gamedb.load()
            DB["json"] = json.dumps(DB["data"]).encode("utf-8")
        return DB["data"]


def db_json():
    db()
    return DB["json"]


# ---- jobs: long work on a thread, its log readable while it runs -------------------------------

class Job:
    def __init__(self, kind, target):
        self.id = "%s-%d" % (kind, int(time.time() * 1000))
        self.kind, self.target = kind, target
        self.lines, self.state, self.result = [], "running", None
        self.started = time.time()
        self.ended = None

    def log(self, line):
        for l in str(line).splitlines() or [""]:
            self.lines.append(l)

    def view(self, since=0):
        # One snapshot: a line appended between slicing and counting would otherwise be skipped.
        lines = list(self.lines)
        return {"id": self.id, "kind": self.kind, "target": self.target, "state": self.state,
                "lines": lines[since:], "next": len(lines), "result": self.result,
                "elapsed": round((self.ended or time.time()) - self.started, 1)}


class Busy(Exception):
    pass


def start_job(kind, target, fn):
    """One job per character at a time: a generate while a build of the same character runs would
    delete the tree the compiler is reading."""
    job = Job(kind, target)
    with JOBS_LOCK:
        running = [j for j in JOBS.values() if j.target == target and j.state == "running"]
        if running:
            raise Busy("%s is busy: its %s job is still running" % (target, running[0].kind))
        JOBS[job.id] = job

    def run():
        try:
            job.result = fn(job)
            # A refusal comes back as {"ok": False, "errors": [...]}: its reasons belong in the log,
            # where the Build tab shows them, not only in the result.
            for e in (job.result or {}).get("errors") or []:
                job.log("ERROR: %s" % e)
            job.state = "done" if (job.result or {}).get("ok", True) else "failed"
        except BaseException as e:  # noqa: BLE001 -- a job's failure is reported, not raised;
            # BaseException too: gamedb.build() raises SystemExit when the move index is missing,
            # which would otherwise leave the job "running" and its target busy until a restart.
            job.log("ERROR: %s" % (e if str(e) else type(e).__name__))
            job.log(traceback.format_exc())
            job.state = "failed"
            job.result = {"ok": False, "errors": [str(e) or type(e).__name__]}
        job.ended = time.time()
    threading.Thread(target=run, daemon=True).start()
    return job


def fetch_vanilla(job, spec):
    """The game's own files the character needs, pulled from the RUNNING game (tools/arc-fetch.sh,
    which resumes and skips what is on disk). Smash must be open with libarc_network installed."""
    need = generate.vanilla_needed(spec)
    fx = generate.effects_needed(spec)
    if not need and not fx:
        job.log("every file is on disk already")
        return {"ok": True, "fetched": 0}
    lst = os.path.join(generate.OUT_ROOT, spec["id"], "work", "vanilla-needed.txt")
    os.makedirs(os.path.dirname(lst), exist_ok=True)
    bash = shutil.which("bash") or next((b for b in ("C:/Program Files/Git/bin/bash.exe", "C:/Program Files (x86)/Git/bin/bash.exe")
                                         if os.path.isfile(b)), None)
    if not bash:
        return {"ok": False, "errors": ["bash (Git for Windows) is needed to run tools/arc-fetch.sh"]}
    rc = 0
    # One pull at a time, the vanilla files and then the effect archives, each into its own tree.
    for files, out in ((need, generate.VANILLA), (fx, os.path.join(ROOT, "work", "effects", "arc"))):
        if not files:
            continue
        part = lst + (".fx" if out != generate.VANILLA else "")
        open(part, "w", encoding="utf-8", newline="\n").write("\n".join(files) + "\n")
        job.log("pulling %d file(s) from the running game into %s" % (len(files), os.path.relpath(out, ROOT)))
        p = subprocess.Popen([bash, "tools/arc-fetch.sh", part, os.path.relpath(out, ROOT).replace(os.sep, "/")],
                             cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace",
                             env=dict(os.environ, MSYS_NO_PATHCONV="1"))
        for line in p.stdout:
            job.log(line.rstrip("\n"))
        rc = rc or p.wait()
    left = generate.vanilla_needed(spec) + generate.effects_needed(spec)
    if left:
        return {"ok": False, "errors": ["%d file(s) still missing (rc %d): is Smash running, with libarc_network in the "
                                        "skyline plugins? Generate again once they are in." % (len(left), rc)]}
    job.log("all %d file(s) on disk: generate again to ship the body" % len(need))
    return {"ok": True, "fetched": len(need)}


def fetch_articles(job):
    """Every file the native specials' clonable articles wait on, in one pull from the running game
    (app/fetch_articles.py's list): one console session instead of one per character."""
    import fetch_articles as fa
    want = fa.missing_files(db())
    fx = fa.missing_effects()
    if not want and not fx:
        job.log("every projectile and effect file is on this computer already")
        return {"ok": True, "fetched": 0}
    bash = shutil.which("bash") or next((b for b in ("C:/Program Files/Git/bin/bash.exe", "C:/Program Files (x86)/Git/bin/bash.exe")
                                         if os.path.isfile(b)), None)
    if not bash:
        return {"ok": False, "errors": ["bash (Git for Windows) is needed to run tools/arc-fetch.sh"]}
    rc = 0
    # The projectiles' files, then every fighter's effect archive, each into its own tree.
    for files, lst, out, what in ((sorted(want), fa.OUT, generate.VANILLA, "projectile file(s) for %d special(s)" % len({u for us in want.values() for u in us})),
                                  (fx, fa.EFFECTS_OUT, fa.EFFECTS_DIR, "fighter effect archive(s)")):
        if not files:
            continue
        with open(lst, "w", encoding="utf-8", newline="\n") as fh:
            fh.write("".join(p + "\n" for p in files))
        job.log("pulling %d %s from the running game into %s" % (len(files), what, os.path.relpath(out, ROOT)))
        p = subprocess.Popen([bash, "tools/arc-fetch.sh", os.path.relpath(lst, ROOT).replace(os.sep, "/"), os.path.relpath(out, ROOT).replace(os.sep, "/")],
                             cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace",
                             env=dict(os.environ, MSYS_NO_PATHCONV="1"))
        for line in p.stdout:
            job.log(line.rstrip("\n"))
        rc = rc or p.wait()
    with FITS_LOCK:
        FITS.clear()
    # The verdicts kept on disk said "its files are not here": judged again from scratch.
    shutil.rmtree(os.path.join(ROOT, "work", "builder", "fits"), ignore_errors=True)
    left = len(fa.missing_files(db())) + len(fa.missing_effects())
    if left:
        return {"ok": False, "errors": ["%d file(s) still missing (rc %d): is Smash running, with libarc_network in the "
                                        "skyline plugins?" % (left, rc)]}
    job.log("all %d file(s) on this computer: the move browser judges the specials again" % (len(want) + len(fx)))
    return {"ok": True, "fetched": len(want) + len(fx)}


def build_plugin(job, char_id):
    """The character's plugin, built with quarantine (generate.build)."""
    spec = json.load(open(os.path.join(CHARS, char_id + ".json"), encoding="utf-8"))
    return generate.build(spec, db(), job.log)


# ---- move detail, straight from the move index ---------------------------------------------------

def move_detail(fighter, slot):
    d = db()
    m = d["moves"].get(fighter, {}).get(slot)
    if not m:
        return None
    sq = sqlite3.connect(gamedb.SQLITE)
    boxes = []
    scripts = []
    for kind in m["motions"]:
        row = sq.execute("select game_script, cancel_frame, xlu_start, xlu_end, anim_frames from motions "
                         "where fighter=? and agent='body' and kind=?", (fighter, kind)).fetchone()
        if not row:
            continue
        gs, faf, xs, xe, frames = row
        scripts.append({"kind": kind, "game": gs, "faf": faf, "xlu": [xs, xe], "frames": frames})
        for r in sq.execute("select frame, until, id, bone, damage, angle, kbg, fkb, bkb, size, x, y, z, attr, "
                            "shield_damage, hitlag from hitboxes where fighter=? and agent=? and script=? order by frame",
                            (fighter, fighter, gs)):
            boxes.append(dict(zip(("frame", "until", "id", "bone", "damage", "angle", "kbg", "fkb", "bkb", "size",
                                   "x", "y", "z", "attr", "shield_damage", "hitlag"), r), kind=kind))
    effects = [r[0] for r in sq.execute("select distinct effect from effects where fighter=? and agent=? and script in (%s)"
                                        % ",".join("?" * len(scripts)), [fighter, fighter] +
                                        ["effect_" + (s["game"] or "")[5:] for s in scripts]) if r[0]] if scripts else []
    sounds = [r[0] for r in sq.execute("select distinct sound from sounds where fighter=? and agent=? and script in (%s)"
                                       % ",".join("?" * len(scripts)), [fighter, fighter] +
                                       ["sound_" + (s["game"] or "")[5:] for s in scripts]) if r[0]] if scripts else []
    source = None
    if scripts and scripts[0]["game"]:
        f = sq.execute("select motion_file from acmd where fighter=? and agent=? and script=?",
                       (fighter, fighter, scripts[0]["game"])).fetchone()
        if f:
            text = open(os.path.join(ROOT, f[0]), encoding="utf-8", errors="replace").read()
            fn = generate.extract_fn(text, scripts[0]["game"])
            source = fn[:12000] if fn else None
    # Each article the move spawns, and whether "clone them from their sources" would carry it.
    arts = []
    for a in m.get("articles") or []:
        ap = generate.article_plan(fighter, a)
        arts.append({"art": ap.get("art") or a.split("_ARTICLE_")[-1].lower(),
                     "ok": bool(ap.get("ok") or ap.get("ok_but_files")), "fetch": bool(ap.get("ok_but_files") and not ap.get("ok")),
                     "donor_params": bool(ap.get("donor_params")), "why": ap.get("why")})
    return {"fighter": fighter, "slot": slot, "summary": m, "motions": scripts, "hitboxes": boxes,
            "effects": effects, "sounds": sounds, "source": source, "articles": arts}


# ---- presets: the two characters this project already built, as specs ---------------------------

def preset_rat():
    moves = {}
    tsv = os.path.join(ROOT, "tools", "moves.tsv")
    stem_slot = {"attack11": "jab1", "attack12": "jab2", "attack13": "jab3", "attack100": "rapid", "attackdash": "dash",
                 "attacks3": "ftilt", "attackhi3": "utilt", "attacklw3": "dtilt", "attacks4": "fsmash",
                 "attackhi4": "usmash", "attacklw4": "dsmash", "attackairn": "nair", "attackairf": "fair",
                 "attackairb": "bair", "attackairhi": "uair", "attackairlw": "dair", "catchattack": "pummel",
                 "throwb": "bthrow", "throwhi": "uthrow", "throwlw": "dthrow", "downattacku": "getup_u",
                 "downattackd": "getup_d", "slipattack": "trip", "cliffattack": "ledge", "specialhi": "upb",
                 "speciallw": "downb", "specialsstart": "sideb"}
    for line in open(tsv, encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        p = line.split()
        if len(p) >= 3 and p[2] in stem_slot and stem_slot[p[2]] not in moves:
            moves[stem_slot[p[2]]] = p[0]
    moves.setdefault("fthrow", "donkey")
    moves.setdefault("neutralb", "packun")
    moves.setdefault("grab", "plizardon")
    stats, motion = {}, {}
    gen = os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "stats", "generated.rs")
    if os.path.isfile(gen):
        whole = open(gen, encoding="utf-8").read()
        # Rat of Doom's air dodges (Fox's windows), the fighter_param_motion values.
        mtext = whole.split("pub const RAT_MOTION")[1].split("pub const")[0] if "pub const RAT_MOTION" in whole else ""
        for kind, val, name in re.findall(r"V::(\w)\(([^)]*)\), \"([a-z0-9_]+)\"", mtext):
            if kind in ("F", "I"):
                motion[name] = float(val)
        text = whole.split("pub const RAT_MOTION")[0]
        for kind, val, name in re.findall(r"V::(\w)\(([^)]*)\), \"([a-z0-9_]+)\"", text):
            if kind == "F":
                stats[name] = float(val)
            elif kind == "I":
                stats[name] = int(val)
            elif kind == "B":
                stats[name] = val == "true"
    return {"id": "preset-ratofdoom", "name": "Rat of Doom (reference)", "name_id": "ratofdoomref", "host": "pikachu",
            "base": 120, "colours": 8, "moves": moves, "stats": stats, "motion": motion, "color": "#c0392b", "tags": ["reference"],
            "notes": "Rat of Doom's move map (tools/moves.tsv) and stats (plugin/src/stats/generated.rs), as a spec. "
                     "The shipped Rat of Doom is hand-built; this is what the builder makes of the same choices."}


# ---- HTTP ----------------------------------------------------------------------------------------

def char_meta(s):
    """What the GUI shows about a saved spec's outputs: when it was saved, generated and built, and
    whether the generated tree is still the spec's (`_stale` names why not)."""
    meta = {"_saved": None, "_generated": None, "_built": None, "_stale": None}
    path = os.path.join(CHARS, s.get("id", "") + ".json")
    if os.path.isfile(path):
        meta["_saved"] = os.path.getmtime(path)
    rep = os.path.join(generate.OUT_ROOT, s.get("id", ""), "report.json")
    if os.path.isfile(rep):
        meta["_generated"] = os.path.getmtime(rep)
    nro = generate.nro_path(s) if s.get("name_id") else ""
    if nro and os.path.isfile(nro):
        meta["_built"] = os.path.getmtime(nro)
    meta["_stale"] = deploy.staleness(s)
    return meta


def list_characters():
    out = []
    for f in sorted(os.listdir(CHARS)):
        if f.endswith(".json"):
            try:
                s = json.load(open(os.path.join(CHARS, f), encoding="utf-8"))
            except ValueError:
                # A spec that does not parse is shown, not hidden: hiding it looks like deletion.
                out.append({"id": f[:-5], "name": f[:-5] + " (unreadable)", "_broken": True})
                continue
            s.update(char_meta(s))
            out.append(s)
    return out


SAFE_ID = re.compile(r"^[a-z0-9][a-z0-9_-]{0,40}$")


class Handler(BaseHTTPRequestHandler):
    server_version = "FighterBuilder/1.0"

    def refused(self, mutating):
        """A request this local server must not serve, or None.

        ANY WEB PAGE CAN SEND A REQUEST TO 127.0.0.1. A page on another origin can POST a
        text/plain body without a preflight, so without these checks visiting one could start a
        real deploy; a DNS-rebound name could read the API. So: the Host must be this server's own
        name (rebinding sends another), and a request that changes anything must carry the
        X-Fighter-Builder header (which no cross-origin page can add without a preflight, and the
        preflight is refused) and, if it says where it came from, come from this origin."""
        port = self.server.server_address[1]
        own = {"127.0.0.1:%d" % port, "localhost:%d" % port}
        if (self.headers.get("Host") or "").lower() not in own:
            return "this server answers only to its own address"
        if mutating:
            if self.headers.get("X-Fighter-Builder") != "1":
                return "missing the app's request header"
            origin = self.headers.get("Origin")
            if origin and origin.lower().replace("http://", "", 1) not in own:
                return "a request from another origin"
        return None

    def log_message(self, fmt, *args):
        if os.environ.get("BUILDER_VERBOSE"):
            sys.stderr.write("  http: %s\n" % (fmt % args))

    def send(self, code, body, ctype="application/json; charset=utf-8", extra=None):
        if body is None:
            body = b"null"
        elif isinstance(body, (dict, list)):
            body = json.dumps(body).encode("utf-8")
        elif isinstance(body, str):
            body = body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def body(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        try:
            return json.loads(raw.decode("utf-8")) if raw else {}
        except (UnicodeDecodeError, ValueError) as e:
            raise BadRequest("the body is not JSON: %s" % e)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        path, q = url.path, urllib.parse.parse_qs(url.query)
        why = self.refused(False)
        if why:
            return self.send(403, {"error": why})
        try:
            fresh()
            if path == "/favicon.ico":
                # The page carries its own SVG icon; this is only the browser's automatic probe.
                self.send_response(204)
                self.end_headers()
                return
            if path == "/api/db":
                return self.send(200, db_json())
            if path == "/api/characters":
                return self.send(200, list_characters())
            m = re.match(r"^/api/characters/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                p = os.path.join(CHARS, m.group(1) + ".json")
                return self.send(200, json.load(open(p, encoding="utf-8"))) if os.path.isfile(p) else self.send(404, {"error": "no such character"})
            m = re.match(r"^/api/move/([a-z0-9_]+)/([a-z0-9_]+)$", path)
            if m:
                d = move_detail(m.group(1), m.group(2))
                return self.send(200, d) if d else self.send(404, {"error": "no such move"})
            m = re.match(r"^/api/fits/([a-z0-9_]+)/([a-z0-9_]+)$", path)
            if m:
                if m.group(1) not in db()["moves"] or m.group(2) not in catalog.SLOT_BY_ID:
                    return self.send(404, {"error": "no such host or slot"})
                return self.send(200, fits(m.group(1), m.group(2)))
            m = re.match(r"^/api/needs/([a-z0-9_]+)/([a-z0-9_]+)/([a-z0-9_]+)$", path)
            if m:
                # A status-machine move's needs (needs.py), and what running its own code on this host takes.
                src, slot, host = m.groups()
                smove = db()["moves"].get(src, {}).get(slot)
                if not smove:
                    return self.send(404, {"error": "no such move"})
                need = needs.analyse(src, slot, smove)
                if not need:
                    return self.send(200, {"klass": smove.get("klass")})
                # With cloning on, so the readout says whether a move whose objects are the move fits.
                plan = needs.native_plan(src, slot, host, need, clone_articles=True)
                clash = needs.collisions(host, {slot: (src, need)})
                return self.send(200, {"klass": 3, "need": need, "plan": {k: plan[k] for k in ("problems",)},
                                       "clone": len(plan.get("clone", [])),
                                       "lines": len(plan["lines"]), "blank": len(plan["blank"]), "params": len(plan["params"]),
                                       "collisions": [list(c) for c in clash]})
            m = re.match(r"^/api/pose/([a-z0-9_]+)/([a-z0-9_]+)$", path)
            if m:
                # One motion posed frame by frame, its hitboxes on their bones (pose.py).
                return self.send(200, pose.move_pose(m.group(1), m.group(2)))
            m = re.match(r"^/api/jobs/([^/]+)$", path)
            if m:
                job = JOBS.get(m.group(1))
                return self.send(200, job.view(int(q.get("since", ["0"])[0]))) if job else self.send(404, {"error": "no such job"})
            if path == "/api/jobs":
                return self.send(200, [j.view(len(j.lines)) for j in sorted(JOBS.values(), key=lambda j: -j.started)][:30])
            m = re.match(r"^/api/report/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                p = os.path.join(generate.OUT_ROOT, m.group(1), "report.json")
                # Not generated yet is an answer, not an error: null.
                return self.send(200, json.load(open(p, encoding="utf-8")) if os.path.isfile(p) else None)
            m = re.match(r"^/api/output/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                # The generated tree, read-only: a file list, or one text file's contents.
                base = os.path.join(generate.OUT_ROOT, m.group(1))
                rel = q.get("path", [""])[0]
                if not rel:
                    files = []
                    for sub in ("mod", "plugin/src", "roster", "scaffold"):
                        top = os.path.join(base, sub)
                        for b, _d, names in os.walk(top):
                            for f in names:
                                full = os.path.join(b, f)
                                files.append({"path": os.path.relpath(full, base).replace(os.sep, "/"), "bytes": os.path.getsize(full)})
                    for extra in ("plugin/Cargo.toml", "report.json", "quarantine.json"):
                        full = os.path.join(base, extra)
                        if os.path.isfile(full):
                            files.append({"path": extra, "bytes": os.path.getsize(full)})
                    return self.send(200, sorted(files, key=lambda x: x["path"]))
                full = os.path.normpath(os.path.join(base, rel))
                # Inside this character's folder: a sibling with the same prefix (test vs test2) is not.
                if not full.startswith(os.path.normpath(base) + os.sep) or not os.path.isfile(full):
                    return self.send(404, {"error": "no such file"})
                if not full.endswith((".rs", ".toml", ".json", ".row", ".txt", ".xmsbt", ".md", ".yml")):
                    return self.send(200, {"path": rel, "binary": True, "bytes": os.path.getsize(full)})
                raw = open(full, "rb").read()
                text = raw.decode("utf-16") if raw[:2] == bytes([0xFF, 0xFE]) else raw.decode("utf-8", "replace")
                return self.send(200, {"path": rel, "text": text[:400000], "bytes": len(raw)})
            m = re.match(r"^/api/parity/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                import parity
                try:
                    rows = parity.compare(m.group(1))
                except FileNotFoundError as e:
                    return self.send(200, {"ok": False, "error": str(e), "rows": []})
                return self.send(200, {"ok": True, "rows": [dict(zip(("slot", "source", "script", "what", "match"), r)) for r in rows]})
            m = re.match(r"^/api/sdzip/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                # The character laid out as the SD card wants it, for an install without FTP.
                import zipfile
                spec = json.load(open(os.path.join(CHARS, m.group(1) + ".json"), encoding="utf-8"))
                out = os.path.join(generate.OUT_ROOT, spec["id"])
                mod = os.path.join(out, "mod")
                nro = generate.nro_path(spec)
                row = os.path.join(out, "roster", spec["name_id"] + ".row")
                # The same gate as deploy: never a plugin with a tree it was not built for, nor a
                # tree generated before the spec's last edit.
                stale = deploy.staleness(spec)
                if stale:
                    return self.send(409, {"error": stale})
                zpath = os.path.join(out, "%s-sd.zip" % spec["name_id"])
                folder = deploy.safe_folder(spec["name"])
                with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
                    for b, _d, names in os.walk(mod):
                        for f in names:
                            full = os.path.join(b, f)
                            z.write(full, "ultimate/mods/%s/%s" % (folder, os.path.relpath(full, mod).replace(os.sep, "/")))
                    z.write(nro, deploy.PLUGINS.lstrip("/") + "/libcustom_%s.nro" % spec["name_id"])
                    z.write(row, deploy.ROSTER_DIR.lstrip("/") + "/%s.row" % spec["name_id"])
                    readme = ("%s, generated by the Fighter Builder." % spec["name"],
                              "Copy these folders to the root of the SD card.",
                              "The row and stats are read by Rat of Doom's plugin, which must be installed.")
                    z.writestr("README.txt", "".join(line + chr(13) + chr(10) for line in readme))
                data = open(zpath, "rb").read()
                return self.send(200, data, "application/zip",
                                 {"Content-Disposition": 'attachment; filename="%s-sd.zip"' % spec["name_id"]})
            if path == "/api/trouble":
                # Moves that depend on their own fighter's systems (trouble.py): measured, and explained.
                import trouble
                return self.send(200, trouble.summary())
            if path == "/api/export-zip":
                # A finished export's zip (export.py), for the browser to download.
                import export
                want = (q.get("path") or [""])[0]
                target = os.path.realpath(want)
                if not (target.startswith(os.path.realpath(export.EXPORT_ROOT) + os.sep) and target.endswith(".zip") and os.path.isfile(target)):
                    return self.send(404, {"error": "no such export"})
                return self.send(200, open(target, "rb").read(), "application/zip",
                                 {"Content-Disposition": 'attachment; filename="%s"' % os.path.basename(target).replace('"', "")})
            m = re.match(r"^/api/vanilla/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                # How many of the game's own files this character needs are on disk (generate.body_files).
                spec = json.load(open(os.path.join(CHARS, m.group(1) + ".json"), encoding="utf-8"))
                b = generate.body_files(spec["host"], int(spec.get("colours") or 1))
                # The body's files, and the cloned articles' (generate.vanilla_needed has both).
                return self.send(200, {"total": len(b["paths"]), "missing": len(generate.vanilla_needed(spec, db())),
                                       "body_missing": len(b["missing"])})
            if path == "/api/effect-donors":
                # Fighters whose effect archive is local, so the source-effects option can carry theirs.
                return self.send(200, sorted(generate.local_effect_donors()))
            if path == "/api/rows":
                # The rows already on the card (Rat of Doom, George), for collision-free costume ranges.
                return self.send(200, generate.FIXED_ROWS)
            if path == "/api/presets":
                return self.send(200, [preset_rat()])
            if path == "/api/console":
                return self.send(200, deploy.console_info())
            # Static files.
            rel = "index.html" if path in ("/", "") else path.lstrip("/")
            full = os.path.normpath(os.path.join(WEB, rel))
            if not full.startswith(os.path.normpath(WEB) + os.sep) or not os.path.isfile(full):
                return self.send(404, "not found", "text/plain")
            ctype = mimetypes.guess_type(full)[0] or "application/octet-stream"
            if ctype.startswith("text/") or ctype in ("application/javascript",):
                ctype += "; charset=utf-8"
            return self.send(200, open(full, "rb").read(), ctype)
        except Exception as e:  # noqa: BLE001
            return self.send(500, {"error": str(e), "trace": traceback.format_exc()})

    def do_PUT(self):
        why = self.refused(True)
        if why:
            return self.send(403, {"error": why})
        try:
            m = re.match(r"^/api/characters/([^/]+)$", self.path)
            if not m or not SAFE_ID.match(m.group(1)):
                return self.send(400, {"error": "bad id"})
            spec = self.body()
            if not isinstance(spec, dict):
                return self.send(400, {"error": "a character is a JSON object"})
            spec["id"] = m.group(1)
            for k in list(spec):
                if k.startswith("_"):
                    del spec[k]
            # Written beside, then swapped in: a crash mid-write never leaves half a spec.
            final = os.path.join(CHARS, spec["id"] + ".json")
            tmp = final + ".tmp"
            with open(tmp, "w", encoding="utf-8", newline="\n") as fh:
                json.dump(spec, fh, indent=2)
            os.replace(tmp, final)
            return self.send(200, dict({"ok": True, "id": spec["id"]}, **char_meta(spec)))
        except BadRequest as e:
            return self.send(400, {"error": str(e)})
        except Exception as e:  # noqa: BLE001
            return self.send(500, {"error": str(e)})

    def do_DELETE(self):
        why = self.refused(True)
        if why:
            return self.send(403, {"error": why})
        m = re.match(r"^/api/characters/([^/]+)$", self.path)
        if not m or not SAFE_ID.match(m.group(1)):
            return self.send(400, {"error": "bad id"})
        p = os.path.join(CHARS, m.group(1) + ".json")
        stamp = int(time.time())
        if os.path.isfile(p):
            # Moved aside, never deleted: the trash keeps every spec ever removed.
            trash = os.path.join(CHARS, ".trash")
            os.makedirs(trash, exist_ok=True)
            shutil.move(p, os.path.join(trash, "%s-%d.json" % (m.group(1), stamp)))
        out = os.path.join(generate.OUT_ROOT, m.group(1))
        if os.path.isdir(out):
            # Its generated output goes with it: a new character given the same id must not inherit
            # this one's report, quarantine and "generated" badge.
            trash = os.path.join(generate.OUT_ROOT, ".trash")
            os.makedirs(trash, exist_ok=True)
            shutil.move(out, os.path.join(trash, "%s-%d" % (m.group(1), stamp)))
        return self.send(200, {"ok": True})

    def do_POST(self):
        why = self.refused(True)
        if why:
            return self.send(403, {"error": why})
        try:
            fresh()
            path = urllib.parse.urlparse(self.path).path
            if path == "/api/validate":
                spec = self.body()
                errors, warnings = generate.validate(spec, db())
                return self.send(200, {"errors": errors, "warnings": warnings})
            m = re.match(r"^/api/generate/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                spec = json.load(open(os.path.join(CHARS, m.group(1) + ".json"), encoding="utf-8"))
                job = start_job("generate", spec["id"], lambda j: generate.generate(spec, db(), j.log))
                return self.send(200, job.view())
            m = re.match(r"^/api/build/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                job = start_job("build", m.group(1), lambda j: build_plugin(j, m.group(1)))
                return self.send(200, job.view())
            m = re.match(r"^/api/deploy/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                go = bool(self.body().get("go"))
                spec = json.load(open(os.path.join(CHARS, m.group(1) + ".json"), encoding="utf-8"))
                job = start_job("deploy" if go else "deploy-dry", spec["id"], lambda j: deploy.deploy(spec, go, j.log))
                return self.send(200, job.view())
            m = re.match(r"^/api/reveal/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                d = os.path.join(generate.OUT_ROOT, m.group(1))
                if not os.path.isdir(d):
                    return self.send(404, {"error": "not generated"})
                if hasattr(os, "startfile"):
                    os.startfile(d)  # the server is local, and this opens the folder on this machine
                return self.send(200, {"ok": True, "path": d})
            if path == "/api/fetch-articles":
                job = start_job("fetch-articles", "_articles", fetch_articles)
                return self.send(200, job.view())
            if path == "/api/export":
                # The finished mod as an SD-card-shaped folder (export.py), every character made first.
                body = self.body()
                ids = [i for i in body.get("ids") or [] if isinstance(i, str) and SAFE_ID.match(i)]
                if not ids:
                    return self.send(400, {"error": "pick at least one character"})
                name = body.get("name") if isinstance(body.get("name"), str) else None
                import export
                job = start_job("make mod", "_export", lambda j: export.make(ids, name, j.log))
                return self.send(200, job.view())
            if path == "/api/reveal-export":
                import export
                target = os.path.realpath(str(self.body().get("path") or ""))
                if not target.startswith(os.path.realpath(export.EXPORT_ROOT) + os.sep) or not os.path.exists(target):
                    return self.send(404, {"error": "no such export"})
                if hasattr(os, "startfile"):
                    os.startfile(target)  # the server is local: this opens the folder on this machine
                return self.send(200, {"ok": True, "path": target})
            m = re.match(r"^/api/fetch-vanilla/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                spec = json.load(open(os.path.join(CHARS, m.group(1) + ".json"), encoding="utf-8"))
                job = start_job("fetch", spec["id"], lambda j: fetch_vanilla(j, spec))
                return self.send(200, job.view())
            m = re.match(r"^/api/quarantine-clear/([^/]+)$", path)
            if m and SAFE_ID.match(m.group(1)):
                # Give every quarantined script another try at the next build.
                q = os.path.join(generate.OUT_ROOT, m.group(1), "quarantine.json")
                n = len(generate.load_quarantine(q))
                if os.path.isfile(q):
                    os.remove(q)
                return self.send(200, {"ok": True, "cleared": n})
            if path == "/api/rebuild-db":
                def rebuild(j):
                    j.log("rebuilding the Game Database from the move index, fighter_param and the skeletons")
                    # Built outside the lock (it takes minutes) and swapped in under it, so every
                    # other request keeps answering from the old database meanwhile.
                    data = gamedb.build()
                    blob = json.dumps(data).encode("utf-8")
                    with DB_LOCK:
                        DB["data"], DB["json"] = data, blob
                    return {"ok": True, "built": data["built"]}
                job = start_job("database", "gamedb", rebuild)
                return self.send(200, job.view())
            return self.send(404, {"error": "no such endpoint"})
        except Busy as e:
            return self.send(409, {"error": str(e)})
        except BadRequest as e:
            return self.send(400, {"error": str(e)})
        except Exception as e:  # noqa: BLE001
            return self.send(500, {"error": str(e), "trace": traceback.format_exc()})


class BadRequest(Exception):
    pass


def main():
    ap = argparse.ArgumentParser(description="The custom fighter builder's GUI.")
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--no-browser", action="store_true")
    args = ap.parse_args()
    db()
    srv = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    url = "http://127.0.0.1:%d/" % args.port
    print("  Fighter Builder at %s  (Ctrl+C to stop)" % url, flush=True)
    if not args.no_browser:
        threading.Timer(0.5, lambda: webbrowser.open(url)).start()
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
