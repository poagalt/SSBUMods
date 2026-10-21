"""The builder's self-test: random characters, generated and (optionally) compiled.

    python -I mod-builder/app/selftest.py               # 12 hosts, generate only (~1 min)
    python -I mod-builder/app/selftest.py --build       # and compile each (minutes per new crate)
    python -I mod-builder/app/selftest.py --seed 3 --hosts mario,fox

Each character puts a random class-2 move of a random source in every slot of a host, so the
generator meets script shapes no hand-picked character would. A pass is a character that generates
and, with --build, compiles in ONE pass: a script the build would have to quarantine is a generator
gap worth fixing, so it fails here. Output goes to work/builder/out/fuzz<N>/; nothing is saved to
the character library and nothing reaches the console.

Run it with parity.py after any change to generate.py.
"""
import argparse
import os
import random
import re
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gamedb  # noqa: E402
import generate  # noqa: E402

HOSTS = ["mario", "koopa", "kirby", "littlemac", "samus", "link", "ness", "inkling", "cloud", "dedede", "shizue", "pikmin"]

# THE OPTIONS IN COMBINATION, built with --build after the random characters. Each option's code is
# generated only when a move needs it, so a random draw rarely exercises them together -- and a
# clone beside a native special once failed to compile because both wrote a hook named
# art_generate_article (2026-10-21). Fixed moves, so the same combinations are met every run.
COMBOS = [
    ("native, clones and donor params", "fox", {"fair": "miigunner", "upb": "mario"},
     {"native_specials": True, "clone_articles": True, "effects": "source"}),
    ("status remapping", "fox", {"sideb": "captain", "downb": "marth", "upb": "metaknight"},
     {"native_specials": True, "remap_statuses": True}),
    ("a source's override of a shared status", "fox", {k: "ness" for k in ("nair", "fair", "bair", "uair", "dair")},
     {"native_specials": True}),
    ("instance work kept apart in the source's context", "fox", {"upb": "falco", "neutralb": "ganon"},
     {"native_specials": True, "remap_statuses": True}),
]


def cargo():
    home = os.path.expanduser("~")
    path = os.pathsep.join([os.path.join(home, ".cargo", "bin"), os.environ.get("PATH", ""), os.path.join(home, "w64devkit", "bin")])
    env = dict(os.environ, PATH=path)
    return shutil.which("cargo", path=path), env


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--hosts", default=",".join(HOSTS))
    ap.add_argument("--build", action="store_true")
    args = ap.parse_args()
    db = gamedb.load()
    rnd = random.Random(args.seed)
    srcs = [f["id"] for f in db["fighters"] if f["source"] == "ok"]
    failed = 0
    quarantines = 0
    for i, host in enumerate(args.hosts.split(",")):
        moves = {}
        for slot in db["slots"]:
            cands = [x for x in srcs if slot["id"] in db["moves"].get(x, {}) and db["moves"][x][slot["id"]]["klass"] == 2]
            if cands:
                moves[slot["id"]] = rnd.choice(cands)
        cid = "fuzz%d" % i
        spec = {"id": cid, "name": "Fuzz %d" % i, "name_id": cid, "host": host, "base": 120, "colours": 2, "moves": moves,
                "stats": {"weight": 100.0}, "options": {"effects": "source" if i % 2 else "sys"}}
        qpath = os.path.join(generate.OUT_ROOT, cid, "quarantine.json")
        if os.path.isfile(qpath):
            os.remove(qpath)
        t0 = time.time()
        r = generate.generate(spec, db, progress=lambda m: None)
        if not r.get("ok"):
            failed += 1
            print("  FAIL %-10s generate: %s" % (host, r.get("errors")))
            continue
        line = "%-10s %d slots, %d scripts, %d animations" % (host, r["counts"]["ported"], r["counts"]["scripts"], r["counts"]["animations"])
        if args.build:
            b = generate.build(spec, db)
            if not b.get("ok"):
                failed += 1
                print("  FAIL %s; does not compile: %s" % (line, b.get("errors")))
                continue
            q = b.get("quarantined") or []
            line += ", compiles" + (" after quarantining %d script(s): %s" % (len(q), ", ".join(q)) if q else " in one pass")
            quarantines += len(q)
        print("  ok   %s (%.0fs)" % (line, time.time() - t0))
    if args.build:
        for n, (what, host, moves, opts) in enumerate(COMBOS):
            cid = "combo%d" % n
            # Below the library's own Fox characters (c80 and up), inside the 8-127 a slot may use.
            spec = {"id": cid, "name": "Combo %d" % n, "name_id": cid, "host": host, "base": 60 + n, "colours": 1,
                    "moves": moves, "stats": {}, "options": opts}
            qpath = os.path.join(generate.OUT_ROOT, cid, "quarantine.json")
            if os.path.isfile(qpath):
                os.remove(qpath)
            t0 = time.time()
            r = generate.generate(spec, db, progress=lambda m: None)
            b = generate.build(spec, db) if r.get("ok") else {"ok": False, "errors": r.get("errors")}
            q = b.get("quarantined") or []
            if not b.get("ok") or q:
                failed += 1
                print("  FAIL %s: %s" % (what, b.get("errors") or "quarantined %s" % ", ".join(q)))
            else:
                print("  ok   %s compiles in one pass (%.0fs)" % (what, time.time() - t0))
    print("\n%d character(s), %d failed, %d script(s) quarantined in all" % (len(args.hosts.split(",")), failed, quarantines))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
