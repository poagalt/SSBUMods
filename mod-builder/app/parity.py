"""The builder's regression suite (PLAN.md decision 3): the reference preset against Rat of Doom.

    python -I mod-builder/app/parity.py [character id, default preset-ratofdoom's]

Generates nothing. Reads the character's generated plugin/src/moves.rs and every hand-built module
under pikachu-moveset/plugin/src, and for each game script both contain compares their box macros
(ATTACK, CATCH, SEARCH) argument by argument. Rat of Doom's numbers are the ones measured on
hardware, so a difference is a generator bug until shown otherwise.
"""
import glob
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import generate  # noqa: E402

BOX = re.compile(r"macros::(ATTACK|CATCH|SEARCH)\(agent,\s*(.*)\);\s*$")


def boxes(fn):
    out = []
    for line in fn.split("\n"):
        m = BOX.search(line.strip())
        if m:
            out.append((m.group(1), generate.split_args(m.group(2))))
    return out


def same(a, b):
    try:
        return abs(float(a.strip("Some()")) - float(b.strip("Some()"))) <= 1e-3
    except ValueError:
        return a.replace(" ", "") == b.replace(" ", "")


def compare(cid):
    """[(slot, source, script, what, ok)] for every generated game script: ok True if it matches
    Rat of Doom's, False if it differs, None if Rat of Doom has no such script."""
    gen_path = os.path.join(generate.OUT_ROOT, cid, "plugin", "src", "moves.rs")
    if not os.path.isfile(gen_path):
        raise FileNotFoundError("generate %s first" % cid)
    gen = open(gen_path, encoding="utf-8").read()
    rat = "\n".join(open(f, encoding="utf-8").read()
                    for f in glob.glob(os.path.join(ROOT, "pikachu-moveset", "plugin", "src", "**", "*.rs"), recursive=True))
    # Generated functions are <slot>_<source>_<script>, and slot ids may hold an underscore.
    slots = sorted((x[0] for x in generate.catalog.SLOTS), key=len, reverse=True)
    names = []
    for fn in re.findall(r'^unsafe extern "C" fn ([a-z0-9_]+)\(', gen, re.M):
        slot = next((x for x in slots if fn.startswith(x + "_")), None)
        if not slot:
            continue
        rest = fn[len(slot) + 1:]
        if "_game_" not in rest:
            continue
        src, script = rest.split("_game_", 1)
        names.append((slot, src, "game_" + script))
    rows = []
    for slot, src, script in names:
        g = generate.extract_fn(gen, "%s_%s_%s" % (slot, src, script))
        r = generate.extract_fn(rat, "pikachu_" + script)
        if not g or not r:
            rows.append((slot, src, script, "no hand-built counterpart", None))
            continue
        gb, rb = boxes(g), boxes(r)
        if len(gb) != len(rb):
            rows.append((slot, src, script, "box count %d vs %d" % (len(gb), len(rb)), False))
            continue
        diffs = []
        for i, ((gc, ga), (rc, ra)) in enumerate(zip(gb, rb)):
            if gc != rc or len(ga) != len(ra):
                diffs.append("box %d shape" % i)
                continue
            for j, (x, y) in enumerate(zip(ga, ra)):
                if not same(x, y):
                    diffs.append("box %d arg %d: %s vs %s" % (i, j, x, y))
        rows.append((slot, src, script, "match (%d boxes)" % len(gb) if not diffs else "; ".join(diffs[:3]), not diffs))
    return rows


def main():
    cid = sys.argv[1] if len(sys.argv) > 1 else "ratofdoomref"
    try:
        rows = compare(cid)
    except FileNotFoundError as e:
        raise SystemExit(str(e))
    for slot, src, script, what, ok in rows:
        mark = "  ok  " if ok else ("  --  " if ok is None else "  DIFF")
        print("%s %-10s %-10s %-28s %s" % (mark, slot, src, script, what))
    bad = sum(1 for r in rows if r[4] is False)
    print("\n%d game script(s) compared with Rat of Doom's, %d differ; %d have no hand-built counterpart"
          % (sum(1 for r in rows if r[4] is not None), bad, sum(1 for r in rows if r[4] is None)))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
