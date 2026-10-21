"""A generated character onto the console's SD card, over FTP, the way the project's own tools do it.

THE RULES, each from a tool that paid for it:
  * one console, named in .console-host.local; no default (tools/console.sh)
  * the FTP server's shape is detected, not assumed: sys-ftpd (a login, the card at the root) or
    sphaira (anonymous, the card under /sdmc:) (tools/console.sh)
  * nothing on the card is deleted: an existing install is moved aside to /ultimate/disabled/
    first (the project's standing rule)
  * every upload is verified: file sizes by listing, the plugin by md5 read back
    (tools/deploy.sh, tools/george-slot.py)
  * a dry run prints the plan and changes nothing
  * only a tree generated from the spec as saved now, with a plugin built from that tree, ships
    (staleness(); the SD zip uses the same gate)
The password is read from .ftp-credentials.local, never printed, and handed to curl on stdin, not
on its command line, where any process listing would show it.
"""
import hashlib
import json
import os
import re
import subprocess
import time
import urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUT_ROOT = os.path.join(ROOT, "work", "builder", "out")
PLUGINS = "/atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
ROSTER_DIR = "/ultimate/rat-roster"
PORT = 5000


def console_info():
    hp = os.path.join(ROOT, ".console-host.local")
    host = open(hp).read().strip() if os.path.isfile(hp) else None
    return {"host": host, "credentials": os.path.isfile(os.path.join(ROOT, ".ftp-credentials.local")),
            "plugins": PLUGINS, "roster": ROSTER_DIR}


class Card:
    def __init__(self, log):
        info = console_info()
        if not info["host"]:
            raise RuntimeError("no console set: write its address to .console-host.local")
        self.host, self.log = info["host"], log
        pw_path = os.path.join(ROOT, ".ftp-credentials.local")
        self._pw = open(pw_path).read().strip() if os.path.isfile(pw_path) else ""
        self.user, self.root = self._profile()

    def _curl(self, args, user=None, timeout=300):
        u = user or self.user
        auth = "%s:%s" % (u, self._pw if u != "anonymous" else "")
        # curl's config syntax: a quoted value with \\ and \" escaped.
        conf = 'user = "%s"\n' % auth.replace("\\", "\\\\").replace('"', '\\"')
        return subprocess.run(["curl", "-s", "--max-time", str(timeout), "-K", "-"] + args, input=conf.encode("utf-8"),
                              capture_output=True)

    def _profile(self):
        for user in (("poaga", "anonymous") if self._pw else ("anonymous",)):
            r = self._curl(["-l", "--connect-timeout", "4", "ftp://%s:%d/" % (self.host, PORT)], user=user, timeout=8)
            if r.returncode == 0 and r.stdout.strip():
                names = r.stdout.decode("utf-8", "replace").replace("\r", "").split("\n")
                return user, "/sdmc:" if "sdmc:" in names else ""
        raise RuntimeError("FTP unreachable on %s:%d -- is the FTP server running?" % (self.host, PORT))

    def url(self, path):
        return "ftp://%s:%d%s" % (self.host, PORT, urllib.parse.quote(self.root + path))

    def listing(self, path, missing_ok=True):
        """(size, relative path) of every file under path; [] if the directory is absent."""
        r = self._curl([self.url(path.rstrip("/") + "/")])
        if r.returncode != 0:
            if missing_ok and r.returncode in (9, 78):
                return []
            raise RuntimeError("could not list %s (curl rc %d)" % (path, r.returncode))
        out = []
        for line in r.stdout.decode("utf-8", "replace").splitlines():
            f = line.split(None, 8)
            if len(f) < 9 or f[8] in (".", ".."):
                continue
            if f[0].startswith("d"):
                out += [(sz, f[8] + "/" + rel) for sz, rel in self.listing(path.rstrip("/") + "/" + f[8])]
            else:
                out.append((int(f[4]), f[8]))
        return out

    def mkdirs(self, path):
        parts = path.strip("/").split("/")
        for i in range(1, len(parts) + 1):
            self._curl([self.url("/"), "-Q", "MKD %s/%s" % (self.root, "/".join(parts[:i])), "-o", os.devnull])

    def rename(self, src, dst):
        self.mkdirs(os.path.dirname(dst))
        r = self._curl([self.url("/"), "-Q", "RNFR %s%s" % (self.root, src), "-Q", "RNTO %s%s" % (self.root, dst), "-o", os.devnull])
        return r.returncode == 0

    def names(self, path):
        """The entries of a directory (NLST), [] if it is absent."""
        r = self._curl(["-l", self.url(path.rstrip("/") + "/")], timeout=20)
        if r.returncode != 0:
            return []
        return [x.rsplit("/", 1)[-1] for x in r.stdout.decode("utf-8", "replace").replace("\r", "").split("\n") if x.strip()]

    def skins_over(self, host):
        """Mod folders on the card that ship the host's own body model."""
        out = []
        for m in self.names("/ultimate/mods"):
            if self.names("/ultimate/mods/%s/fighter/%s/model/body" % (m, host)):
                out.append(m)
        return out

    def put(self, local, remote):
        r = self._curl(["--ftp-create-dirs", "-T", local, self.url(remote)])
        return r.returncode == 0

    def get(self, remote, local):
        r = self._curl([self.url(remote), "-o", local])
        return r.returncode == 0 and os.path.isfile(local)


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def safe_folder(name):
    return re.sub(r"[^A-Za-z0-9 ._()&'-]+", "", name).strip() or "Custom fighter"


def staleness(spec):
    """Why this character's generated tree and plugin cannot ship as they are, or None.

    The plugin's scripts are named for the motion list it was generated with, and the tree is what
    the spec said when it was generated: shipping either out of step points motions at scripts
    that are not there, or sends a character the user has since changed."""
    import generate
    out = os.path.join(OUT_ROOT, spec.get("id", ""))
    report = os.path.join(out, "report.json")
    if not os.path.isfile(report):
        return "generate the character first"
    try:
        made_from = json.load(open(report, encoding="utf-8")).get("spec_digest")
    except ValueError:
        return "the last generation's report is unreadable: generate again"
    if made_from != generate.spec_digest(spec):
        return "the character changed since it was generated: generate again"
    for p in (os.path.join(out, "mod", "config.json"), os.path.join(out, "roster", "%s.row" % spec.get("name_id"))):
        if not os.path.isfile(p):
            return "the generated tree is incomplete (%s is missing): generate again" % os.path.basename(p)
    nro = generate.nro_path(spec)
    if not os.path.isfile(nro):
        return "build the plugin first"
    if os.path.getmtime(nro) < os.path.getmtime(report) - 1:
        return "the plugin is older than the last generation: build it again first"
    return None


def deploy(spec, go, log):
    out = os.path.join(OUT_ROOT, spec["id"])
    mod = os.path.join(out, "mod")
    roster = os.path.join(out, "roster", spec["name_id"] + ".row")
    import generate
    nro = generate.nro_path(spec)
    stale = staleness(spec)
    if stale:
        return {"ok": False, "errors": [stale]}
    target = "/ultimate/mods/" + safe_folder(spec["name"])
    # Where this character went last time: a rename changes the folder, and the old one, still
    # declaring the same costume slots, must not stay active beside the new.
    record = os.path.join(out, "deployed.json")
    try:
        before = json.load(open(record, encoding="utf-8"))
    except (OSError, ValueError):
        before = {}
    plugin_path = PLUGINS + "/libcustom_%s.nro" % spec["name_id"]
    roster_path = ROSTER_DIR + "/" + spec["name_id"] + ".row"
    local = []
    for b, _d, names in os.walk(mod):
        for f in names:
            local.append(os.path.relpath(os.path.join(b, f), mod).replace(os.sep, "/"))
    log("plan:")
    log("  1. if %s exists, move it to /ultimate/disabled/builder-%s-<time>/ (nothing is deleted)" % (target, spec["id"]))
    log("  2. upload %d file(s) to %s, and verify their sizes" % (len(local), target))
    log("  3. upload libcustom_%s.nro (%d bytes) to the skyline plugins folder, and verify its md5" % (spec["name_id"], os.path.getsize(nro)))
    log("  4. upload the roster row to %s for the roster owner (Rat of Doom's plugin) to read at boot;"
        " an earlier row there is moved aside first" % roster_path)
    try:
        card = Card(log)
    except RuntimeError as e:
        # The console being off is the expected failure, not a crash: said plainly, no traceback
        # (the job logs the returned error).
        return {"ok": False, "errors": [str(e)]}
    log("console %s, FTP as %s%s" % (card.host, card.user, ", card under /sdmc:" if card.root else ""))
    existing = card.listing(target)
    if existing:
        # ONLY OUR OWN FOLDER IS EVER MOVED ASIDE. A mod that merely shares the name -- a character
        # called George next to the real George slot -- is someone else's, and is left alone.
        probe = os.path.join(out, "work", "info.readback")
        ours = card.get(target + "/info.toml", probe) and \
            ('builder_id = "%s"' % spec["name_id"]) in open(probe, encoding="utf-8", errors="replace").read()
        if not ours:
            log("%s is on the card and is not this character's: nothing changed" % target)
            return {"ok": False, "errors": ["%s already exists on the card and is not this character's (its info.toml "
                                            "has no builder_id \"%s\"): rename the character, or move that folder yourself"
                                            % (target, spec["name_id"])]}
    # A SHARED BODY TAKES WHATEVER A SKIN DID TO THE HOST: said before anything moves.
    shipped_body = os.path.isdir(os.path.join(mod, "fighter", spec["host"], "model", "body", "c%d" % int(spec["base"])))
    if not shipped_body:
        skins = card.skins_over(spec["host"])
        if skins:
            log("  WARNING: the body is shared from %s's own costumes, and %s replace(s) them on the card: the "
                "added costumes can draw broken. Fetch the host's files (Build tab, Smash running), generate and build "
                "again to ship the body." % (spec["host"], ", ".join(skins)))
    old_plugin = [rel for _s, rel in card.listing(PLUGINS) if rel == "libcustom_%s.nro" % spec["name_id"]]
    old_row = [rel for _s, rel in card.listing(ROSTER_DIR) if rel == spec["name_id"] + ".row"]
    renamed = None
    prev = before.get("folder")
    if prev and prev != target and before.get("console") == card.host and card.listing(prev):
        probe = os.path.join(out, "work", "info-prev.readback")
        if card.get(prev + "/info.toml", probe) and \
                ('builder_id = "%s"' % spec["name_id"]) in open(probe, encoding="utf-8", errors="replace").read():
            renamed = prev
    if existing:
        log("  %s holds %d file(s) now: it will be moved aside" % (target, len(existing)))
    if renamed:
        log("  %s is this character's under its old name: it will be moved aside" % renamed)
    if old_plugin:
        log("  an earlier libcustom_%s.nro is on the card: it will be moved aside" % spec["name_id"])
    if old_row:
        log("  an earlier %s.row is on the card: it will be moved aside" % spec["name_id"])
    if not go:
        log("(dry run: nothing changed; deploy for real to apply)")
        return {"ok": True, "dry": True, "files": len(local), "target": target}
    stamp = time.strftime("%Y%m%d-%H%M%S")
    parked = "/ultimate/disabled/builder-%s-%s" % (spec["id"], stamp)
    if existing:
        if not card.rename(target, parked + "/mod") or card.listing(target):
            return {"ok": False, "errors": ["could not move the earlier install aside; nothing uploaded"]}
        log("moved the earlier install to %s/mod" % parked)
    if renamed:
        if not card.rename(renamed, parked + "/mod-old-name") or card.listing(renamed):
            return {"ok": False, "errors": ["could not move %s aside; nothing uploaded" % renamed]}
        log("moved %s to %s/mod-old-name" % (renamed, parked))
    if old_plugin:
        if not card.rename(plugin_path, parked + "/libcustom_%s.nro" % spec["name_id"]):
            return {"ok": False, "errors": ["could not move the earlier plugin aside; nothing uploaded"]}
    if old_row:
        if not card.rename(roster_path, parked + "/%s.row" % spec["name_id"]):
            return {"ok": False, "errors": ["could not move the earlier roster row aside; nothing uploaded"]}
    for i, rel in enumerate(sorted(local), 1):
        if not card.put(os.path.join(mod, rel), target + "/" + rel):
            return {"ok": False, "errors": ["upload of %s failed" % rel]}
        if i % 10 == 0 or i == len(local):
            log("  uploaded %d/%d" % (i, len(local)))
    remote = dict((p, s) for s, p in card.listing(target))
    bad = [rel for rel in local if remote.get(rel) != os.path.getsize(os.path.join(mod, rel))]
    if bad:
        return {"ok": False, "errors": ["%d file(s) wrong on the card after upload, e.g. %s" % (len(bad), bad[:3])]}
    log("verified %d file(s) by size" % len(local))
    if not card.put(nro, plugin_path):
        return {"ok": False, "errors": ["the plugin did not upload"]}
    back = os.path.join(out, "work", "nro.readback")
    if not card.get(plugin_path, back) or md5(back) != md5(nro):
        return {"ok": False, "errors": ["the plugin did not arrive intact"]}
    log("plugin verified, md5 %s" % md5(nro)[:8])
    card.mkdirs(ROSTER_DIR)
    if not card.put(roster, roster_path):
        return {"ok": False, "errors": ["the roster row did not upload"]}
    log("roster row uploaded: %s" % roster_path)
    json.dump({"folder": target, "console": card.host, "when": stamp}, open(record, "w", encoding="utf-8"))
    log("done. Restart Smash: ARCropolis reads config.json and the roster owner reads its rows at boot.")
    return {"ok": True, "dry": False, "files": len(local), "target": target,
            "parked": parked if (existing or old_plugin or old_row or renamed) else None}


def main():
    """python -I mod-builder/app/deploy.py <character id>... [--go]: what the Build tab's deploy does,
    from the command line. Without --go, the plan only."""
    import argparse
    ap = argparse.ArgumentParser(description="Deploy generated characters to the console.")
    ap.add_argument("ids", nargs="+")
    ap.add_argument("--go", action="store_true")
    a = ap.parse_args()
    bad = 0
    for cid in a.ids:
        path = os.path.join(ROOT, "work", "builder", "characters", "%s.json" % cid)
        if not os.path.isfile(path):
            print("%s: no such character" % cid)
            bad += 1
            continue
        spec = json.load(open(path, encoding="utf-8"))
        print("== %s (%s)" % (spec["name"], cid))
        r = deploy(spec, a.go, print)
        print("   ->", "ok" if r.get("ok") else "FAILED: %s" % "; ".join(r.get("errors") or []))
        bad += 0 if r.get("ok") else 1
    return 1 if bad else 0


if __name__ == "__main__":
    import sys
    sys.path.insert(0, HERE)  # generate.py, beside this file (python -I leaves the script's directory out)
    sys.exit(main())
