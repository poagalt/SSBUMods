#!/usr/bin/env python3
"""Install one third-party Skyline plugin on the console, the way every other tool here touches the card.

    python -I tools/install-plugin.py csk            # the plan only
    python -I tools/install-plugin.py csk --go       # do it
    python -I tools/install-plugin.py csk --remove --go   # move the installed one aside (the rollback)

A plugin is pinned in PINNED below by its exact md5, so what lands on the card is the file that was
inspected, not whatever sits at that path later. The rules are mod-builder/app/deploy.py's:
  * nothing is deleted: a plugin already at the target name is moved to /ultimate/disabled/ first
  * the upload is verified by reading it back and comparing md5s
  * without --go nothing on the card changes

THE CSK PRE-RELEASE (5.0.7, 2026-10-21). The user found a 13.0.5 build of The CSK Collection; 5.0.6
was a 13.0.4 build that crashed 13.0.5 at boot and was moved aside on 10-19. Checked before pinning
(work/rea/third-party/csk-5.0.7-prerelease.elf):
  * 102 of 5.0.6's 103 main-text addresses appear in it relocated to 13.0.5 (PropaSmike's
    game_reloc_13_0_5 table), and none of 5.0.6's 13.0.4 addresses do.
  * The one left unrelocated, main+0x17939ec, is the inline hook for its stage-redirection reset
    (`check_selection_type`, reads w21). On 13.0.5 that lands inside a __cxa_guard block (runs at
    most once per boot) instead of 0x179390c, right after w21 is computed. Not a crash: the hooked
    `add` relocates. Its custom-stage "selected stage" flags may go stale; nothing on the card uses
    CSK stages.
  * Its exported API is 5.0.6's, name for name (180 globals), so Rat of Doom's install_csk links.
"""
import argparse
import hashlib
import os
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "mod-builder", "app"))
import deploy  # noqa: E402  (mod-builder/app/deploy.py: the Card)

PINNED = {
    "csk": {
        "local": os.path.join(ROOT, "work", "third-party", "csk-prerelease-13.0.5", "libthe_csk_collection.nro"),
        "name": "libthe_csk_collection.nro",
        "md5": "d820e8c31da91dca76d9ea2785acb129",
        "what": "The CSK Collection 5.0.7 pre-release (13.0.5)",
    },
}


def md5(path):
    return hashlib.md5(open(path, "rb").read()).hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("plugin", choices=sorted(PINNED))
    ap.add_argument("--go", action="store_true", help="change the card (without it, the plan only)")
    ap.add_argument("--remove", action="store_true", help="move the installed plugin to /ultimate/disabled instead")
    a = ap.parse_args()
    p = PINNED[a.plugin]
    if not os.path.isfile(p["local"]):
        sys.exit("  %s is missing" % os.path.relpath(p["local"], ROOT))
    got = md5(p["local"])
    if got != p["md5"]:
        sys.exit("  %s has md5 %s, not the pinned %s: not the file that was inspected" % (p["local"], got, p["md5"]))
    target = deploy.PLUGINS + "/" + p["name"]
    stamp = time.strftime("%Y%m%d-%H%M%S")
    parked = "/ultimate/disabled/plugins-%s-%s/%s" % (a.plugin, stamp, p["name"])
    if a.remove:
        print("plan: move %s to %s (nothing is deleted); restart Smash" % (target, parked))
        if not a.go:
            print("dry run: nothing changed (pass --go)")
            return 0
        card = deploy.Card(print)
        if p["name"] not in card.names(deploy.PLUGINS):
            print("  %s is not installed: nothing to move" % p["name"])
            return 0
        if not card.rename(target, parked):
            sys.exit("  could not move %s aside" % p["name"])
        print("  moved %s to %s" % (p["name"], parked))
        return 0
    print("plan: %s (%d bytes, md5 %s)" % (p["what"], os.path.getsize(p["local"]), got))
    print("  1. if %s exists, move it to %s (nothing is deleted)" % (target, parked))
    print("  2. upload it there and verify the md5 read back")
    print("  3. restart Smash: Skyline loads plugins at boot")
    if not a.go:
        print("dry run: nothing changed (pass --go)")
        return 0
    card = deploy.Card(print)
    print("console %s, FTP as %s%s" % (card.host, card.user, ", card under /sdmc:" if card.root else ""))
    if p["name"] in card.names(deploy.PLUGINS):
        if not card.rename(target, parked):
            sys.exit("  could not move the existing %s aside; nothing uploaded" % p["name"])
        print("  moved the earlier %s to %s" % (p["name"], parked))
    if not card.put(p["local"], target):
        sys.exit("  upload failed")
    back = os.path.join(ROOT, "work", ".plugin-readback.nro")
    if not card.get(target, back) or md5(back) != got:
        sys.exit("  the read-back does not match: the card's copy is not the file that was sent")
    os.remove(back)
    print("  %s installed and verified (md5 %s)" % (p["name"], got[:8]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
