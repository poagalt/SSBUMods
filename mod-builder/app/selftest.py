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
    exe, env = cargo()
    failed = 0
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
            if not exe:
                print("  !! no cargo on PATH; generate only")
                args.build = False
            else:
                plugin = os.path.join(generate.OUT_ROOT, cid, "plugin")
                b = subprocess.run([exe, "skyline", "build", "--release"], cwd=plugin, env=env, capture_output=True, text=True)
                errs = [l for l in re.sub(r"\x1b\[[0-9;]*m", "", b.stdout + b.stderr).splitlines() if l.startswith("error")]
                if b.returncode != 0:
                    failed += 1
                    print("  FAIL %s; does not compile: %s" % (line, "; ".join(errs[:3])))
                    continue
                line += ", compiles"
        print("  ok   %s (%.0fs)" % (line, time.time() - t0))
    print("\n%d character(s), %d failed" % (len(args.hosts.split(",")), failed))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
