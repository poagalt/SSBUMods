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

WEB = os.path.join(HERE, "web")
CHARS = os.path.join(ROOT, "work", "builder", "characters")
os.makedirs(CHARS, exist_ok=True)

DB = {"data": None, "json": None}
DB_LOCK = threading.Lock()
JOBS = {}
JOBS_LOCK = threading.Lock()


_MTIMES = {}


def fresh():
    """Reload the generator modules when their source changed, so an edit to generate.py takes
    effect on the next job without restarting the server."""
    import importlib
    global generate, deploy, catalog
    for mod in (catalog, generate, deploy):
        path = mod.__file__
        m = os.path.getmtime(path)
        if _MTIMES.get(path) not in (None, m):
            importlib.reload(mod)
        _MTIMES[path] = m
    generate = sys.modules["generate"]
    deploy = sys.modules["deploy"]
    catalog = sys.modules["catalog"]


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
        return {"id": self.id, "kind": self.kind, "target": self.target, "state": self.state,
                "lines": self.lines[since:], "next": len(self.lines), "result": self.result,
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
            job.state = "done" if (job.result or {}).get("ok", True) else "failed"
        except Exception as e:  # noqa: BLE001 -- a job's failure is reported, not raised
            job.log("ERROR: %s" % e)
            job.log(traceback.format_exc())
            job.state = "failed"
            job.result = {"ok": False, "errors": [str(e)]}
        job.ended = time.time()
    threading.Thread(target=run, daemon=True).start()
    return job


def run_streamed(job, cmd, cwd, env=None):
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env,
                         text=True, encoding="utf-8", errors="replace")
    ansi = re.compile(r"\x1b\[[0-9;]*m")
    for line in p.stdout:
        job.log(ansi.sub("", line.rstrip("\n")))
    return p.wait()


def cargo_exe():
    """cargo by full path: on Windows, Popen looks the program up on the PARENT's PATH, so the
    PATH build_env() hands the child does not help find cargo itself."""
    env = build_env()
    found = shutil.which("cargo", path=env["PATH"])
    if not found:
        raise RuntimeError("cargo is not installed (looked in ~/.cargo/bin and PATH)")
    return found


def build_env():
    env = dict(os.environ)
    home = os.path.expanduser("~")
    env["PATH"] = os.pathsep.join([os.path.join(home, ".cargo", "bin"), env.get("PATH", ""),
                                   os.path.join(home, "w64devkit", "bin")])
    return env


def fn_at_lines(moves_rs, lines):
    """The generated function each error line falls in."""
    text = open(moves_rs, encoding="utf-8").read().split("\n")
    owner, cur = {}, None
    for i, l in enumerate(text, 1):
        m = re.match(r'^unsafe extern "C" fn ([a-z0-9_]+)\(', l)
        if m:
            cur = m.group(1)
        elif l.startswith("pub fn install"):
            cur = None
        owner[i] = cur
    return sorted({owner.get(n) for n in lines if owner.get(n)})


def build_plugin(job, char_id, rounds=4):
    """cargo skyline build for a generated character.

    A SCRIPT THAT DOES NOT COMPILE IS QUARANTINED, NOT HAND-FIXED. The dumps are decompiler output,
    and some of it is not code (PLAN.md decision 16: never a stub that compiles). Each failing
    function is named from the compiler's own error lines, written to quarantine.json, and the
    character is generated again without it -- the host's own script then plays for that motion,
    and the report says so. Up to `rounds` passes."""
    plugin = os.path.join(generate.OUT_ROOT, char_id, "plugin")
    if not os.path.isfile(os.path.join(plugin, "Cargo.toml")):
        return {"ok": False, "errors": ["generate the character first"]}
    spec = json.load(open(os.path.join(CHARS, char_id + ".json"), encoding="utf-8"))
    qpath = os.path.join(generate.OUT_ROOT, char_id, "quarantine.json")
    quarantined = []
    for n in range(rounds):
        job.log("== build pass %d: cargo skyline build --release ==" % (n + 1))
        start = len(job.lines)
        rc = run_streamed(job, [cargo_exe(), "skyline", "build", "--release"], plugin, build_env())
        nro = os.path.join(plugin, "target", "aarch64-skyline-switch", "release", "libcustom_%s.nro" % spec["name_id"])
        if rc == 0 and os.path.isfile(nro):
            return {"ok": True, "nro": os.path.relpath(nro, ROOT).replace(os.sep, "/"), "bytes": os.path.getsize(nro),
                    "quarantined": quarantined, "passes": n + 1}
        lines = [int(m.group(1)) for l in job.lines[start:] for m in [re.search(r"src[\\/]moves\.rs:(\d+):\d+", l)] if m]
        bad = fn_at_lines(os.path.join(plugin, "src", "moves.rs"), lines)
        if not bad:
            return {"ok": False, "errors": ["the plugin did not compile (rc %d), and not in a ported script" % rc],
                    "quarantined": quarantined}
        old = set(json.load(open(qpath, encoding="utf-8"))) if os.path.isfile(qpath) else set()
        json.dump(sorted(old | set(bad)), open(qpath, "w", encoding="utf-8"), indent=1)
        quarantined += bad
        job.log("quarantined %d script(s) that do not compile: %s" % (len(bad), ", ".join(bad)))
        res = generate.generate(spec, db(), job.log)
        if not res.get("ok"):
            return res
    return {"ok": False, "errors": ["still not compiling after %d passes" % rounds], "quarantined": quarantined}


def spec_name_id(char_id):
    try:
        return json.load(open(os.path.join(CHARS, char_id + ".json"), encoding="utf-8"))["name_id"]
    except (OSError, ValueError, KeyError):
        return char_id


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
    return {"fighter": fighter, "slot": slot, "summary": m, "motions": scripts, "hitboxes": boxes,
            "effects": effects, "sounds": sounds, "source": source}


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
    stats = {}
    gen = os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "stats", "generated.rs")
    if os.path.isfile(gen):
        text = open(gen, encoding="utf-8").read().split("pub const RAT_MOTION")[0]
        for kind, val, name in re.findall(r"V::(\w)\(([^)]*)\), \"([a-z0-9_]+)\"", text):
            if kind == "F":
                stats[name] = float(val)
            elif kind == "I":
                stats[name] = int(val)
            elif kind == "B":
                stats[name] = val == "true"
    return {"id": "preset-ratofdoom", "name": "Rat of Doom (reference)", "name_id": "ratofdoomref", "host": "pikachu",
            "base": 130, "colours": 8, "moves": moves, "stats": stats, "color": "#c0392b", "tags": ["reference"],
            "notes": "Rat of Doom's move map (tools/moves.tsv) and stats (plugin/src/stats/generated.rs), as a spec. "
                     "The shipped Rat of Doom is hand-built; this is what the builder makes of the same choices."}


# ---- HTTP ----------------------------------------------------------------------------------------

def list_characters():
    out = []
    for f in sorted(os.listdir(CHARS)):
        if f.endswith(".json"):
            try:
                s = json.load(open(os.path.join(CHARS, f), encoding="utf-8"))
            except ValueError:
                continue
            rep = os.path.join(generate.OUT_ROOT, s.get("id", ""), "report.json")
            s["_generated"] = os.path.getmtime(rep) if os.path.isfile(rep) else None
            s["_saved"] = os.path.getmtime(os.path.join(CHARS, f))
            nro = os.path.join(generate.OUT_ROOT, s.get("id", ""), "plugin", "target", "aarch64-skyline-switch", "release",
                               "libcustom_%s.nro" % s.get("name_id", ""))
            s["_built"] = os.path.getmtime(nro) if os.path.isfile(nro) else None
            out.append(s)
    return out


SAFE_ID = re.compile(r"^[a-z0-9][a-z0-9_-]{0,40}$")


class Handler(BaseHTTPRequestHandler):
    server_version = "FighterBuilder/1.0"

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
        return json.loads(raw.decode("utf-8")) if raw else {}

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        path, q = url.path, urllib.parse.parse_qs(url.query)
        try:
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
                    for sub in ("mod", "plugin/src", "roster"):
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
                if not full.endswith((".rs", ".toml", ".json", ".row", ".txt", ".xmsbt")):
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
                nro = os.path.join(out, "plugin", "target", "aarch64-skyline-switch", "release", "libcustom_%s.nro" % spec["name_id"])
                row = os.path.join(out, "roster", spec["name_id"] + ".row")
                missing = [w for w, p in (("generated", os.path.join(mod, "config.json")), ("built", nro), ("generated", row)) if not os.path.isfile(p)]
                if missing:
                    return self.send(409, {"error": "the character is not %s yet" % missing[0]})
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
        try:
            m = re.match(r"^/api/characters/([^/]+)$", self.path)
            if not m or not SAFE_ID.match(m.group(1)):
                return self.send(400, {"error": "bad id"})
            spec = self.body()
            spec["id"] = m.group(1)
            for k in list(spec):
                if k.startswith("_"):
                    del spec[k]
            with open(os.path.join(CHARS, spec["id"] + ".json"), "w", encoding="utf-8", newline="\n") as fh:
                json.dump(spec, fh, indent=2)
            return self.send(200, {"ok": True, "id": spec["id"]})
        except Exception as e:  # noqa: BLE001
            return self.send(500, {"error": str(e)})

    def do_DELETE(self):
        m = re.match(r"^/api/characters/([^/]+)$", self.path)
        if not m or not SAFE_ID.match(m.group(1)):
            return self.send(400, {"error": "bad id"})
        p = os.path.join(CHARS, m.group(1) + ".json")
        if os.path.isfile(p):
            # Moved aside, never deleted: the trash keeps every spec ever removed.
            trash = os.path.join(CHARS, ".trash")
            os.makedirs(trash, exist_ok=True)
            shutil.move(p, os.path.join(trash, "%s-%d.json" % (m.group(1), int(time.time()))))
        return self.send(200, {"ok": True})

    def do_POST(self):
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
            if path == "/api/rebuild-db":
                def rebuild(j):
                    j.log("rebuilding the Game Database from the move index, fighter_param and the skeletons")
                    with DB_LOCK:
                        DB["data"] = gamedb.build()
                        DB["json"] = json.dumps(DB["data"]).encode("utf-8")
                    return {"ok": True, "built": DB["data"]["built"]}
                job = start_job("database", "gamedb", rebuild)
                return self.send(200, job.view())
            return self.send(404, {"error": "no such endpoint"})
        except Busy as e:
            return self.send(409, {"error": str(e)})
        except Exception as e:  # noqa: BLE001
            return self.send(500, {"error": str(e), "trace": traceback.format_exc()})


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
