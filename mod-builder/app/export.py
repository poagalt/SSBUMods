"""A finished mod as a folder shaped like the SD card, to drag onto the card's root in one go.

    python -I mod-builder/app/export.py <character id>... [--name "Folder name"]

The folder holds the same paths the files take on the card (mod-builder/app/deploy.py puts them
there over FTP), so dropping its two top folders onto the card's root merges them in:

    atmosphere/contents/01006A800016E000/romfs/skyline/plugins/libcustom_<id>.nro   the moves
    atmosphere/contents/01006A800016E000/romfs/skyline/plugins/librat_of_doom.nro   the roster owner
    ultimate/mods/<Character name>/                                                 the files (ARCropolis)
    ultimate/rat-roster/<id>.row                                                    the select-screen row

That is how SSBU mods are passed around: a zip whose top level is `ultimate/` (and `atmosphere/` for a
Skyline plugin), unpacked onto the card's root. A character that changed since it was last made is
generated and built first, so what lands in the folder is always the character as it stands.
README.txt, beside them, says the same to someone who has never installed a mod.
"""
import json
import os
import shutil
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import deploy  # noqa: E402
import gamedb  # noqa: E402
import generate  # noqa: E402

ROOT = generate.ROOT
EXPORT_ROOT = os.path.join(ROOT, "work", "builder", "export")
CHARS = os.path.join(ROOT, "work", "builder", "characters")
PLUGIN_DIR = "atmosphere/contents/01006A800016E000/romfs/skyline/plugins"
# Rat of Doom's plugin owns every added row on the select screen (pikachu-moveset charaslot/roster.rs).
ROSTER_OWNER = os.path.join(ROOT, "pikachu-moveset", "plugin", "target", "aarch64-skyline-switch", "release", "librat_of_doom.nro")


def ready(spec, db, log):
    """Generate and build the character if what is on disk is not it as it stands; None, or why not."""
    why = deploy.staleness(spec)
    if why is None:
        # Made by an earlier generator: a fix since (a move that now keeps its hitboxes) is not in it.
        try:
            made_by = json.load(open(os.path.join(generate.OUT_ROOT, spec["id"], "report.json"), encoding="utf-8")).get("generator")
        except (OSError, ValueError):
            made_by = None
        if made_by == generate.generator_digest():
            return None
        why = "the builder has improved since it was last made"
    log("%s: %s, so it is made again first" % (spec["name"], why.split(":")[0]))
    r = generate.generate(spec, db, progress=lambda m: None)
    if not r.get("ok"):
        return "; ".join(r.get("errors") or ["it did not generate"])
    b = generate.build(spec, db, lambda m: None)
    if not b.get("ok"):
        return "; ".join(b.get("errors") or ["its moves did not compile"])
    return deploy.staleness(spec)


def readme(specs, fighters, shared=()):
    names = [s["name"] for s in specs]
    who = names[0] if len(names) == 1 else ", ".join(names[:-1]) + (", and " if len(names) > 2 else " and ") + names[-1]
    lines = [
        "%s, made with Fighter Builder" % who,
        "",
        "HOW TO INSTALL",
        "1. Put your Switch's SD card in your computer.",
        "2. Drag the \"atmosphere\" and \"ultimate\" folders from here onto the top level of the SD card,",
        "   the same place the card's own \"atmosphere\" folder is.",
        "3. If Windows asks whether to merge the folders or replace files, choose yes.",
        "   On a Mac, hold Option while you drop and choose Merge: a plain drop replaces the whole",
        "   folder and takes your other mods with it.",
        "4. Put the card back and start Smash.",
        "",
        "WHERE TO FIND THEM",
    ]
    for s in specs:
        host = fighters.get(s["host"], {}).get("name", s["host"])
        lines.append("  %s: on the character select screen, its own portrait beside %s." % (s["name"], host))
    lines += [
        "",
        "NEEDED ON THE CONSOLE ONCE (as for any moveset mod)",
    ] + ([
        # Built against HDR-Development/smashline#87 (generate.smashline_api): it needs ozone.
        "  Atmosphere (custom firmware), ozone (in place of Skyline: WuBoytH/ozone), ARCropolis, NRO Hook,",
        "  and Smashline 2 with its cloning update. Older Smashline 2 builds won't run these fighters.",
    ] if generate.smashline_api() == "87" else [
        "  Atmosphere (custom firmware), Skyline, ARCropolis, NRO Hook, and Smashline 2.",
    ]) + [
        "  ARCropolis 4.1 and later also has an \"ultimate\" folder of its own: copy that onto the card too,",
        "  or the game's menus fail with error 2-0069.",
        "  Made for Super Smash Bros. Ultimate 13.0.5.",
        "",
        "WHAT IS IN HERE",
    ]
    for s in specs:
        lines += ["  ultimate/mods/%s/   %s's files" % (deploy.safe_folder(s["name"]), s["name"]),
                  "  %s/libcustom_%s.nro   %s's moves" % (PLUGIN_DIR, s["name_id"], s["name"]),
                  "  ultimate/rat-roster/%s.row   %s's place on the select screen" % (s["name_id"], s["name"])]
    for host, names in shared:
        lines.append("  %s/   the params of %s's thrown objects, for all of them" % ((deploy.SHARED % host).strip("/"), " and ".join(names)))
    lines += ["  %s/librat_of_doom.nro   puts added fighters on the select screen (one for all of them)" % PLUGIN_DIR,
              "",
              "TO REMOVE A FIGHTER",
              "  Delete its folder in ultimate/mods, its libcustom_ file, and its .row file.",
              ""]
    vl = [s for s in specs if os.path.isfile(os.path.join(generate.OUT_ROOT, s["id"], generate.VL_ADDS))]
    if vl:
        lines += ["IF A THROWN OBJECT VANISHES AT ONCE",
                  "  %s bring%s a param file for %s (vl.prc) that other mods for that fighter may also bring." % (
                      " and ".join(s["name"] for s in vl), "s" if len(vl) == 1 else "",
                      " and ".join(sorted({fighters.get(s["host"], {}).get("name", s["host"]) for s in vl}))),
                  "  The game uses only one, so with another mod's copy their projectiles vanish on their first frame.",
                  "  Install them together from one download, which merges them, or take the other mod off.",
                  ""]
    return "\r\n".join(lines)


def make(ids, name=None, log=print):
    """Export the characters `ids` into one SD-shaped folder (and a zip of it). Returns
    {ok, folder, zip, characters, errors}."""
    db = gamedb.load()
    specs, errors = [], []
    for cid in ids:
        path = os.path.join(CHARS, "%s.json" % cid)
        if not os.path.isfile(path):
            errors.append("%s: no such character" % cid)
            continue
        spec = json.load(open(path, encoding="utf-8"))
        why = ready(spec, db, log)
        if why:
            errors.append("%s: %s" % (spec["name"], why))
            continue
        specs.append(spec)
    if not specs:
        return {"ok": False, "errors": errors or ["no characters to export"]}
    if not os.path.isfile(ROSTER_OWNER):
        return {"ok": False, "errors": errors + ["Rat of Doom's plugin (the roster owner) is not built: tools/build.sh"]}
    label = deploy.safe_folder(name or (specs[0]["name"] if len(specs) == 1 else "Fighter Builder mods"))
    folder = os.path.join(EXPORT_ROOT, "%s %s" % (label, time.strftime("%Y-%m-%d %H%M")))
    n = 2
    while os.path.exists(folder):
        folder = os.path.join(EXPORT_ROOT, "%s %s (%d)" % (label, time.strftime("%Y-%m-%d %H%M"), n))
        n += 1
    plugins = os.path.join(folder, *PLUGIN_DIR.split("/"))
    os.makedirs(plugins)
    os.makedirs(os.path.join(folder, "ultimate", "rat-roster"))
    for s in specs:
        out = os.path.join(generate.OUT_ROOT, s["id"])
        shutil.copytree(os.path.join(out, "mod"), os.path.join(folder, "ultimate", "mods", deploy.safe_folder(s["name"])))
        shutil.copyfile(generate.nro_path(s), os.path.join(plugins, "libcustom_%s.nro" % s["name_id"]))
        shutil.copyfile(os.path.join(out, "roster", "%s.row" % s["name_id"]), os.path.join(folder, "ultimate", "rat-roster", "%s.row" % s["name_id"]))
        log("%s: added" % s["name"])
    # TWO CHARACTERS HERE THAT CLONE ONTO ONE HOST would each bring that host's vl.prc, and the card
    # uses one: they get one merged copy in a folder of its own instead (deploy.shared_params).
    by_host = {}
    for s in specs:
        try:
            adds = json.load(open(os.path.join(generate.OUT_ROOT, s["id"], generate.VL_ADDS), encoding="utf-8"))
        except (OSError, ValueError):
            continue
        by_host.setdefault(s["host"], []).append((s, adds))
    shared = []
    for host, chars in sorted(by_host.items()):
        if len(chars) < 2:
            continue
        dest = os.path.join(folder, *(deploy.SHARED % host).strip("/").split("/"))
        names, errs = deploy.merge_vl(host, chars, os.path.join(dest, "fighter", host, "param", "vl.prc"))
        if errs:
            return {"ok": False, "errors": errors + errs}
        for s, _a in chars:
            own = os.path.join(folder, "ultimate", "mods", deploy.safe_folder(s["name"]), "fighter", host, "param", "vl.prc")
            if os.path.isfile(own):
                os.remove(own)
        with open(os.path.join(dest, "info.toml"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write('display_name = "Fighter Builder shared params (%s)"\n' % host)
            fh.write('category = "Misc"\n')
            fh.write(deploy.SHARED_MARK % host + "\n")
        shared.append((host, [c["name"] for c, _a in chars]))
        log("%s's vl.prc: one merged copy for %s (%s)" % (host, ", ".join(c["name"] for c, _a in chars), ", ".join(names)))
    shutil.copyfile(ROSTER_OWNER, os.path.join(plugins, "librat_of_doom.nro"))
    fighters = {f["id"]: f for f in db.get("fighters", [])} if isinstance(db.get("fighters"), list) else db.get("fighters", {})
    open(os.path.join(folder, "README.txt"), "w", encoding="utf-8", newline="").write(readme(specs, fighters, shared))
    zpath = folder + ".zip"
    with zipfile.ZipFile(zpath, "w", zipfile.ZIP_DEFLATED) as z:
        for b, _d, files in os.walk(folder):
            for f in files:
                p = os.path.join(b, f)
                z.write(p, os.path.relpath(p, folder))
    log("ready: %s (and %s)" % (os.path.relpath(folder, ROOT), os.path.basename(zpath)))
    return {"ok": True, "folder": folder, "zip": zpath, "characters": [s["id"] for s in specs], "errors": errors}


def main():
    import argparse
    ap = argparse.ArgumentParser(description="Export characters as an SD-card-shaped folder.")
    ap.add_argument("ids", nargs="+")
    ap.add_argument("--name")
    a = ap.parse_args()
    r = make(a.ids, a.name)
    for e in r.get("errors") or []:
        print("  not exported: %s" % e)
    return 0 if r.get("ok") else 1


if __name__ == "__main__":
    sys.exit(main())
