#!/usr/bin/env python3
"""George's own roster slot: the George mod rebuilt as a row of its own on Diddy Kong's c120-c127.

    python -I tools/george-slot.py pull                 the original mod's files, card -> work/george/card
    python -I tools/george-slot.py assemble             -> work/george/ship, with its config.json
    python -I tools/george-slot.py deploy [--go]        card: move the original aside, upload the new
    python -I tools/george-slot.py update [--go]        card: re-upload what changed in an installed one

WHY (the user's call, 2026-10-20: "make the george mod its own slot"). "George over diddy kong
(GAMEPLAY)" (GameBanana, Lily Lambda and TCNick3, v3.0) replaced all eight of Diddy Kong's own
costumes with eight identical copies of George, and its plugin.nro installed his moveset on every
Diddy. Now Diddy Kong is vanilla, and George is a row of his own:

  the row        plugin/src/charaslot (GEORGE in mod.rs), beside Rat of Doom's. The CSS patches and
                 colour hooks that make an added row work can have one owner only.
  the moveset    libgeorge_moveset.nro, rebuilt from github.com/LilyLavender/ssbuGeorgeMoveset at its
                 v3.0 commit with every agent gated to GEORGE_COSTUMES (work/george/src; the patch
                 is tools/george/costumes.patch; rebuild = clone at 502050e, apply it, copy
                 pikachu-moveset/plugin/Cargo.lock in so the pins match, `cargo skyline build
                 --release`). The original plugin.nro moves aside.
  the files      one physical copy of George at c120, shared to c121-c127 by config.json, as Rat of
                 Doom's eight colours share c120 (tools/gen-config.py writes both).

THE SOUND BANKS ARE ONE PER COLOUR, AND EACH IS WHOLE. George ships only the .nus3audio of Diddy's
c00-c07 voice banks and of the c00 SE bank; the .nus3bank and .tonelabel were vanilla's. A bank a
mod ADDS gets a fresh bank ID from ARCropolis, but a shared one keeps its source's, and George's
voice is not Diddy's: George next to a vanilla Diddy would be two different banks claiming one ID.
So every colour ships all three files, the bank and label being vanilla Diddy's c00 (pulled with
`bash tools/arc-fetch.sh tools/arc-pull/paths-george.txt work/george/arc` while Smash runs). The
cheer bank is not shipped: George never changed it, so a shared copy is the same sound.

HIS STATS ARE HIS ALONE (2026-10-20). His fighter_param.prcx (Bowser's weight, Zero Suit Samus's
movement) patched the row every Diddy Kong reads. It is no longer shipped: tools/gen-stats.py reads
it from work/george/card, and the plugin writes those values into a George's own copy of the
table (plugin/src/stats). His vl.prc is not shipped either; it is byte-for-byte Diddy's own.

Move aside, never delete: the original folder goes to /ultimate/disabled/george-v3.0-original/ and
its plugin.nro to /ultimate/disabled/plugins-george-v3.0/. Undo = rename both back.
"""
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import urllib.parse

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = os.path.join(ROOT, "work", "george")
CARD = os.path.join(WORK, "card")
SHIP = os.path.join(WORK, "ship")
ARC = os.path.join(WORK, "arc")
NRO = os.path.join(WORK, "src", "target", "aarch64-skyline-switch", "release", "libgeorge_moveset.nro")

ORIGINAL = "/ultimate/mods/George over diddy kong (GAMEPLAY)"
PARKED = "/ultimate/disabled/george-v3.0-original/George over diddy kong (GAMEPLAY)"
TARGET = "/ultimate/mods/George"
PLUGINS = "/atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
PLUGIN_PARKED = "/ultimate/disabled/plugins-george-v3.0"
# Files an installed George no longer ships go here, under their own paths (`update`).
STALE_PARKED = "/ultimate/disabled/george-retired"

COLOURS = ["c%d" % c for c in range(120, 128)]
FIRST = COLOURS[0]
# The original's own copies are c00-c07. c00's is the one carried; the voice banks come one per
# colour, c0K -> c12K, as the original shipped them.
BODY_DIRS = ["fighter/diddy/model/body", "fighter/diddy/model/gun", "fighter/diddy/motion/body"]
KEEP = [
    "info.toml", "preview.webp", "README.txt",
    "fighter/common/param/fighter_param.prcx", "fighter/diddy/param/vl.prc",
    "sound/bank/fighter/se_diddy_c00.nus3audio",
] + ["sound/bank/fighter_voice/vc_diddy_c%02d.nus3audio" % k for k in range(8)]

LABELS = [
    ("nam_chr0_00_george", "George"),
    ("nam_chr1_00_george", "George"),
    ("nam_chr3_00_george", "George"),
    ("nam_chr2_00_george", "GEORGE"),
    ("nam_stage_name_00_george", "George"),
]


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def ftp():
    host = open(os.path.join(ROOT, ".console-host.local")).read().strip()
    password = open(os.path.join(ROOT, ".ftp-credentials.local")).read().strip()

    def curl(args):
        return subprocess.run(["curl", "-s", "--max-time", "300", "-u", "poaga:" + password] + args,
                              capture_output=True)

    def url(path):
        return "ftp://%s:5000%s" % (host, urllib.parse.quote(path))
    return curl, url


def listing(curl, url, path, missing_ok=False):
    """(size, relative path) for every file under `path` on the card.

    A FAILED LISTING IS NOT AN EMPTY ONE. The first dry run of `deploy` listed the original folder
    as empty because FTP was down while Smash ran, and `--go` would then have skipped moving it
    aside and uploaded George beside it. So an unreachable card stops the script; `missing_ok`
    only allows a folder the server reports as absent (curl 9, access denied; 78, not found)."""
    out = []
    r = curl([url(path.rstrip("/") + "/")])
    if r.returncode != 0:
        if missing_ok and r.returncode in (9, 78):
            return []
        die("could not list %s on the card (curl rc %d) -- is FTP up?" % (path, r.returncode))
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        f = line.split(None, 8)
        if len(f) < 9:
            continue
        child = path.rstrip("/") + "/" + f[8]
        if f[0].startswith("d"):
            out += [(s, f[8] + "/" + rel) for s, rel in listing(curl, url, child)]
        else:
            out.append((int(f[4]), f[8]))
    return out


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def signature(path):
    """size:sha1 of a local file, the form tools/deploy.sh's manifests use."""
    return "%d:%s" % (os.path.getsize(path), hashlib.sha1(open(path, "rb").read()).hexdigest())


def manifest_path():
    """One manifest per console, as tools/deploy.sh keeps (a shared one left console #2 a month
    stale): what was VERIFIED on that card, by local signature."""
    host = open(os.path.join(ROOT, ".console-host.local")).read().strip()
    return os.path.join(WORK, ".card-manifest-%s" % host.replace(":", "_"))


def load_manifest():
    out = {}
    try:
        for line in open(manifest_path(), encoding="utf-8"):
            sig, _, rel = line.rstrip("\n").partition("\t")
            if rel:
                out[rel] = sig
    except OSError:
        pass
    return out


def save_manifest(entries):
    with open(manifest_path(), "w", encoding="utf-8", newline="\n") as fh:
        for rel in sorted(entries):
            fh.write("%s\t%s\n" % (entries[rel], rel))


def send_plugin(curl, url):
    """libgeorge_moveset.nro onto the card, verified by md5 read back. Returns True if it was sent."""
    tmp = os.path.join(tempfile.mkdtemp(), "nro")
    curl([url(PLUGINS + "/libgeorge_moveset.nro"), "-o", tmp])
    if os.path.isfile(tmp) and md5(tmp) == md5(NRO):
        print("  libgeorge_moveset.nro on the card is the build (md5 %s)" % md5(NRO)[:8])
        return False
    r = curl(["-T", NRO, url(PLUGINS + "/libgeorge_moveset.nro")])
    back = os.path.join(tempfile.mkdtemp(), "nro")
    curl([url(PLUGINS + "/libgeorge_moveset.nro"), "-o", back])
    if r.returncode != 0 or not os.path.isfile(back) or md5(back) != md5(NRO):
        die("libgeorge_moveset.nro did not arrive intact")
    print("  libgeorge_moveset.nro uploaded and verified, md5 %s" % md5(NRO)[:8])
    return True


def pull():
    curl, url = ftp()
    files = listing(curl, url, ORIGINAL)
    if not files:
        die("nothing at %s on the card" % ORIGINAL)
    wanted = [(s, p) for s, p in files
              if p in KEEP or any(p.startswith(d + "/c00/") for d in BODY_DIRS)]
    print("  pulling %d of the original's %d file(s) into work/george/card" % (len(wanted), len(files)))
    for size, rel in wanted:
        dst = os.path.join(CARD, rel)
        if os.path.isfile(dst) and os.path.getsize(dst) == size:
            continue
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        r = curl([url(ORIGINAL + "/" + rel), "-o", dst])
        if r.returncode != 0 or os.path.getsize(dst) != size:
            die("%s came back wrong (curl rc %d)" % (rel, r.returncode))
    print("  done")


def motion_list_bin(yml, out):
    """George's motion_list.yml as the motion_list.bin it stands for.

    HIS MOTION LIST SHIPS AS A .bin (2026-10-21: "George's up b and monado art don't appear to
    work, and instead freeze the character"). A motion_list.yml REPLACES the list at its own path,
    and only from a real file there: ARCropolis's motion list handler (src/modfs/handlers/
    motionlist.rs) is reached by the files a mod holds, never by a config share. The original put
    one in each of c00-c07. The slot shipped it in c120 and shared it to c121-c127, so those
    colours ran Diddy Kong's own list: no special_hi, special_hi_open, special_hi_close or
    special_n_loop for his specials to change to, and Diddy's frame data on 19 of his normals and
    throws. As a .bin it is shared like any other file, and every colour reads the same list."""
    with tempfile.TemporaryDirectory() as tmp:
        js = os.path.join(tmp, "motion_list.json")
        for cmd in ([sys.executable, "-I", os.path.join(ROOT, "tools", "george", "mlyaml.py"), yml, js],
                    [os.path.join(ROOT, "tools", "motion-patch", "target", "release", "mlfromjson.exe"), js, out]):
            if subprocess.run(cmd).returncode != 0:
                die("could not write %s from %s" % (out, yml))


def costume_lists():
    """George's costumes, from the two places that name them, which must agree (review, 2026-10-21).
    charaslot/mod.rs drives his row, his stats and config.json; his own plugin's lib.rs (written by
    tools/george/costumes.patch) gates his moveset. Moving one without the other leaves George's row
    playing vanilla Diddy Kong."""
    import re
    lists = {}
    for name, path, pat in (
        ("charaslot/mod.rs", os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "charaslot", "mod.rs"),
         r"pub const GEORGE_COSTUMES: &\[usize\] = &\[([0-9, ]+)\];"),
        ("costumes.patch", os.path.join(ROOT, "tools", "george", "costumes.patch"),
         r"pub const GEORGE_COSTUMES: \[usize; \d+\] = \[([0-9, ]+)\];"),
        ("work/george/src lib.rs", os.path.join(WORK, "src", "src", "lib.rs"),
         r"pub const GEORGE_COSTUMES: \[usize; \d+\] = \[([0-9, ]+)\];"),
    ):
        if not os.path.isfile(path):
            continue
        m = re.search(pat, open(path, encoding="utf-8").read())
        if not m:
            die("no GEORGE_COSTUMES list in %s" % name)
        lists[name] = [int(x) for x in m.group(1).split(",") if x.strip()]
    if len(set(map(tuple, lists.values()))) > 1:
        die("George's costume lists disagree: %s" % "; ".join("%s %s" % kv for kv in lists.items()))
    return lists


def assemble():
    costume_lists()
    for rel in KEEP:
        if not os.path.isfile(os.path.join(CARD, rel)):
            die("work/george/card/%s is missing -- run `pull` first" % rel)
    banks = {kind: [os.path.join(ARC, "sound", "bank", folder, "%s_diddy_c00.%s" % (kind, ext))
                    for ext in ("nus3bank", "tonelabel")]
             for kind, folder in (("se", "fighter"), ("vc", "fighter_voice"))}
    for paths in banks.values():
        for p in paths:
            if not os.path.isfile(p):
                die("%s is missing -- pull vanilla Diddy's banks while Smash runs: "
                    "bash tools/arc-fetch.sh tools/arc-pull/paths-george.txt work/george/arc" % p)
    if os.path.isdir(SHIP):
        shutil.rmtree(SHIP)
    n = 0
    for d in BODY_DIRS:
        src = os.path.join(CARD, d, "c00")
        for f in sorted(os.listdir(src)):
            dst = os.path.join(SHIP, d, FIRST, f)
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if f == "motion_list.yml":
                motion_list_bin(os.path.join(src, f), os.path.join(os.path.dirname(dst), "motion_list.bin"))
            else:
                shutil.copyfile(os.path.join(src, f), dst)
            n += 1
    for rel in ("info.toml", "preview.webp", "README.txt"):
        dst = os.path.join(SHIP, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copyfile(os.path.join(CARD, rel), dst)
    for k, colour in enumerate(COLOURS):
        voice = os.path.join(SHIP, "sound", "bank", "fighter_voice")
        se = os.path.join(SHIP, "sound", "bank", "fighter")
        os.makedirs(voice, exist_ok=True)
        os.makedirs(se, exist_ok=True)
        shutil.copyfile(os.path.join(CARD, "sound/bank/fighter_voice/vc_diddy_c%02d.nus3audio" % k),
                        os.path.join(voice, "vc_diddy_%s.nus3audio" % colour))
        shutil.copyfile(os.path.join(CARD, "sound/bank/fighter/se_diddy_c00.nus3audio"),
                        os.path.join(se, "se_diddy_%s.nus3audio" % colour))
        for kind, folder in (("vc", voice), ("se", se)):
            for p in banks[kind]:
                shutil.copyfile(p, os.path.join(folder, "%s_diddy_%s.%s" % (kind, colour, p.rsplit(".", 1)[1])))
    xmsbt = '<?xml version="1.0" encoding="utf-16"?>\n<xmsbt>\n' + "".join(
        '\t<entry label="%s">\n\t\t<text>%s</text>\n\t</entry>\n' % (label, text) for label, text in LABELS
    ) + "</xmsbt>\n"
    os.makedirs(os.path.join(SHIP, "ui", "message"), exist_ok=True)
    with open(os.path.join(SHIP, "ui", "message", "msg_name.xmsbt"), "wb") as fh:
        fh.write(b"\xff\xfe" + xmsbt.encode("utf-16-le"))
    files = []
    for base, _dirs, names in os.walk(SHIP):
        for f in names:
            files.append(os.path.relpath(os.path.join(base, f), SHIP).replace(os.sep, "/"))
    lst = os.path.join(WORK, "ship.txt")
    with open(lst, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("".join(p + "\n" for p in sorted(files)))
    r = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "gen-config.py"),
                        "--fighter", "diddy", "--costumes", "GEORGE_COSTUMES", "--name", "george",
                        "--listing", lst, "--out", os.path.join(SHIP, "config.json")])
    if r.returncode != 0:
        die("gen-config.py failed")
    print("  assembled work/george/ship: %d body file(s) at %s, %d colour(s) of voice and SE banks, %d file(s) in all"
          % (n, FIRST, len(COLOURS), len(files) + 1))


def deploy(go):
    if not os.path.isfile(os.path.join(SHIP, "config.json")):
        die("no work/george/ship/config.json -- run `assemble` first")
    if not os.path.isfile(NRO):
        die("no rebuilt plugin at %s" % NRO)
    curl, url = ftp()
    now = listing(curl, url, ORIGINAL, missing_ok=True)
    parked = listing(curl, url, PARKED, missing_ok=True)
    if not now and not parked:
        die("the original is neither at %s nor parked at %s" % (ORIGINAL, PARKED))
    if now and parked:
        die("the original is both at %s and parked at %s -- sort that out by hand first" % (ORIGINAL, PARKED))
    if listing(curl, url, TARGET, missing_ok=True):
        die("%s already exists on the card -- move it aside by hand first" % TARGET)
    if now:
        print("  1. RENAME %s\n        -> %s   (%d file(s))" % (ORIGINAL, PARKED, len(now)))
    else:
        print("  1. the original is already parked at %s (%d file(s))" % (PARKED, len(parked)))
    print("  2. upload work/george/ship -> %s" % TARGET)
    print("  3. RENAME %s/plugin.nro -> %s/plugin.nro; upload libgeorge_moveset.nro" % (PLUGINS, PLUGIN_PARKED))
    if not go:
        print("  (dry run; pass --go)")
        return

    def mkdirs(path):
        parts = path.strip("/").split("/")
        for i in range(1, len(parts) + 1):
            curl([url("/"), "-Q", "MKD /" + "/".join(parts[:i]), "-o", os.devnull])

    if now:
        mkdirs(os.path.dirname(PARKED))
        r = curl([url("/"), "-Q", "RNFR " + ORIGINAL, "-Q", "RNTO " + PARKED, "-o", os.devnull])
        if r.returncode != 0:
            die("could not move the original aside (curl rc %d); nothing else done" % r.returncode)
    local = []
    for base, _dirs, names in os.walk(SHIP):
        for f in names:
            local.append(os.path.relpath(os.path.join(base, f), SHIP).replace(os.sep, "/"))
    for rel in sorted(local):
        r = curl(["--ftp-create-dirs", "-T", os.path.join(SHIP, rel), url(TARGET + "/" + rel)])
        if r.returncode != 0:
            die("upload of %s failed (curl rc %d)" % (rel, r.returncode))
    card = dict((p, s) for s, p in listing(curl, url, TARGET))
    bad = [rel for rel in local if card.get(rel) != os.path.getsize(os.path.join(SHIP, rel))]
    if bad:
        die("%d file(s) wrong on the card after upload, e.g. %s" % (len(bad), bad[:3]))
    print("  uploaded and verified %d file(s) to %s" % (len(local), TARGET))
    save_manifest({rel: signature(os.path.join(SHIP, rel)) for rel in local})
    # THE ORIGINAL PLUGIN MUST BE GONE, not merely asked to go (review, 2026-10-21): it is the
    # ungated one, so left beside the new plugin it puts George's moveset on every Diddy again.
    mkdirs(PLUGIN_PARKED)
    plugins = [rel for _s, rel in listing(curl, url, PLUGINS)]
    if "plugin.nro" in plugins:
        r = curl([url("/"), "-Q", "RNFR " + PLUGINS + "/plugin.nro", "-Q", "RNTO " + PLUGIN_PARKED + "/plugin.nro", "-o", os.devnull])
        if r.returncode != 0 or "plugin.nro" in [rel for _s, rel in listing(curl, url, PLUGINS)]:
            die("could not move the original plugin.nro aside (curl rc %d); George's files are up, "
                "his plugin is not -- move %s/plugin.nro by hand, then run `update --go`" % (r.returncode, PLUGINS))
    send_plugin(curl, url)
    print("  the original plugin.nro is in %s" % PLUGIN_PARKED)


def update(go):
    """An installed George, brought up to work/george/ship and the rebuilt plugin.

    WHAT IS SENT (review, 2026-10-21): every file the card lacks or holds at a different size, every
    file whose local size:sha1 differs from what this console's manifest says was verified there --
    a same-size change (a motion list's cancel frames, a re-encoded texture) used to be skipped --
    config.json always, and libgeorge_moveset.nro whenever the card's copy is not the build."""
    if not os.path.isfile(os.path.join(SHIP, "config.json")):
        die("no work/george/ship/config.json -- run `assemble` first")
    curl, url = ftp()
    card = dict((p, s) for s, p in listing(curl, url, TARGET))
    if not card:
        die("no George installed at %s -- use `deploy`" % TARGET)
    local = []
    for base, _dirs, names in os.walk(SHIP):
        for f in names:
            local.append(os.path.relpath(os.path.join(base, f), SHIP).replace(os.sep, "/"))
    verified = load_manifest()
    sigs = {rel: signature(os.path.join(SHIP, rel)) for rel in local}
    send = sorted(rel for rel in local
                  if rel == "config.json"
                  or card.get(rel) != os.path.getsize(os.path.join(SHIP, rel))
                  or verified.get(rel) != sigs[rel])
    if not verified:
        print("  no manifest for this console yet (%s): every file is sent once" % os.path.basename(manifest_path()))
    stale = sorted(rel for rel in card if rel not in local)
    print("  %d of %d file(s) to upload: %s" % (len(send), len(local), ", ".join(send[:6]) + (" ..." if len(send) > 6 else "")))
    for rel in stale:
        print("  RETIRE %s -> %s/%s" % (rel, STALE_PARKED, rel))
    if not go:
        print("  (dry run; pass --go)")
        return
    for rel in stale:
        parts = (STALE_PARKED + "/" + os.path.dirname(rel)).strip("/").split("/")
        for i in range(1, len(parts) + 1):
            curl([url("/"), "-Q", "MKD /" + "/".join(parts[:i]), "-o", os.devnull])
        r = curl([url("/"), "-Q", "RNFR " + TARGET + "/" + rel, "-Q", "RNTO " + STALE_PARKED + "/" + rel, "-o", os.devnull])
        if r.returncode != 0:
            die("could not move %s aside (curl rc %d)" % (rel, r.returncode))
    for rel in send:
        r = curl(["--ftp-create-dirs", "-T", os.path.join(SHIP, rel), url(TARGET + "/" + rel)])
        if r.returncode != 0:
            die("upload of %s failed (curl rc %d)" % (rel, r.returncode))
    card = dict((p, s) for s, p in listing(curl, url, TARGET))
    bad = [rel for rel in send if card.get(rel) != os.path.getsize(os.path.join(SHIP, rel))]
    if bad:
        die("%d file(s) wrong on the card after upload, e.g. %s" % (len(bad), bad[:3]))
    tmp = os.path.join(tempfile.mkdtemp(), "config.json")
    curl([url(TARGET + "/config.json"), "-o", tmp])
    if md5(tmp) != md5(os.path.join(SHIP, "config.json")):
        die("config.json on the card does not match the build")
    save_manifest(sigs)
    print("  uploaded and verified %d file(s); config.json md5 %s" % (len(send), md5(tmp)[:8]))
    if os.path.isfile(NRO):
        send_plugin(curl, url)
    else:
        print("  no rebuilt plugin at %s; the card's libgeorge_moveset.nro is left as it is" % NRO)


if __name__ == "__main__":
    if len(sys.argv) < 2 or sys.argv[1] not in ("pull", "assemble", "deploy", "update", "check"):
        die("usage: george-slot.py pull | assemble | deploy [--go] | update [--go] | check")
    go = "--go" in sys.argv

    def check():
        lists = costume_lists()
        print("  ok  George's costume lists agree (%s): %s" % (", ".join(lists), next(iter(lists.values()), [])))
    {"pull": pull, "assemble": assemble, "deploy": lambda: deploy(go), "update": lambda: update(go),
     "check": check}[sys.argv[1]]()
