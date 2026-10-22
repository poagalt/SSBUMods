#!/usr/bin/env python3
"""Put a prepared bundle of files on the console, and take it back off.

    python -I tools/install-bundle.py <bundle dir>                 # the plan only
    python -I tools/install-bundle.py <bundle dir> --go            # install it
    python -I tools/install-bundle.py <bundle dir> --rollback --go # undo the last install

A bundle is a folder under work/bundles/ with a manifest.json:

    {"name": "...", "files": [{"card": "/atmosphere/.../plugins/x.nro", "local": "sd/...", "md5": "..."}]}

`local` is relative to the bundle folder, and its md5 is checked before anything is sent, so what
lands on the card is the file the bundle was built with. The rules are mod-builder/app/deploy.py's:
  * nothing is deleted: a file already at a card path is moved under /ultimate/disabled/ first,
    keeping its path, and the install record (installed.json, beside the manifest) says where;
  * every upload is read back and compared by md5;
  * without --go nothing on the card changes.

--rollback moves the bundle's files aside in the same way and moves the recorded originals back,
so it is an install in reverse, not a delete. Restart Smash after either: plugins load at boot.
"""
import argparse
import hashlib
import json
import os
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "mod-builder", "app"))
import deploy  # noqa: E402  (mod-builder/app/deploy.py: the Card)


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def exists(card, path):
    d, name = path.rsplit("/", 1)
    return name in card.names(d)


def verify(card, local, remote, want):
    back = os.path.join(ROOT, "work", ".bundle-readback")
    ok = card.get(remote, back) and md5(back) == want
    if os.path.isfile(back):
        os.remove(back)
    return ok


def install(card, bundle, man, stamp):
    record = {"name": man["name"], "stamp": stamp, "files": []}
    parked_root = "/ultimate/disabled/bundle-%s-%s" % (man["name"], stamp)
    for f in man["files"]:
        entry = {"card": f["card"], "md5": f["md5"], "parked": None}
        if exists(card, f["card"]):
            entry["parked"] = parked_root + f["card"]
            if not card.rename(f["card"], entry["parked"]):
                write_record(bundle, record)
                sys.exit("  could not move %s aside; stopped (installed.json lists what was done)" % f["card"])
            print("  moved the card's %s to %s" % (f["card"], entry["parked"]))
        record["files"].append(entry)
        write_record(bundle, record)
        local = os.path.join(bundle, f["local"])
        if not card.put(local, f["card"]) or not verify(card, local, f["card"], f["md5"]):
            sys.exit("  %s did not upload intact; stopped (installed.json lists what was done; --rollback undoes it)" % f["card"])
        print("  %s installed and verified (md5 %s)" % (f["card"], f["md5"][:8]))
    print("installed %d file(s). Restart Smash." % len(man["files"]))


def rollback(card, bundle, stamp):
    rec_path = os.path.join(bundle, "installed.json")
    if not os.path.isfile(rec_path):
        sys.exit("  nothing to roll back: %s has no installed.json" % os.path.relpath(bundle, ROOT))
    record = json.load(open(rec_path, encoding="utf-8"))
    aside = "/ultimate/disabled/bundle-%s-rolledback-%s" % (record["name"], stamp)
    for entry in reversed(record["files"]):
        if exists(card, entry["card"]):
            if not card.rename(entry["card"], aside + entry["card"]):
                sys.exit("  could not move %s aside; stopped" % entry["card"])
            print("  moved the bundle's %s to %s" % (entry["card"], aside + entry["card"]))
        if entry["parked"]:
            if not card.rename(entry["parked"], entry["card"]):
                sys.exit("  could not move %s back to %s; stopped" % (entry["parked"], entry["card"]))
            print("  restored %s" % entry["card"])
    os.replace(rec_path, os.path.join(bundle, "rolledback-%s.json" % stamp))
    print("rolled back %d file(s). Restart Smash." % len(record["files"]))


def write_record(bundle, record):
    with open(os.path.join(bundle, "installed.json"), "w", encoding="utf-8") as fh:
        json.dump(record, fh, indent=1)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("bundle")
    ap.add_argument("--go", action="store_true", help="change the card (without it, the plan only)")
    ap.add_argument("--rollback", action="store_true", help="undo the last install of this bundle")
    a = ap.parse_args()
    bundle = os.path.abspath(a.bundle)
    man = json.load(open(os.path.join(bundle, "manifest.json"), encoding="utf-8"))
    stamp = time.strftime("%Y%m%d-%H%M%S")
    if a.rollback:
        print("plan: undo the last install of %s: move its files aside under /ultimate/disabled/ and move "
              "the originals it parked back (nothing is deleted)" % man["name"])
        if not a.go:
            print("dry run: nothing changed (pass --go)")
            return 0
        rollback(deploy.Card(print), bundle, stamp)
        return 0
    bad = [f for f in man["files"] if md5(os.path.join(bundle, f["local"])) != f["md5"]]
    if bad:
        sys.exit("  not the files the bundle was built with: %s" % ", ".join(f["local"] for f in bad))
    if os.path.isfile(os.path.join(bundle, "installed.json")):
        sys.exit("  this bundle is installed already (installed.json): --rollback first")
    print("plan: install %s, %d file(s); any file already at a path is moved to "
          "/ultimate/disabled/bundle-%s-%s/<its path> first" % (man["name"], len(man["files"]), man["name"], stamp))
    for f in man["files"]:
        print("  %-80s %8d bytes  md5 %s" % (f["card"], os.path.getsize(os.path.join(bundle, f["local"])), f["md5"][:8]))
    if not a.go:
        print("dry run: nothing changed (pass --go)")
        return 0
    card = deploy.Card(print)
    print("console %s" % card.host)
    install(card, bundle, man, stamp)
    return 0


if __name__ == "__main__":
    sys.exit(main())
