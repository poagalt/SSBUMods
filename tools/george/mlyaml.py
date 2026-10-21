#!/usr/bin/env python3
"""A motion_list.yml (motion_lib's YAML form, as yamlist writes it) read into the same structure
motion_lib's serde form has, so tools/motion-patch's mlfromjson can write the real motion_list.bin.

    python -I tools/george/mlyaml.py <motion_list.yml> <out.json>

WHY GEORGE'S MOTION LIST BECOMES A .bin (2026-10-21: "George's up b and monado art don't appear
to work, and instead freeze the character"). George ships his motion list as motion_list.yml, a
patch ARCropolis applies to the motion_list.bin at the same path, and only where the .yml is a
real file. The original mod put one in each of c00-c07. The slot shipped it in c120 alone and
shared it to c121-c127, and a share is not a file ARCropolis patches from: those colours got
Diddy Kong's own motion list, with no special_n_loop or special_hi_open, so the specials changed
to motions that do not exist and the fighter stood still. A real motion_list.bin in c120, shared
to every other colour like Rat of Doom's, is the same list everywhere.

Only the subset that serialiser writes is read: block mappings, block lists (of scalars or of
mappings), `[]`, `~`, and plain scalars. Anything else is refused rather than guessed.
"""
import json
import re
import sys


def die(msg):
    sys.stderr.write("  REFUSING: %s\n" % msg)
    sys.exit(1)


def scalar(text, where):
    t = text.strip()
    if t in ("~", "null"):
        return None
    if t == "[]":
        return []
    if t == "{}":
        return {}
    if t == "true":
        return True
    if t == "false":
        return False
    if re.fullmatch(r"-?[0-9]+", t):
        return int(t)
    if t[:1] in ("'", '"'):
        if len(t) < 2 or t[-1] != t[0]:
            die("line %d: unterminated quoted scalar %r" % (where, t))
        body = t[1:-1]
        return body.replace("''", "'") if t[0] == "'" else json.loads(t)
    if t[:1] in ("[", "{", "&", "*", "!", "|", ">"):
        die("line %d: %r is YAML this reader does not handle" % (where, t))
    return t


def parse(lines):
    rows = []
    for n, raw in enumerate(lines, 1):
        line = raw.rstrip("\r\n")
        if not line.strip() or line.strip() == "---" or line.lstrip().startswith("#"):
            continue
        if "\t" in line[: len(line) - len(line.lstrip())]:
            die("line %d: tab indentation" % n)
        rows.append((len(line) - len(line.lstrip(" ")), line.strip(), n))
    pos = 0

    def block(indent):
        nonlocal pos
        if pos >= len(rows):
            die("unexpected end of file")
        if rows[pos][1].startswith("- ") or rows[pos][1] == "-":
            return seq(rows[pos][0])
        return mapping(rows[pos][0])

    def entry(key_text, rest, ind, n):
        nonlocal pos
        if rest.strip():
            return scalar(rest, n)
        # A key with nothing after it: its value is the indented block below (or a list at the
        # same indent, which is how this serialiser writes a mapping's list values).
        if pos < len(rows) and (rows[pos][0] > ind or (rows[pos][0] == ind and rows[pos][1].startswith("-"))):
            return block(rows[pos][0])
        return None

    def mapping(ind):
        nonlocal pos
        out = {}
        while pos < len(rows) and rows[pos][0] == ind and not rows[pos][1].startswith("-"):
            _, text, n = rows[pos]
            m = re.fullmatch(r"([^:\s][^:]*?):(?:\s+(.*))?", text)
            if not m:
                die("line %d: expected `key: value`, got %r" % (n, text))
            key = scalar(m.group(1), n)
            pos += 1
            if key in out:
                die("line %d: duplicate key %r" % (n, key))
            out[key] = entry(m.group(1), m.group(2) or "", ind, n)
        if pos < len(rows) and rows[pos][0] > ind:
            die("line %d: unexpected indentation" % rows[pos][2])
        return out

    def seq(ind):
        nonlocal pos
        out = []
        while pos < len(rows) and rows[pos][0] == ind and (rows[pos][1].startswith("- ") or rows[pos][1] == "-"):
            _, text, n = rows[pos]
            item = text[1:].strip()
            m = re.fullmatch(r"([^:\s][^:]*?):(?:\s+(.*))?", item)
            if m and not item[:1] in ("'", '"'):
                # A mapping item: its first key sits on the dash line, the rest two columns in.
                rows[pos] = (ind + 2, item, n)
                out.append(mapping(ind + 2))
            else:
                pos += 1
                out.append(scalar(item, n) if item else entry("", "", ind, n))
        return out

    doc = block(rows[0][0])
    if pos != len(rows):
        die("line %d: content after the document" % rows[pos][2])
    return doc


def main():
    if len(sys.argv) != 3:
        die("usage: mlyaml.py <motion_list.yml> <out.json>")
    doc = parse(open(sys.argv[1], encoding="utf-8").readlines())
    if not isinstance(doc, dict) or set(doc) != {"motion_path", "list"} or not isinstance(doc["list"], dict):
        die("%s is not a motion list (top level keys %r)" % (sys.argv[1], sorted(doc) if isinstance(doc, dict) else doc))
    want = {"game_script", "flags", "blend_frames", "animations", "scripts", "extra"}
    for kind, motion in doc["list"].items():
        if not isinstance(motion, dict) or set(motion) != want:
            die("motion %s has fields %r, not %r" % (kind, sorted(motion) if isinstance(motion, dict) else motion, sorted(want)))
        for a in motion["animations"]:
            if set(a) != {"name", "unk"}:
                die("motion %s has an animation with fields %r" % (kind, sorted(a)))
    with open(sys.argv[2], "w", encoding="utf-8", newline="") as fh:
        json.dump(doc, fh)
    print("  %s: %d motion(s), motion_path %s" % (sys.argv[1], len(doc["list"]), doc["motion_path"]))


main()
