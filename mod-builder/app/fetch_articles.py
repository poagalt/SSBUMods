"""Every game file the native specials' clonable articles need and the disk does not have yet, in
one list for ONE pull from the running game: the move browser blocks a special whose article
files are missing ("fetch them"), and fetching per character means a console session per character.

    python -I mod-builder/app/fetch_articles.py            # write the list, say what it covers
    bash tools/arc-fetch.sh work/builder/fetch-articles.txt work/builder/vanilla

The list is the articles generate.article_plan would clone once their files are in (ok_but_files:
a weapon, audited clean or guardable, with files in the archive), and the donor param files a
setup-mode clone ships. Smash must be running with libarc_network (tools/arc-fetch.sh)."""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gamedb  # noqa: E402
import generate  # noqa: E402
import needs  # noqa: E402

OUT = os.path.join(generate.ROOT, "work", "builder", "fetch-articles.txt")


def missing_files(db):
    """{arc path: [the specials that need it]}"""
    want = {}
    for src, moves in sorted(db["moves"].items()):
        for slot in ("neutralb", "sideb", "upb", "downb"):
            m = moves.get(slot)
            if not m or m.get("klass") != 3:
                continue
            for d in needs.analyse(src, slot, m).get("article_detail", []):
                if not needs.is_object(d):
                    continue
                plan = generate.article_plan(src, d["const"])
                if not plan.get("ok_but_files") or plan.get("ok"):
                    continue
                for p in plan["files"] + (plan.get("donor_params") or {}).get("param_files", []):
                    if not os.path.isfile(os.path.join(generate.VANILLA, *p.split("/"))):
                        want.setdefault(p, []).append("%s %s" % (src, slot))
    return want


EFFECTS_OUT = os.path.join(generate.ROOT, "work", "builder", "fetch-effects.txt")
EFFECTS_DIR = os.path.join(generate.ROOT, "work", "effects", "arc")


def missing_effects():
    """Every fighter's own effect archive (effect/fighter/<f>/ef_<f>.eff) not on this computer: the
    moves' own effects come with the "each move's own effects" option only from these."""
    have = generate.local_effect_donors()
    return sorted(p for p in generate.arc_list() if re.match(r"^effect/fighter/([a-z_]+)/ef_\1\.eff$", p)
                  and p.split("/")[2] not in have)


def main():
    if "--effects" in sys.argv:
        fx = missing_effects()
        with open(EFFECTS_OUT, "w", encoding="utf-8", newline="\n") as fh:
            fh.write("".join(p + "\n" for p in fx))
        print("%d effect archive(s), written to %s" % (len(fx), os.path.relpath(EFFECTS_OUT, generate.ROOT)))
        if fx:
            print("pull them with Smash running:\n  bash tools/arc-fetch.sh %s %s" % (
                os.path.relpath(EFFECTS_OUT, generate.ROOT).replace(os.sep, "/"), os.path.relpath(EFFECTS_DIR, generate.ROOT).replace(os.sep, "/")))
        return
    want = missing_files(gamedb.load())
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("".join(p + "\n" for p in sorted(want)))
    moves = sorted({u for us in want.values() for u in us})
    print("%d file(s) for %d special(s), written to %s" % (len(want), len(moves), os.path.relpath(OUT, generate.ROOT)))
    if want:
        print("pull them with Smash running:\n  bash tools/arc-fetch.sh %s %s" % (
            os.path.relpath(OUT, generate.ROOT).replace(os.sep, "/"), os.path.relpath(generate.VANILLA, generate.ROOT).replace(os.sep, "/")))


if __name__ == "__main__":
    main()
