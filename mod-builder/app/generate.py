"""A custom character, generated from its spec: the ARCropolis mod tree, the moveset plugin crate,
and the roster row the roster owner registers.

    python -I mod-builder/app/generate.py <spec.json>        # -> work/builder/out/<id>/

WHAT A CHARACTER IS, and why it is built this way: exactly what George is (tools/george-slot.py).
An ADDED costume range on a host fighter (c120-c127 and up), a moveset plugin whose every agent is
gated to that range, and a roster row with its own stats in the one plugin that may patch the
character select screen. The pieces, each from the project's own proven tool or rule:

  slot files    tools/gen-config.py declares the added costumes; colour K wears the host's
                costume K; portraits are the host's, shared (no art is shipped)
  moves         each slot's source scripts, verbatim from vendor/SSBU-Dumped-Scripts, under the
                HOST's script names (tools/gen-moves.sh's rule), with the source's own namespace
                constants stripped (tools/reach deforeign's rule), effects kept to `sys_*`
                (ADR 0002's default), and `top`-anchored boxes scaled by source/host scale
                (tools/reach topscale's arithmetic)
  animations    the source's own .nuanmb (ADR 0003): `Rot` scaled by source/host scale and every
                track for a bone the host lacks trimmed (tools/anim-dropin.sh's two passes)
  motion list   the host's own list for the slot, each ported motion carrying the source's flags
                and timing (tools/motion-patch's rule: flags and `extra` only), new motions
                synthesised, written through motion_lib (mlfromjson)
  row + stats   roster/<name_id>.json, read at boot by the roster owner (Rat of Doom's plugin,
                charaslot + stats): the row, its costumes, and every stat that differs from the host

WHAT IS NOT GENERATED, and the output says so per slot: class-3 specials (own status machine;
PLAN.md "the hard class") keep the host's move; articles are stripped (ADR 0004's default);
the source's fighter effects and sounds are dropped (their archives are not resident).
"""
import hashlib
import functools
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import catalog
import needs  # noqa: E402
import gamedb  # noqa: E402

OUT_ROOT = os.path.join(ROOT, "work", "builder", "out")
DUMP = os.path.join(ROOT, "vendor", "SSBU-Dumped-Scripts", "smashline")
SSBH = os.path.join(ROOT, "vendor", "ssbh_lib", "ssbh_data_json.exe")
ML_TO = os.path.join(ROOT, "tools", "motion-patch", "target", "release", "mltojson.exe")
ML_FROM = os.path.join(ROOT, "tools", "motion-patch", "target", "release", "mlfromjson.exe")
RAT_PLUGIN = os.path.join(ROOT, "pikachu-moveset", "plugin")
GEN_CONFIG = os.path.join(ROOT, "tools", "gen-config.py")
SSBU_PY = os.path.join(ROOT, "tools", "ssbu.py")
BINDING_CHECK = os.path.join(ROOT, "tools", "check-plugin-binding.py")
VLMERGE = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "vlmerge.exe")
VLKEYS = os.path.join(ROOT, "tools", "prc-tool", "target", "release", "vlkeys.exe")
# What a character added to its host's vl.prc, beside its generated tree: deploy.py merges every
# active character's additions on one host into the one vl.prc the card can hold for it.
VL_ADDS = "vl-adds.json"

# Rows that already exist on the card, which a new character must not collide with.
FIXED_ROWS = [
    {"name_id": "ratofdoom", "host": "pikachu", "costumes": list(range(120, 128)), "name": "Rat of Doom"},
    {"name_id": "george", "host": "diddy", "costumes": list(range(120, 128)), "name": "George"},
]

# Every fighter's constant namespace: a statement naming FIGHTER_<NS>_ for a source fighter is that
# fighter's own machinery (articles, instance work ids), and its ids collide on the host.
NAMESPACES = sorted({f.upper() for f in catalog.FIGHTERS} | {"POPO", "NANA", "PTRAINER", "MIIFIGHTER", "MIISWORDSMAN", "MIIGUNNER"},
                    key=len, reverse=True)


def h40(s):
    return (len(s) << 32) | zlib.crc32(s.lower().encode())


def hx(s):
    return "0x%010x" % h40(s)


class Report:
    def __init__(self):
        self.lines = []
        self.slots = {}
        self.warnings = []

    def say(self, msg):
        self.lines.append(msg)

    def slot(self, slot, **kw):
        self.slots.setdefault(slot, {}).update(kw)

    def warn(self, slot, msg):
        self.slots.setdefault(slot, {}).setdefault("warnings", []).append(msg)


# ---- the spec ----------------------------------------------------------------------------------

def slugify(name):
    s = re.sub(r"[^a-z0-9]+", "", name.lower())
    return s or "custom"


# Fields that change nothing the generator writes: editing them does not make a tree stale.
COSMETIC = ("notes", "tags", "color", "id", "stat_like")


def spec_digest(spec):
    """What a generated tree was made from: deploy and the GUI compare it with the spec as saved now,
    so a tree generated before the last edit is never shipped as if it were current."""
    keep = {k: v for k, v in spec.items() if not k.startswith("_") and k not in COSMETIC}
    return hashlib.sha1(json.dumps(keep, sort_keys=True).encode("utf-8")).hexdigest()


def generator_digest():
    """The generator's own source -- this file, needs.py and the Rust templates: a quarantine recorded
    by another version of it is retried, and Make mod remakes a character made by another."""
    h = hashlib.sha1(open(os.path.abspath(__file__), "rb").read())
    for p in [os.path.join(HERE, "needs.py")] + sorted(os.path.join(HERE, "templates", x) for x in os.listdir(os.path.join(HERE, "templates"))):
        if os.path.isfile(p):
            h.update(open(p, "rb").read())
    return h.hexdigest()[:16]


def load_quarantine(qpath):
    """The scripts the last build of THIS generator could not compile. A list (the old format) or a
    record from another generator version is stale: a since-fixed gap gets its script back."""
    try:
        q = json.load(open(qpath, encoding="utf-8"))
    except (OSError, ValueError):
        return set()
    if isinstance(q, dict) and q.get("generator") == generator_digest():
        return set(q.get("scripts") or [])
    return set()


def save_quarantine(qpath, scripts):
    json.dump({"generator": generator_digest(), "scripts": sorted(scripts)}, open(qpath, "w", encoding="utf-8"), indent=1)


def existing_rows(exclude_id=None):
    rows = list(FIXED_ROWS)
    chars = os.path.join(ROOT, "work", "builder", "characters")
    if os.path.isdir(chars):
        for f in sorted(os.listdir(chars)):
            if f.endswith(".json"):
                try:
                    s = json.load(open(os.path.join(chars, f), encoding="utf-8"))
                except ValueError:
                    continue
                if s.get("id") == exclude_id:
                    continue
                try:
                    b, n = int(s.get("base") or 0), int(s.get("colours") or 0)
                except (TypeError, ValueError):
                    continue
                rows.append({"name_id": s.get("name_id"), "host": s.get("host"), "name": s.get("name"),
                             "costumes": list(range(b, b + n))})
    return rows


# The game's own character-select entries (ui_chara_db), whose names a generated row must not take.
UI_CHARA_DUMP = os.path.join(ROOT, "work", "george", "ui_chara_db.dump.txt")
_VANILLA = None


def vanilla_ids(db):
    """Every name the game itself uses for a fighter or a CSS entry: a name_id among them would
    rename that fighter's own labels (nam_chr1_00_<id>) and collide with its ui_chara hash."""
    global _VANILLA
    if _VANILLA is None:
        names = set(catalog.FIGHTERS)
        if os.path.isfile(UI_CHARA_DUMP):
            names |= set(re.findall(r"ui_chara_([a-z0-9_]+)", open(UI_CHARA_DUMP, encoding="utf-8", errors="replace").read()))
        _VANILLA = names
    return _VANILLA | {f["id"] for f in db["fighters"]}


# The host's own CSS entry where the fighter kind and the ui_chara differ (ui_chara_db has
# ui_chara_ice_climber and ui_chara_element, and no ui_chara_popo, _nana, _eflame or _elight).
HOST_UI_CHARA = {"popo": "ice_climber", "nana": "ice_climber", "eflame": "element", "elight": "element"}

SPEC_SHAPES = (("moves", dict), ("options", dict), ("stats", dict), ("motion", dict), ("tags", list))


def validate(spec, db):
    """Problems that stop generation, and warnings that do not. Shared with the GUI's live check."""
    errors, warnings = [], []
    if not isinstance(spec, dict):
        return ["the character is not a JSON object"], warnings
    # An imported spec is untrusted: each part has the shape the generator reads, or it stops here.
    for key, typ in SPEC_SHAPES:
        if spec.get(key) is not None and not isinstance(spec[key], typ):
            errors.append("'%s' must be a %s" % (key, "list" if typ is list else "set of name: value pairs"))
    for key in ("host", "name", "name_id"):
        if spec.get(key) is not None and not isinstance(spec[key], str):
            errors.append("'%s' must be text" % key)
    if errors:
        return errors, warnings
    fighters = {f["id"]: f for f in db["fighters"]}
    host = spec.get("host")
    if host not in fighters:
        errors.append("pick a host fighter")
        return errors, warnings
    h = fighters[host]
    if h["host"] == "refused":
        errors.append("%s cannot host a character: %s" % (h["name"], h["host_note"]))
    elif h["host"] == "caveat":
        warnings.append("%s as host: %s" % (h["name"], h["host_note"]))
    name_id = spec.get("name_id") or ""
    if not re.fullmatch(r"[a-z][a-z0-9]{1,23}", name_id):
        errors.append("the name id must be 2-24 lowercase letters/digits, starting with a letter")
    elif name_id in vanilla_ids(db):
        errors.append("the name id '%s' is the game's own (a fighter or a character-select entry): "
                      "it would rename that fighter on the select screen; pick another" % name_id)
    name = spec.get("name") or ""
    if not name.strip():
        errors.append("give the character a name")
    elif len(name) > 40:
        errors.append("the name is %d characters; 40 at most" % len(name))
    elif any(ord(c) < 32 or ord(c) == 127 for c in name):
        errors.append("the name must be one line of text, without control characters")
    try:
        base, n = int(spec.get("base") or 0), int(spec.get("colours") or 0)
    except (TypeError, ValueError):
        errors.append("the costume range and colour count must be whole numbers")
        return errors, warnings
    if not 1 <= n <= 8:
        errors.append("between 1 and 8 colours")
    if base < 8 or base + n - 1 > 127:
        errors.append("costumes %d-%d are outside 8-127" % (base, base + n - 1))
    mine = set(range(base, base + n))
    for row in existing_rows(spec.get("id")):
        if row["name_id"] == name_id:
            errors.append("the name id '%s' is already %s's" % (name_id, row.get("name") or row["name_id"]))
        if row["host"] == host and mine & set(row["costumes"]):
            errors.append("costumes %s on %s are already %s's (it uses %d-%d)" % (
                sorted(mine & set(row["costumes"]))[:3], h["name"], row.get("name") or row["name_id"],
                min(row["costumes"]), max(row["costumes"])))
    moves = db["moves"]
    for slot, src in (spec.get("moves") or {}).items():
        if not src or src == host:
            continue
        if slot not in catalog.SLOT_BY_ID:
            errors.append("unknown slot '%s' in the moves" % slot)
            continue
        if not isinstance(src, str) or src not in moves or slot not in moves[src]:
            errors.append("%s has no %s" % (fighters.get(src, {}).get("name", src) if isinstance(src, str) else src,
                                            catalog.SLOT_BY_ID[slot][1]))
            continue
        if fighters.get(src, {}).get("source") == "refused":
            errors.append("%s: %s's moves cannot be ported (%s)" % (catalog.SLOT_BY_ID[slot][1], fighters[src]["name"],
                                                                   "its moveset is built per Mii, not one fixed set"
                                                                   if src.startswith("mii") else "not a playable fighter"))
            continue
        m = moves[src][slot]
        o = spec.get("options") or {}
        if m["klass"] == 3:
            warnings.append("%s: %s's is a status machine (class 3); %s" % (
                catalog.SLOT_BY_ID[slot][1], fighters[src]["name"],
                "it runs natively if it qualifies (the build report says), or the host keeps its own"
                if o.get("native_specials") else "the host keeps its own"))
        if m["articles"]:
            warnings.append("%s: %s's uses %s, %s" % (
                catalog.SLOT_BY_ID[slot][1], fighters[src]["name"], ", ".join(a.split("_ARTICLE_")[-1].lower() for a in m["articles"]),
                "cloned if its audit allows (the build report says), or stripped" if o.get("clone_articles") else "which is stripped"))
    opts = spec.get("options") or {}
    for k, lo, hi in (("damage_mul", 0.1, 5.0), ("kbg_mul", 0.1, 5.0)):
        v = opts.get(k, 1.0)
        if not isinstance(v, (int, float)) or isinstance(v, bool) or not lo <= v <= hi:
            errors.append("%s must be between %g and %g" % (k.replace("_", " "), lo, hi))
    if errors:
        return errors, warnings
    if opts.get("damage_mul", 1.0) != 1.0 or opts.get("kbg_mul", 1.0) != 1.0:
        warnings.append("ported moves' damage x%g and knockback growth x%g: not the sources' own numbers any more"
                        % (opts.get("damage_mul", 1.0), opts.get("kbg_mul", 1.0)))
    if opts.get("scale_hitboxes", True) is False:
        warnings.append("size correction is off: each ported move keeps its source's world reach, so a big source on a small host reaches past the body")
    mtypes = {f["name"]: f["type"] for f in db.get("motion", {}).get("fields", [])}
    for k, v in (spec.get("motion") or {}).items():
        if k not in mtypes:
            errors.append("unknown dodge stat %s" % k)
        elif not isinstance(v, (int, float)) or isinstance(v, bool):
            errors.append("%s must be a number" % k)
    stats = spec.get("stats") or {}
    types = {f["name"]: f["type"] for f in db["stats"]["fields"]}
    for k, v in stats.items():
        if k not in types:
            errors.append("unknown stat %s" % k)
        elif types[k] == "float" and not isinstance(v, (int, float)):
            errors.append("%s must be a number" % k)
        elif types[k] == "int" and (not isinstance(v, int) or isinstance(v, bool)):
            errors.append("%s must be a whole number" % k)
        elif types[k] == "bool" and not isinstance(v, bool):
            errors.append("%s must be true or false" % k)
    for group in catalog.STAT_GROUPS:
        if group[2] and any(f in stats for f in group[1]):
            touched = [f for f in group[1] if f in stats]
            if len(touched) < len([f for f in group[1] if f in types]):
                warnings.append("%s: %s" % (group[0], catalog.COUPLED[group[2]]))
    return errors, warnings


# ---- ACMD --------------------------------------------------------------------------------------

def extract_fn(text, name):
    """The full text of `unsafe extern "C" fn <name>(...) { ... }` from a dump file, or None."""
    m = re.search(r'^unsafe extern "C" fn %s\(' % re.escape(name), text, re.M)
    if not m:
        return None
    i = text.index("{", m.end())
    depth, j = 0, i
    while j < len(text):
        c = text[j]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return text[m.start():j + 1]
        j += 1
    return None


def body_lines(fn_text):
    """The lines between the signature and the closing brace. Trailing whitespace first: the loop
    restorer's output ends in a newline, and keeping it left the closing brace in the body."""
    lines = fn_text.rstrip().split("\n")
    return lines[1:-1]


# Modules only one fighter has: called on another fighter's object they reach nothing that exists.
OWN_MODULES = {"InkPaintModule": "inkling"}


def foreign(line, host, keep=()):
    # FighterSpecializer_<Fighter>:: reads and writes that fighter's own module layout; run on
    # another fighter's object it is a wild access, not a port.
    if re.search(r"\bFighterSpecializer_[A-Za-z]+::", line):
        return True
    for module, owner in OWN_MODULES.items():
        if owner != host and re.search(r"\b%s::" % module, line):
            return True
    for ns in NAMESPACES:
        # The host's own constants are its own; so are a NATIVE slot's source's (keep), whose
        # status code runs here and reads the flags its scripts set (Mario's SPECIAL_HI_FLAG_CAPPY).
        if ns == host.upper() or ns in keep:
            continue
        if re.search(r"\bFIGHTER_%s_" % ns, line) or re.search(r"\bWEAPON_%s_" % ns, line):
            return True
    return False


BARE_FLAG = re.compile(r"^\s*WorkModule::is_flag\(agent\.module_accessor,\s*(\*[A-Z0-9_]+)\);\s*$")
LOST_IF = re.compile(r"^(\s*)if\(methodlib::L2CValue::operator==\(lib::L2CValueconst&\)const\(false, (true|false)\)\)\{\s*$")


def rebuild_flag_conditions(lines):
    """A flag test whose `if` the dump lost, put back. The dumps print `if is_flag(X) { ... }` as the
    read alone, then the comparison with the read's value as a placeholder and the constant it is
    compared with: `if(methodlib::L2CValue::operator==(...)const(false, true)){` -- true for "set",
    false for "clear" (Inkling's forward smash: 14 and 16 damage with ink, 12 without). 794 + 737 of
    them across the dumps; as residue each was dropped with its block and its else."""
    out, i = [], 0
    while i < len(lines):
        m, n = BARE_FLAG.match(lines[i]), LOST_IF.match(lines[i + 1]) if i + 1 < len(lines) else None
        if m and n:
            out.append("%sif %sWorkModule::is_flag(agent.module_accessor, %s) {" % (n.group(1), "" if n.group(2) == "true" else "!", m.group(1)))
            i += 2
            continue
        out.append(lines[i])
        i += 1
    return out


OWN_READ = re.compile(r"WorkModule::(is_flag|get_int|get_int64|get_float)\(agent\.module_accessor,\s*\*((?:FIGHTER|WEAPON)_([A-Z0-9]+)_[A-Z0-9_]+)\)")
CONST_REF = re.compile(r"\*((?:FIGHTER|WEAPON)_([A-Z0-9]+)_[A-Z0-9_]+)\b")


def fold_own_state(line, host, keep=()):
    """A condition on the source fighter's own state, read as what it is on this body: nothing here
    sets the source's own flags and numbers, so they hold their starting values, false and 0.
    Joker's jab branches on whether Arsene is out, Fox's forward-air landing on a status flag of his
    own AttackAir: the strip dropped both branches of each, and the landing hit with them, where the
    branch for false is the move as it plays without the system. Only on condition lines; the
    constants a folded read is compared with become their numbers. Returns (line, folds)."""
    st = line.lstrip()
    if not re.match(r"(?:\}\s*)?(?:else\s+)?(?:if|while)\b", st):
        return line, 0
    mine = lambda ns: ns == host.upper() or ns in keep or ns not in NAMESPACES
    n = 0

    def read(m):
        nonlocal n
        if mine(m.group(3)):
            return m.group(0)
        n += 1
        return {"is_flag": "false", "get_float": "0.0"}.get(m.group(1), "0")
    line = OWN_READ.sub(read, line)
    if n:
        c = needs.consts()
        line = CONST_REF.sub(lambda m: str(c[m.group(1)]) if not mine(m.group(2)) and m.group(1) in c else m.group(0), line)
    return line, n


def binding_sigs(module):
    """{function: (params after the accessor, return type)} of one lua_bind module, exact types,
    read from skyline-smash's cpp.rs at the pinned revision (binding_params has the short names)."""
    binding_params()
    lock = open(os.path.join(RAT_PLUGIN, "Cargo.lock"), encoding="utf-8").read()
    m = re.search(r'name = "skyline_smash"\nversion = "[^"]+"\nsource = "git\+[^#]+#([0-9a-f]{7})', lock)
    git = os.path.join(os.path.expanduser("~"), ".cargo", "git", "checkouts")
    src = next((os.path.join(git, d, m.group(1), "src", "cpp.rs") for d in os.listdir(git)
                if m and d.startswith("skyline-smash-") and os.path.isdir(os.path.join(git, d, m.group(1)))), None)
    text = open(src, encoding="utf-8", errors="replace").read()
    start = text.index("pub mod %s {" % module)
    nxt = text.find("\n            pub mod ", start + 10)
    seg = text[start:nxt if nxt > 0 else len(text)]
    out = {}
    for fm in re.finditer(r"pub fn ([a-z0-9_]+)\(\s*([^)]*)\)\s*(?:->\s*([^;]+))?;", seg):
        params = [x.split(":", 1)[1].strip() for x in fm.group(2).split(",") if ":" in x]
        if params and "BattleObjectModuleAccessor" in params[0]:
            out[fm.group(1)] = (params[1:], (fm.group(3) or "()").strip())
    return out


GUARD_CORE = {"generate_article", "generate_article_enable", "is_exist", "remove_exist"}


# What each call the item route covers (needs.ITEM_ROUTE_CALLS) does for an item instead: it can be
# made while the fighter holds nothing; making it is having it (the ItemModule call Training
# Modpack and the community use to give a fighter an item).
ITEM_ROUTE = {
    "is_generatable": ("Some(_)", "!ItemModule::is_have_item(boma, 0)"),
    "generate_article_have_item": ("Some(kind)", "ItemModule::have_item(boma, smash::app::ItemKind(kind), 0, 0, false, false)"),
}


def article_hooks(enabled, used=(), router="crate::native::article(boma, a0)", prefix="art_", item_route=False, probe=False):
    """native_articles.rs: one hook per ArticleModule call that takes an article id, translating
    the id inside a native status (the source's number -> its clone, or nothing for one not
    cloned) and passing everything else through. Generated from the bindings' own signatures, so
    every call the source's compiled code can make with its article number is covered. A call with
    a phx::Vector3f by value is left alone: skyline_smash's 12-byte Vector3f is not the game's 16
    (memory: ssbu-phx-vector3f-16-bytes)."""
    def rust(t):
        return t.replace("root::", "smash::").replace("libc::", "skyline::libc::")
    lines = ["// @generated by mod-builder/app/generate.py from skyline-smash's ArticleModule bindings.",
             "use smash::app::{lua_bind::*, BattleObjectModuleAccessor};", ""]
    names = []
    if enabled:
        for fn, (params, ret) in sorted(binding_sigs("ArticleModule").items()):
            if not params or params[0] != "libc::c_int" or any("Vector3f" in p and not p.startswith("*") for p in params + [ret]):
                continue
            # ONLY THE CALLS THE NATIVE MOVES MAKE, and the four that create or find an article: the
            # hooks' pass-through runs for every fighter's article calls, so an unneeded one is
            # only risk.
            if fn not in GUARD_CORE and fn not in used:
                continue
            args = ", ".join("a%d: %s" % (i, rust(t)) for i, t in enumerate(params))
            call = ", ".join(["id"] + ["a%d" % i for i in range(1, len(params))])
            passthru = ", ".join("a%d" % i for i in range(len(params)))
            rt = rust(ret)
            default = {"()": "()", "bool": "false", "f32": "0.0", "u64": "*smash::lib::lua_const::BATTLE_OBJECT_ID_INVALID as u64" if fn.startswith("generate")
                       else "0"}.get(rt, "0 as %s" % rt if rt in ("i32", "u32", "u64", "i64", "skyline::libc::c_int", "skyline::libc::c_uint") else None)
            if rt.startswith("*"):
                default = "std::ptr::null_mut()" if "mut" in rt else "std::ptr::null()"
            if default is None:
                continue
            names.append(HOOK_PREFIX + prefix + fn)
            lines += ["#[skyline::hook(replace = ArticleModule::%s)]" % fn,
                      "unsafe fn %s%s%s(boma: *mut BattleObjectModuleAccessor, %s)%s {" % (HOOK_PREFIX, prefix, fn, args, "" if rt == "()" else " -> %s" % rt)]
            if item_route and fn in ITEM_ROUTE:
                # The item an article id makes instead (needs.native_plan, the item route).
                lines += ["    if let %s = crate::native::item(boma, a0) {" % ITEM_ROUTE[fn][0],
                          "        return %s;" % ITEM_ROUTE[fn][1], "    }"]
            # What a clone's first generates became, and what the engine answered (articles.rs,
            # `spawned`): the evidence, after a hardware test, that the spawn was asked for at all.
            spawn_probe = probe and fn.startswith("generate") and rt == "u64"
            lines += ["    match %s {" % router,
                      "        None => original!()(boma, %s)," % passthru,
                      ("        Some(Some(id)) => { let r = original!()(boma, %s); crate::articles::spawned(\"%s\", a0, id, r); r }" % (call, fn))
                      if spawn_probe else "        Some(Some(id)) => original!()(boma, %s)," % call,
                      "        Some(None) => %s," % default,
                      "    }", "}", ""]
    lines += ["pub fn install() {"]
    if names:
        lines.append("    skyline::install_hooks!(%s);" % ", ".join(names))
    lines += ["}", ""]
    return "\n".join(lines)


def native_script(src, name, host_bones, sq, ratio=1.0, opts=None):
    """The offset of the source's own compiled script `name` in its module, or None when the module
    does not register it or it uses a bone the host lacks (the dumped port re-anchors those).

    Or when it is a game script with hitboxes and the bodies differ in size: the compiled script
    sets the source's own numbers, and the game scales a `top` box's offsets and every box's radius
    by the body's size, so on Fox (1.08) Marth's (0.95) Dancing Blade reached 14% past his sword.
    The dumped port's boxes are rescaled (fix_attack, tools/reach's topscale rule)."""
    cat = name.split("_", 1)[0]
    addr = needs.acmd_map(src).get((cat, int(hx(name), 16)))
    if addr is None:
        return None
    bones = set()
    if cat == "game":
        bones = {b for (b,) in sq.execute("select distinct bone from hitboxes where fighter=? and agent=? and script=?", (src, src, name)) if b}
    elif cat == "effect":
        bones = {b for (b,) in sq.execute("select distinct bone from effects where fighter=? and agent=? and script=?", (src, src, name)) if b}
    if any(b.lower() != "top" and b.lower() not in host_bones for b in bones):
        return None
    if cat == "game" and bones and abs(ratio - 1.0) > 0.02 and (opts or {}).get("scale_hitboxes", True):
        return None
    return addr - needs.NRO_BASE


def native_keep(src, need):
    """The constant namespaces a natively ported move's scripts keep: the source's own, and the one
    its statuses are registered under (an echo's are its base's: Lucina's are MARTH_)."""
    keep = {src.upper()}
    for st in need.get("statuses", []):
        m = re.match(r"^FIGHTER_([A-Z0-9]+)_STATUS_KIND_", st.get("kind") or "")
        if m:
            keep.add(m.group(1))
    return keep


def strip_statements(lines, drop):
    """Drop every line `drop` says to, a whole block when its opening line is dropped, then every
    `if ... {` block left empty -- deforeign's two rules."""
    out = []
    skip_depth = None
    depth = 0
    dropped_block = False
    # A DROPPED `let` TAKES ITS USES WITH IT: Lucario's down air binds `speed_y` from his own
    # instance work, which is stripped, and the SET_SPEED_EX after it named a variable no longer
    # there (selftest --build --seed 71).
    gone = set()

    def uses_gone(line):
        return any(re.search(r"(?<![A-Za-z0-9_.])%s(?![A-Za-z0-9_])" % re.escape(v), line) for v in gone)

    for line in lines:
        opens, closes = line.count("{"), line.count("}")
        if skip_depth is not None:
            depth += opens - closes
            if depth <= skip_depth:
                skip_depth = None
                dropped_block = True
            continue
        # AN ELSE WHOSE IF WAS DROPPED goes with it: kept alone it is `else {` after nothing.
        if dropped_block and line.lstrip().startswith("else"):
            if opens > closes:
                skip_depth = depth
                depth += opens - closes
            continue
        dropped_block = False
        if drop(line) or (gone and uses_gone(line)):
            let = re.match(r"^\s*let\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\b", line)
            if let:
                gone.add(let.group(1))
            if opens > closes:
                skip_depth = depth
                depth += opens - closes
                continue
            continue
        depth += opens - closes
        out.append(line)
    # Cascade: remove empty `if/else/for {` ... `}` pairs until none remain.
    changed = True
    while changed:
        changed = False
        for i in range(len(out) - 1):
            if re.search(r"\{\s*$", out[i]) and re.match(r"^\s*\}\s*$", out[i + 1]) and not out[i].lstrip().startswith("unsafe"):
                if re.match(r"^\s*\}\s*else", out[i]) or out[i].lstrip().startswith("else"):
                    continue
                if i + 2 < len(out) and out[i + 2].lstrip().startswith("else"):
                    continue
                del out[i:i + 2]
                changed = True
                break
    return out


# The box macros and where their geometry sits, after the agent argument: (bone, size, offsets lo..hi).
# tools/reach/src/bin/topscale.rs's SHAPES, one lower because the agent is not counted here.
#   ATTACK(agent, id, part, bone, damage, angle, kbg, fkb, bkb, size, x, y, z, x2, y2, z2, ...)
#   CATCH (agent, id,       bone, size, x, y, z, x2, y2, z2, status, collision_mask)
#   SEARCH(agent, id, part, bone, size, x, y, z, x2, y2, z2, ...)
SHAPES = {"ATTACK": (2, 8, 9, 14), "CATCH": (1, 2, 3, 8), "SEARCH": (2, 3, 4, 9)}
BOX = re.compile(r'(macros::(ATTACK|CATCH|SEARCH)\(agent,\s*)(.*)(\);\s*)$')


def split_args(s):
    # Braces too: a struct literal argument (`&Vector3f{x: -1.0, y: 0.0, z: 0.0}`) has commas of its
    # own, and splitting on them made Mii Gunner's forward-air recoil look like four arguments to a
    # two-argument binding, which dropped it (2026-10-21).
    args, depth, cur = [], 0, ""
    for c in s:
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if c == "," and depth == 0:
            args.append(cur.strip())
            cur = ""
        else:
            cur += c
    if cur.strip():
        args.append(cur.strip())
    return args


def scale_num(a, r):
    """A scaled argument, still a float literal: `0` where the macro wants f32 does not compile."""
    try:
        v = float(a)
    except ValueError:
        return a
    t = ("%.4f" % (v * r)).rstrip("0")
    return t + "0" if t.endswith(".") else t


def scale_arg(a, r):
    if a == "None":
        return a
    if a.startswith("Some(") and a.endswith(")"):
        return "Some(%s)" % scale_num(a[5:-1], r)
    return scale_num(a, r)


SKELETON_CACHE = os.path.join(ROOT, "work", "builder", "skel")


@functools.lru_cache(maxsize=None)
def skeleton(fighter):
    """{bone (lowercase): (parent bone or None, its 4x4 bind transform to its parent's frame)} of the
    fighter's body, from its model.nusktb (ssbh_data_json, cached in work/builder/skel), or {}."""
    out = os.path.join(SKELETON_CACHE, "%s.json" % fighter)
    if not os.path.isfile(out):
        src = os.path.join(gamedb.EXTRACTED, "fighter", fighter, "model", "body", "c00", "model.nusktb")
        if not os.path.isfile(src) or not os.path.isfile(SSBH):
            return {}
        os.makedirs(SKELETON_CACHE, exist_ok=True)
        subprocess.run([SSBH, src, out], capture_output=True)
        if not os.path.isfile(out):
            return {}
    try:
        bones = json.load(open(out, encoding="utf-8"))["bones"]
    except (OSError, ValueError, KeyError):
        return {}
    return {b["name"].lower(): (bones[b["parent_index"]]["name"].lower() if b.get("parent_index") is not None else None,
                                b["transform"]) for b in bones}


def reanchor(src, bone, host_bones):
    """(the nearest ancestor of `bone` in the SOURCE's skeleton that the host has, the transform from
    the bone's frame to it), or None. A box on a bone the host lacks belongs where that bone sits:
    Marth's Sword1 is HaveR's child with a rotation of its own, so its offsets kept unchanged under
    haver pointed the box the wrong way, and Mythra's sword boxes fell to `top`, the fighter's
    origin (2026-10-22)."""
    sk = skeleton(src) if src else {}
    b = bone.lower()
    if b not in sk:
        return None
    m = [[1.0 if i == j else 0.0 for j in range(4)] for i in range(4)]
    while b in sk:
        parent, t = sk[b]
        # Row vectors, as the file stores them (the translation is the last row): p_parent = p . T.
        m = [[sum(m[i][k] * t[k][j] for k in range(4)) for j in range(4)] for i in range(4)]
        if parent is None:
            return None
        if parent in host_bones:
            return parent, m
        b = parent
    return None


def carry(m, xyz):
    """A point in a bone's frame, in its ancestor's (row vector times `m`)."""
    v = list(xyz) + [1.0]
    return [sum(v[k] * m[k][j] for k in range(4)) for j in range(3)]


def num_arg(a):
    """(the float an argument is, its wrapper) for "1.5", "-2.0" or "Some(3.0)", else None."""
    t = a.strip()
    wrap = None
    mm = re.fullmatch(r"Some\((.*)\)", t)
    if mm:
        t, wrap = mm.group(1).strip(), "Some"
    try:
        return float(t), wrap
    except ValueError:
        return None


def fmt_num(v, wrap):
    txt = "%.4f" % v
    return "Some(%s)" % txt if wrap == "Some" else txt


def fix_attack(line, ratio, bones, rep, slot, opts=None, src=None):
    """One box, for the host's body: tools/reach topscale's arithmetic, a bone the host lacks
    substituted, and the character's own damage and knockback-growth multipliers.

    THE SIZE RULE IS topscale's, which the Pikachu port measured in game: a `top`-anchored box has
    its radius AND offsets scaled by source/host scale (top is the fighter's origin, so nothing the
    animation does reaches it); a bone-anchored box has its RADIUS scaled (SCALE_BONE_RADII) and its
    offsets left alone, because the animation's scaled Rot already carries them."""
    opts = opts or {}
    ab = re.search(r"(macros::ATTACK_ABS\(agent,\s*)(.*)(\);\s*)$", line)
    if ab:
        # A throw's or a pummel's fixed box: no geometry, but the same damage and growth knobs
        # (smash_script: kind, id, damage, angle, kbg, ...).
        args = split_args(ab.group(2))
        if len(args) > 4:
            dmg_mul = float(opts.get("damage_mul", 1.0) or 1.0)
            if abs(dmg_mul - 1.0) > 1e-6:
                args[2] = scale_num(args[2], dmg_mul)
            kbg_mul = float(opts.get("kbg_mul", 1.0) or 1.0)
            if abs(kbg_mul - 1.0) > 1e-6 and re.fullmatch(r"-?\d+", args[4]):
                args[4] = str(int(round(int(args[4]) * kbg_mul)))
            return line[:ab.start()] + ab.group(1) + ", ".join(args) + ab.group(3)
        return line
    m = BOX.search(line)
    if not m:
        return line
    call = m.group(2)
    bone_i, size_i, lo, hi = SHAPES[call]
    args = split_args(m.group(3))
    if len(args) <= hi:
        return line
    if call == "ATTACK":
        dmg_mul = float(opts.get("damage_mul", 1.0) or 1.0)
        if abs(dmg_mul - 1.0) > 1e-6:
            args[3] = scale_num(args[3], dmg_mul)
        kbg_mul = float(opts.get("kbg_mul", 1.0) or 1.0)
        if abs(kbg_mul - 1.0) > 1e-6 and re.fullmatch(r"-?\d+", args[5]):
            args[5] = str(int(round(int(args[5]) * kbg_mul)))
    if not opts.get("scale_hitboxes", True):
        ratio = 1.0
    bm = re.match(r'Hash40::new\("([^"]+)"\)', args[bone_i])
    if not bm:
        return line[:m.start()] + m.group(1) + ", ".join(args) + m.group(4)
    bone = bm.group(1)
    if bone != "top" and bones and bone.lower() not in bones:
        anc = reanchor(src, bone, bones)
        ends = [args[lo:lo + 3], args[lo + 3:lo + 6]]
        parsed = [[num_arg(a) for a in e] for e in ends]
        if anc and all(p is not None for p in parsed[0]):
            sub, mat = anc
            for k, e in enumerate(parsed):
                if all(p is not None for p in e):
                    moved = carry(mat, [p[0] for p in e])
                    for i in range(3):
                        args[lo + 3 * k + i] = fmt_num(moved[i], e[i][1])
            rep.warn(slot, "%s bone '%s' is not on the host; anchored to its ancestor '%s', its offsets carried "
                           "through %s's bind pose" % (call.lower(), bone, sub, src))
        else:
            sub = substitute_bone(bone, bones)
            rep.warn(slot, "%s bone '%s' is not on the host; anchored to '%s' instead" % (call.lower(), bone, sub))
        args[bone_i] = 'Hash40::new("%s")' % sub
        bone = sub
    if abs(ratio - 1.0) > 1e-4:
        args[size_i] = scale_arg(args[size_i], ratio)
        if bone == "top":
            for i in range(lo, hi + 1):
                args[i] = scale_arg(args[i], ratio)
    return line[:m.start()] + m.group(1) + ", ".join(args) + m.group(4)


def substitute_bone(bone, bones):
    b = bone.lower()
    for cand in (re.sub(r"\d+$", "", b), b.replace("1", ""), {"sword": "haver", "sword1": "haver", "swordl": "havel",
                 "stick": "haver", "kneer": "legr", "kneel": "legl", "toer": "footr", "toel": "footl",
                 "fingerr": "handr", "fingerl": "handl"}.get(b, "")):
        if cand and cand in bones:
            return cand
    for side in ("r", "l"):
        if b.endswith(side):
            for cand in ("hand" + side, "have" + side, "arm" + side, "leg" + side, "foot" + side):
                if cand in bones:
                    return cand
    return "top"


EFFECT_CALL = re.compile(r'macros::(EFFECT[A-Z_]*|LANDING_EFFECT[A-Z_]*|FOOT_EFFECT[A-Z_]*|AFTER_IMAGE[A-Z_0-9]*|LAST_EFFECT_[A-Z_]*|LAST_PARTICLE_[A-Z_]*|EFFECT_OFF_KIND[A-Z_]*)\(')


EFFECT_ARC = os.path.join(ROOT, "work", "effects", "arc", "effect", "fighter")


def local_effect_donors():
    """Fighters whose effect archive is on this machine (work/effects/arc, pulled by arc-fetch):
    the only ones whose own effects a transplant can carry."""
    try:
        return {d for d in os.listdir(EFFECT_ARC) if os.path.isfile(os.path.join(EFFECT_ARC, d, "ef_%s.eff" % d))}
    except OSError:
        return set()


def effect_keep(line, state, donors=()):
    """Whether an effect line survives. sys_* always (ADR 0002's default); with the source-effects
    option, a donor's own effect too when its archive is local and will be transplanted; a trail
    only when its texture is local as well. LAST_* modifiers follow the spawn they modify."""
    m = EFFECT_CALL.search(line)
    if not m:
        return True
    call = m.group(1)
    names = re.findall(r'Hash40::new\("([^"]+)"\)', line)
    if call.startswith("AFTER_IMAGE"):
        texs = [n for n in names if n.startswith("tex_")]
        return bool(texs) and all(os.path.isfile(os.path.join(EFFECT_ARC, t[4:].split("_")[0], "trail", t + ".nutexb")) for t in texs) \
            and all(t[4:].split("_")[0] in donors for t in texs)
    if call.startswith("LAST_"):
        return state.get("last_kept", False)
    first = names[0] if names else ""
    kept = bool(first) and (first.startswith("sys_") or first.split("_")[0] in donors)
    if not call.startswith("EFFECT_OFF"):
        state["last_kept"] = kept
    return kept


def fix_effect_bone(line, bones, rep, slot):
    """An effect anchored to a bone the host lacks rides the nearest one it has: the second hash in
    a spawn is its joint."""
    m = EFFECT_CALL.search(line)
    if not m or m.group(1).startswith(("LAST_", "EFFECT_OFF", "AFTER_IMAGE")) or not bones:
        return line
    hs = list(re.finditer(r'Hash40::new\("([^"]+)"\)', line))
    if len(hs) < 2:
        return line
    joint = hs[1].group(1)
    if joint == "top" or joint.lower() in bones:
        return line
    sub = substitute_bone(joint, bones)
    rep.warn(slot, "effect joint '%s' is not on the host; '%s' instead" % (joint, sub))
    return line[:hs[1].start()] + 'Hash40::new("%s")' % sub + line[hs[1].end():]


SOUND_CALL = re.compile(r'macros::(PLAY_[A-Z_]*|STOP_SE[A-Z_]*|SET_PLAY_INHIVIT)\(')


def sound_keep(line):
    if not SOUND_CALL.search(line):
        return True
    names = re.findall(r'Hash40::new\("([^"]+)"\)', line)
    return not names or any(n.startswith(("se_common", "se_item", "se_stage", "vc_common")) for n in names)


# DECOMPILER RESIDUE: what the dumps print where a script is not expressible as smashline Rust --
# methodlib operator calls, raw addresses called as functions, types glued to qualifiers. The
# project met it in Piranha Plant's shots and R.O.B.'s effects (tools/extract-effects.awk). A
# statement carrying it is dropped with its block; a script that still carries any is not ported.
RESIDUE = re.compile(r"_Unwind_Resume|\bloc\.imp\b|method[a-z0-9_]*::|operator[=<>!]=?|L2CValueconst|\b0x[0-9a-f]{5,}\(|lib::L2CValue::|\bthis\b|::\$"
                     # A bare zero-argument call is a specializer call the dump lost its namespace
                     # and arguments from (Robin's `throwaway_sword();`, `battle_object();`).
                     r"|^\s*[a-z_][a-z0-9_]*\(\);\s*$"
                     # A frame or wait whose first argument is a number, not the lua state: the
                     # dump's reading of a jump table (Robin's nair: `frame(272, 608, 34);`).
                     r"|^\s*(?:frame|wait)\(\s*-?\d"
                     # An enum path printed with one colon, from a condition the dump lost its `if`
                     # around (Corrin's down-air landing: `FighterCategory:*METAMON`).
                     r"|[A-Za-z]:\*[A-Z]")


# Where the dump's call shape and skyline-smash's binding disagree, the binding's, each one read
# off the game's own code (tools/port-expressions.py carries the evidence for the first).
API_FIXES = [
    # The two-argument lua call reaches the C++ binding with 0xff as its third argument
    # (lua2cpp_gamewatch: ItemModule__set_attach_item_visibility_impl(boma, visible, 0xff)).
    (re.compile(r"ItemModule::set_attach_item_visibility\(agent\.module_accessor, (true|false)\);"),
     r"ItemModule::set_attach_item_visibility(agent.module_accessor, \1, 0xff);"),
    # A flip given as the bare lua const: smash_script's *_FLIP macros take it as i32.
    (re.compile(r"(?<![*\w])(EF_FLIP_[A-Z0-9_]+)\b"), r"*\1"),
    # VisibilityModule::set_int64 takes the two hashes as u64.
    (re.compile(r"(VisibilityModule::set_int64\(agent\.module_accessor, hash40\(\"[a-z0-9_]+\"\)) as i64, (hash40\(\"[a-z0-9_]+\"\)) as i64\)"),
     r"\1 as u64, \2 as u64)"),
    # ItemModule::use_item printed in lua order, (use, have-item work): the binding takes the work
    # first (Rosalina's down special).
    (re.compile(r"ItemModule::use_item\(agent\.module_accessor, (true|false), (\*[A-Z][A-Z0-9_]*)\)"),
     r"ItemModule::use_item(agent.module_accessor, \2, \1)"),
    # A wait whose lua state the dump printed as a bool: the same script's unrolled loop of
    # one-frame waits (Rosalina's down special, 56 of them).
    (re.compile(r"^(\s*)wait\((?:true|false), (\d+)(?:\.0)?\);"), r"\1wait(agent.lua_state_agent, \2.0);"),
    # An article target the dump printed bare: skyline-smash takes it as ArticleOperationTarget, which
    # the dump writes out for remove_exist and set_visibility_whole but not for shoot_exist (Wii Fit's
    # Sun Salutation and Dark Samus's Charge Shot, selftest --native seeds 5 and 13).
    (re.compile(r"(?<!ArticleOperationTarget\()(\*ARTICLE_OPE_TARGET_[A-Z_]+)"), r"ArticleOperationTarget(\1)"),
    # An accessor the dump names `boma` with nothing binding it: Sephiroth's scripts only (51 calls in 42
    # dumps, the One-Winged Angel checks), where the same scripts' other lines say agent.module_accessor.
    # Fixed here, before fold_own_state, so his flag reads as it starts on another body (unset).
    (re.compile(r"\(boma,"), "(agent.module_accessor,"),
]


COLOUR_READ = re.compile(r"WorkModule::get_int\(agent\.module_accessor, \*FIGHTER_INSTANCE_WORK_ID_INT_COLOR\)")


_KNOWN_MACROS = None
_ARITY = {}
_MACRO_TYPES = {}


def macro_arity(name):
    """How many arguments macros::NAME takes after the agent, from its signature in smash_script's
    (or acmd_ext's) source, or None when the signature cannot be read."""
    known_macros()
    return _ARITY.get(name)


# A macro whose body is only `clear_lua_stack(); lua_args!(...); sv_animcmd::X(agent.lua_state_agent);
# clear_lua_stack();` -> X, for raw_macro_call. Generic parameters' bounds: {macro: {letter: bound}}.
_MACRO_RAW, _MACRO_GENERIC = {}, {}
PURE_MACRO_BODY = re.compile(r"^\s*agent\.clear_lua_stack\(\);\s*lua_args!\(agent,[^;]*\);\s*sv_animcmd::([A-Za-z0-9_]+)"
                             r"\(agent\.lua_state_agent\);\s*agent\.clear_lua_stack\(\);\s*$", re.S)


def _read_arity(text):
    for m in re.finditer(r"pub (?:unsafe )?fn ([A-Za-z0-9_]+)\s*(<[^>]*>)?\s*\(", text):
        i, depth = m.end(), 1
        while i < len(text) and depth:
            depth += {"(": 1, ")": -1}.get(text[i], 0)
            i += 1
        params = [x for x in split_args(text[m.end():i - 1]) if x.strip()]
        if params and "L2CAgentBase" in params[0]:
            _ARITY.setdefault(m.group(1), len(params) - 1)
            _MACRO_TYPES.setdefault(m.group(1), [x.split(":", 1)[1].strip() if ":" in x else "" for x in params[1:]])
            if m.group(2):
                _MACRO_GENERIC.setdefault(m.group(1), dict(
                    (g.split(":", 1)[0].strip(), g.split(":", 1)[1].strip()) for g in m.group(2)[1:-1].split(",") if ":" in g))
            b = text.find("{", i)
            if b >= 0:
                j, depth = b + 1, 1
                while j < len(text) and depth:
                    depth += {"{": 1, "}": -1}.get(text[j], 0)
                    j += 1
                pure = PURE_MACRO_BODY.match(text[b + 1:j - 1])
                if pure:
                    _MACRO_RAW.setdefault(m.group(1), pure.group(1))


def known_macros():
    """Every macros::NAME the generated crate can call: smash_script's, at the commit Rat of Doom's
    Cargo.lock pins, plus the ones src/acmd_ext adds. Read from their source, not listed."""
    global _KNOWN_MACROS
    if _KNOWN_MACROS is not None:
        return _KNOWN_MACROS
    names = set()
    lock = open(os.path.join(RAT_PLUGIN, "Cargo.lock"), encoding="utf-8").read()
    m = re.search(r'name = "smash_script"\nversion = "[^"]+"\nsource = "git\+[^#]+#([0-9a-f]{7})', lock)
    roots = []
    git = os.path.join(os.path.expanduser("~"), ".cargo", "git", "checkouts")
    if os.path.isdir(git):
        for d in os.listdir(git):
            if d.startswith("smash-script-"):
                for rev in os.listdir(os.path.join(git, d)):
                    if not m or rev.startswith(m.group(1)):
                        roots.append(os.path.join(git, d, rev, "src", "macros.rs"))
    roots.append(os.path.join(RAT_PLUGIN, "src", "acmd_ext", "mod.rs"))
    for r in roots:
        if os.path.isfile(r):
            text = open(r, encoding="utf-8").read()
            names |= set(re.findall(r"pub (?:unsafe )?fn ([A-Za-z0-9_]+)", text))
            _read_arity(text)
    _KNOWN_MACROS = names
    return names


# `(agent, args...)` or a bare `(agent)`: the dumps print a macro whose arguments they lost that way.
MACRO_CALL = re.compile(r"(\bmacros::([A-Za-z0-9_]+)\(agent(?:,\s*|(?=\))))(.*)(\);\s*)$")


def fit_arity(line):
    """A macro call written with more arguments than the crate's macro takes keeps the ones it
    takes (the dumps carry trailing arguments a later game added, RUMBLE_HIT's fourth); one with
    fewer is returned as None, to be dropped."""
    m = MACRO_CALL.search(line)
    if not m:
        return line
    want = macro_arity(m.group(2))
    if want is None:
        return line
    args = split_args(m.group(3) or "")
    if len(args) == want:
        return line
    if len(args) > want:
        return line[:m.start()] + m.group(1) + ", ".join(args[:want]) + m.group(4)
    return None


UNKNOWN_CALL = re.compile(r"\bmacros::([A-Za-z0-9_]+)\(")
BINDING_CALL = re.compile(r"(?<![\w:])([A-Z][A-Za-z0-9]*(?:Module|Manager))::([a-z0-9_]+)\(")


def bad_binding_call(line):
    """A call into a binding namespace that the bindings do not have (FighterCutInManager::
    is_play_motion_camera), or a module call with another count of arguments than its binding
    takes (PostureModule::scale given three, StatusModule::prev_status_kind given one): the dump
    misread it, and guessing the missing arguments would be inventing the script."""
    binding_params()
    for m in BINDING_CALL.finditer(line):
        ns, fn = m.group(1), m.group(2)
        if ns in MODULE_FNS and fn not in MODULE_FNS[ns]:
            return True
        params = _BINDINGS.get("%s::%s" % (ns, fn)) if _BINDINGS else None
        if params is None:
            continue
        i, depth = m.end(), 1
        while i < len(line) and depth:
            depth += {"(": 1, ")": -1}.get(line[i], 0)
            i += 1
        if depth:
            continue
        args = split_args(line[m.end():i - 1])
        if args and args[0] == "agent.module_accessor" and len(args) - 1 != len(params):
            return True
        if "%s::%s" % (ns, fn) in OPAQUE_FNS:
            return True
    return False
BARE_ARGN = re.compile(r"^\s*[A-Z][A-Z0-9_]*_arg\d+\(")


_SV_FNS = None


def sv_animcmd_fns():
    """The names of skyline-smash's app::sv_animcmd functions, read from its cpp.rs at the pinned
    revision (binding_params finds the file)."""
    global _SV_FNS
    if _SV_FNS is None:
        _SV_FNS = set()
        binding_params()
        lock = open(os.path.join(RAT_PLUGIN, "Cargo.lock"), encoding="utf-8").read()
        m = re.search(r'name = "skyline_smash"\nversion = "[^"]+"\nsource = "git\+[^#]+#([0-9a-f]{7})', lock)
        git = os.path.join(os.path.expanduser("~"), ".cargo", "git", "checkouts")
        src = next((os.path.join(git, d, m.group(1), "src", "cpp.rs") for d in os.listdir(git)
                    if m and d.startswith("skyline-smash-") and os.path.isdir(os.path.join(git, d, m.group(1)))), None)
        if src:
            text = open(src, encoding="utf-8", errors="replace").read()
            start = text.find("pub mod sv_animcmd {")
            if start >= 0:
                nxt = text.find("\n            pub mod ", start + 10)
                _SV_FNS = set(re.findall(r"pub fn ([A-Z0-9_]+)\(", text[start:nxt if nxt > 0 else len(text)]))
    return _SV_FNS


def sibling_types(name, n):
    """The parameter types of the crate's macro whose name shares the longest prefix with `name`
    and takes `n` arguments, generics resolved to their bound ("ToF32"); None without one."""
    known_macros()
    best, length = None, 0
    for other, types in _MACRO_TYPES.items():
        if len(types) != n:
            continue
        k = len(os.path.commonprefix([name, other]))
        if k > length and k >= 6:
            best, length = other, k
    if not best:
        return None
    generic = _MACRO_GENERIC.get(best, {})
    return [generic.get(t, t) for t in _MACRO_TYPES[best]]


def raw_unknown_macro(line):
    """A statement calling a macro the crate does not have, whose engine function sv_animcmd does
    (EFFECT_FOLLOW_NO_SCALE, DOWN_EFFECT, FOOT_EFFECT_FLIP ...: 74 such macros, 10,754 calls in the
    dumps), written as the macros are: the dump's values pushed on the lua stack as it spells them
    (an integer literal as an integer, a decimal one as f32), then the sv_animcmd call. A call
    whose value is used (IS_RANDOM in a condition) is not a statement, and stays dropped."""
    m = MACRO_CALL.search(line)
    if not m:
        # THE BARE FORM: `AREA_WIND_2ND_RAD(1, 1.8, 0.02, 1000, 1, 0, 4, 42);` with neither `macros::`
        # nor the agent (Wario's down special): an sv_animcmd function the dump printed with the
        # values it pushes as arguments.
        b = BARE_SV_CALL.match(line)
        if not b or b.group(2) in known_macros() or b.group(2) not in sv_animcmd_fns():
            return line
        m = re.match(r"^(\s*)(%s)\((.*)\)(;\s*)$" % re.escape(b.group(2)), line)
        args = [a.strip() for a in split_args(m.group(3) or "")] if (m.group(3) or "").strip() else []
        return m.group(1) + raw_sv_block(m.group(2), args) + m.group(4)[1:]
    if m.group(2) in known_macros() or m.group(2) not in sv_animcmd_fns():
        return line
    if line[:m.start()].strip() not in ("",):
        return line
    args = [a.strip() for a in split_args(m.group(3) or "")]
    if any("macros::" in a or not a for a in args):
        return line
    # THE TYPES OF THE NUMBERS. The dump prints 1.0 as `1`, so a literal's spelling does not say what
    # the game pushed. The nearest macro the crate does have with the same arguments says it
    # (EFFECT_FOLLOW for EFFECT_FOLLOW_NO_SCALE): its f32 and ToF32 parameters are floats. Without
    # one, every number of an effect, flash or quake is a float, as in all of the crate's own.
    return line[:m.start()] + raw_sv_block(m.group(2), args) + m.group(4)[2:]


BARE_SV_CALL = re.compile(r"^(\s*)([A-Z][A-Z0-9_]+)\(")


def bare_to_macro(line):
    """`AREA_WIND_2ND_RAD(1, 1.8, ...);` -- a macro the dump printed without `macros::` and without the
    agent (Wario's down special) -- as the macro call it is, when the crate has the macro and it takes
    exactly those arguments."""
    m = re.match(r"^(\s*)([A-Z][A-Z0-9_]+)\((.*)\)(;\s*)$", line)
    if not m or m.group(2) not in known_macros():
        return line
    args = [a.strip() for a in split_args(m.group(3))] if m.group(3).strip() else []
    if macro_arity(m.group(2)) != len(args):
        return line
    return "%smacros::%s(agent%s)%s" % (m.group(1), m.group(2), "".join(", " + a for a in args), m.group(4))


def raw_sv_block(name, args):
    """{ the lua stack pushed with `args`, then sv_animcmd::name }, for raw_unknown_macro."""
    if any("macros::" in a or not a for a in args):
        return "/* not a statement the crate can make: %s */" % name
    types = sibling_types(name, len(args))
    floaty = re.search(r"EFFECT|FLASH|QUAKE|LIGHT", name) is not None
    pushes = []
    for k, a in enumerate(args):
        t = types[k] if types else None
        if re.fullmatch(r"-?\d+(\.\d+)?", a):
            if t in ("f32", "ToF32") or (t is None and floaty) or (t is None and "." in a):
                a = (a if "." in a else a + ".0") + "f32"
            else:
                a = a.split(".")[0] + ("u64" if t == "u64" else "i32")
        pushes.append("agent.push_lua_stack(&mut (%s).into());" % a)
    return "{ agent.clear_lua_stack(); %s smash::app::sv_animcmd::%s(agent.lua_state_agent); agent.clear_lua_stack(); }" % (
        " ".join(pushes), name)


def unexported(line):
    """A statement calling a macro the crate does not export, or with fewer arguments than it
    takes, or the dump's bare `NAME_argN(...)` spelling: dropped with its block, as tools/reach
    deforeign drops them."""
    known = known_macros()
    if BARE_ARGN.search(line):
        return True
    if fit_arity(line) is None:
        return True
    if bad_binding_call(line):
        return True
    return bool(known) and any(m not in known for m in UNKNOWN_CALL.findall(line))


INT_MUL = re.compile(r"(\b[A-Z][A-Za-z]*Module::[a-z_]*(?:mul|rate|scale)[a-z_]*\(agent\.module_accessor, )(-?\d+)(\s*[,)])")


# The dump's misprinted hash: `Hash40::new("virtualguardianb)"`, the call's closing parenthesis inside
# the string (Pit's down special, Kazuya's jab, Cloud's Final Smash).
MISQUOTED_HASH = re.compile(r'Hash40::new\("([a-z0-9_]+)\)"')


def sanitize(lines):
    out = []
    for l in lines:
        l = MISQUOTED_HASH.sub(r'Hash40::new("\1")', l)
        # A COSTUME-COLOUR BRANCH takes the source's c00 branch (tools/port-effects.py): this
        # character's colours are 120 and up, which match none of the source's own eight.
        l = COLOUR_READ.sub("0", l)
        st = l.strip()
        # A bare `wait_loop_clear();` is the dump's spelling of the macro (as in game scripts after
        # tools/restore-loop.awk): smash_script's takes the agent.
        if st == "wait_loop_clear();":
            l = l.replace("wait_loop_clear();", "macros::wait_loop_clear(agent);")
        # And `wait_loop_sync_mot();` is the engine call that waits for the motion to loop
        # (tools/port-expressions.py's loop_shape writes it this way).
        if st == "wait_loop_sync_mot();":
            l = l.replace("wait_loop_sync_mot();",
                          "agent.clear_lua_stack(); smash::app::sv_animcmd::wait_loop_sync_mot(agent.lua_state_agent);")
        # `physics(...)` is how the dump prints smash_script's physics! macro (tools/port-expressions.py).
        if st.startswith("physics(*"):
            l = l.replace("physics(", "physics!(agent, ", 1)
        for pat, sub in API_FIXES:
            l = pat.sub(sub, l)
        fitted = fit_arity(l)
        if fitted is not None:
            l = fitted
        # The dump's function spelling of smash_script's effect! macro, like physics! above.
        if st.startswith("effect(*"):
            l = l.replace("effect(", "effect!(agent, ", 1)
        # AttackModule::clear_all takes the accessor only.
        l = re.sub(r"AttackModule::clear_all\(agent\.module_accessor, [^)]*\)", "AttackModule::clear_all(agent.module_accessor)", l)
        # A multiplier, rate or scale given as an integer literal: the bindings take f32.
        l = INT_MUL.sub(lambda m: m.group(1) + m.group(2) + ".0" + m.group(3), l)
        # The old CATCH, without its three Option<f32> stretch endpoints (x2, y2, z2): None, None, None
        # before the status, which is what the newer form means by an unstretched box.
        cm = re.search(r"macros::CATCH\(agent,\s*(.*)\);\s*$", l)
        if cm:
            a = split_args(cm.group(1))
            if len(a) == 8:
                a = a[:6] + ["None", "None", "None"] + a[6:]
                l = l[:cm.start(1)] + ", ".join(a) + l[cm.end(1):]
        l = fit_types(l)
        l = fit_macro_types(l)
        # sv_animcmd's value reads take (lua state, var): the dumps print the var alone, or after a
        # placeholder 0 where the state goes.
        l = re.sub(r"\bget_value_(float|int)\(([^()]*)\)", lambda m: "get_value_%s(%s)" % (
            m.group(1), ", ".join(["agent.lua_state_agent"] + split_args(m.group(2))[-1:])), l)
        # A sound macro given a raw hash, where every PLAY_* macro takes a Hash40: named when
        # ParamLabels knows the label (so sound_keep can judge it), else wrapped as the raw hash.
        l = re.sub(r"(macros::PLAY_[A-Z_]+\(agent,\s*)(0x[0-9a-f]{6,12})\b", lambda m: m.group(1) + raw_hash40(m.group(2)), l)
        # VisibilityModule's *_int64 calls take the group and the state as u64 hashes, which the
        # dumps write as Hash40 values. On the host they act only where a group of that name exists.
        if "VisibilityModule::" in l and "int64(" in l:
            l = l.replace("Hash40::new(", "hash40(")
        out.append(l)
    return out


_BINDINGS = None
MODULE_FNS = {}   # binding namespace -> every function it has (binding_params fills it)


# Binding parameter types the crate cannot build a value of: bindgen's placeholders for the game's
# enum classes (`pub struct SpecialPaintKind { pub _address: u8 }`). A 1-byte struct passed where the
# game reads a 32-bit enum leaves the upper bits undefined, so no cast stands for the dump's constant.
OPAQUE = set()
# "Module::fn" for the bindings that take one BY VALUE (a pointer to one passes fine).
OPAQUE_FNS = set()


def binding_params():
    """{"ControlModule::set_rumble": ["Hash40", "c_int", ...]}: each lua_bind module function's
    parameter types after the accessor, read from skyline-smash's own cpp.rs at the revision Rat of
    Doom's Cargo.lock pins. The dumps print literals by the lua stack's types (a hash as an integer,
    a whole float as an integer, a lua const as i32); the binding's types say what each must be."""
    global _BINDINGS
    if _BINDINGS is not None:
        return _BINDINGS
    _BINDINGS = {}
    lock = open(os.path.join(RAT_PLUGIN, "Cargo.lock"), encoding="utf-8").read()
    m = re.search(r'name = "skyline_smash"\nversion = "[^"]+"\nsource = "git\+[^#]+#([0-9a-f]{7})', lock)
    git = os.path.join(os.path.expanduser("~"), ".cargo", "git", "checkouts")
    src = None
    if m and os.path.isdir(git):
        for d in os.listdir(git):
            if d.startswith("skyline-smash-") and os.path.isdir(os.path.join(git, d, m.group(1))):
                src = os.path.join(git, d, m.group(1), "src", "cpp.rs")
    if not src or not os.path.isfile(src):
        return _BINDINGS
    stack, depth = [], 0
    text = open(src, encoding="utf-8", errors="replace").read()
    OPAQUE.update(re.findall(r"pub struct ([A-Za-z0-9_]+) \{\s*pub _address: u8,\s*\}", text))
    # Modules by brace depth: `pub mod X {` opens one, its matching `}` closes it. The braces in
    # link_name strings ("\u{1}...") come in pairs and leave the depth as they found it.
    for fm in re.finditer(r"pub mod ([A-Za-z0-9_]+) \{|pub fn ([a-z0-9_]+)\(\s*([^)]*)\)|\{|\}", text):
        if fm.group(1):
            depth += 1
            stack.append((fm.group(1), depth))
        elif fm.group(2):
            params = [x.split(":", 1)[1].strip() for x in fm.group(3).split(",") if ":" in x]
            if stack:
                MODULE_FNS.setdefault(stack[-1][0], set()).add(fm.group(2))
            if stack and stack[-1][0].endswith("Module") and params and "BattleObjectModuleAccessor" in params[0]:
                _BINDINGS.setdefault("%s::%s" % (stack[-1][0], fm.group(2)), [t.split("::")[-1] for t in params[1:]])
                if any(not t.startswith("*") and t.split("::")[-1] in OPAQUE for t in params[1:]):
                    OPAQUE_FNS.add("%s::%s" % (stack[-1][0], fm.group(2)))
        elif fm.group(0) == "{":
            depth += 1
        else:
            if stack and stack[-1][1] == depth:
                stack.pop()
            depth -= 1
    return _BINDINGS


# The binding's integer types (libc's names included) a lua const must be cast to.
WIDE = {"u8": "u8", "c_uchar": "u8", "u16": "u16", "c_ushort": "u16", "u32": "u32", "c_uint": "u32",
        "u64": "u64", "c_ulong": "u64", "c_ulonglong": "u64", "i64": "i64", "c_longlong": "i64"}
MODULE_CALL = re.compile(r"\b([A-Z][A-Za-z0-9]*Module)::([a-z0-9_]+)\(agent\.module_accessor,\s*")


def fit_types(line):
    """Each literal argument of a module call, in the type the binding takes (binding_params)."""
    out, pos = [], 0
    for m in MODULE_CALL.finditer(line):
        if m.start() < pos:
            continue
        params = binding_params().get("%s::%s" % (m.group(1), m.group(2)))
        i, depth = m.end(), 1
        while i < len(line) and depth:
            depth += {"(": 1, ")": -1}.get(line[i], 0)
            i += 1
        if depth or not params:
            continue
        args = split_args(line[m.end():i - 1])
        fixed = []
        for k, a in enumerate(args):
            t = params[k] if k < len(params) else None
            if t == "Hash40" and re.fullmatch(r"0x[0-9a-f]{6,12}", a):
                a = raw_hash40(a)
            elif t == "f32" and re.fullmatch(r"-?\d+", a):
                a += ".0"
            elif t in ("c_int", "i32", "c_uint", "u32", "u64", "c_ulong", "i64") and re.fullmatch(r"-?\d+\.0+", a):
                # A whole number the dump printed as a float, where the binding takes an integer
                # (Banjo's set_captured_same_time_attack_damage_mul(0.0, 0.25): its first is an id).
                a = a.split(".")[0]
            elif t in WIDE and re.fullmatch(r"\*[A-Z][A-Z0-9_]*", a):
                # A lua const reads as i32; a binding wanting another integer type gets a cast.
                a = "%s as %s" % (a, WIDE[t])
            elif t in ("u64", "c_ulong", "i64", "c_long") and re.fullmatch(r'hash40\("[^"]*"\) as [iu]64', a):
                # A hash stored as a 64-bit int: the dumps cast it to i64, where WorkModule's
                # set_int64 takes u64 (Mythra's neutral special stores its motion kind so).
                a = a[:-3] + ("u64" if t in ("u64", "c_ulong") else "i64")
            fixed.append(a)
        out.append(line[pos:m.end()] + ", ".join(fixed) + ")")
        pos = i
    return "".join(out) + line[pos:] if out else line


def fit_macro_types(line):
    """A macro's whole-number literal where its signature takes f32 gets its .0
    (ATK_SET_SHIELD_SETOFF_MUL_arg5(agent, 0, 1, 2, 3, 6): the multiplier is f32)."""
    m = MACRO_CALL.search(line)
    if not m:
        return line
    known_macros()
    types = _MACRO_TYPES.get(m.group(2))
    if not types:
        return line
    args = split_args(m.group(3) or "")
    generic = _MACRO_GENERIC.get(m.group(2), {})
    numeric = [(types[k] if k < len(types) else "") == "f32" or generic.get(types[k] if k < len(types) else "") == "ToF32"
               for k in range(len(args))]
    # A BOOL WHERE THE MACRO TYPES A NUMBER: the dump shows what the game's compiled script pushed
    # (Wolf's up-smash EFFECT_ALPHA passes `true` where smash_script names an f32 "unk8"), so the call
    # is written as the macro's own body with the dump's values pushed as they are.
    if any(n and a.strip() in ("true", "false") for n, a in zip(numeric, args)) and m.group(2) in _MACRO_RAW:
        return line[:m.start()] + raw_macro_call(m.group(2), args, numeric) + m.group(4)[2:]
    fixed = []
    for k, a in enumerate(args):
        t = types[k] if k < len(types) else ""
        if t == "f32" and re.fullmatch(r"-?\d+", a):
            a += ".0"
        elif t.endswith("Hash40") and re.fullmatch(r"0x[0-9a-f]{6,12}", a):
            # Any Hash40 parameter given a raw hash (STOP_SE as well as the PLAY_* macros).
            a = raw_hash40(a)
        elif t in WIDE and re.fullmatch(r"\*[A-Z][A-Z0-9_]*", a):
            # A lua const (i32) where the macro takes another integer: a native port keeps the
            # source's constants, and ATTACK's id is u64 (Sonic's side special,
            # *FIGHTER_SONIC_STATUS_SPECIAL_S_DASH_ATTACK_ID_DEFAULT).
            a = "%s as %s" % (a, WIDE[t])
        fixed.append(a)
    if fixed == args:
        return line
    return line[:m.start()] + m.group(1) + ", ".join(fixed) + m.group(4)


def raw_macro_call(name, args, numeric):
    """`macros::NAME(agent, args)` as its body: the lua stack pushed by hand, then the sv_animcmd call.
    A number literal where the macro takes a number is pushed as f32, as its `.to_f32()` would."""
    pushes = []
    for a, n in zip(args, numeric):
        a = a.strip()
        if n and re.fullmatch(r"-?\d+(\.\d+)?", a):
            a = (a if "." in a else a + ".0") + "f32"
        elif n and a not in ("true", "false"):
            a = "(%s) as f32" % a
        pushes.append("agent.push_lua_stack(&mut (%s).into());" % a)
    return "{ agent.clear_lua_stack(); %s smash::app::sv_animcmd::%s(agent.lua_state_agent); agent.clear_lua_stack(); }" % (
        " ".join(pushes), _MACRO_RAW[name])


def raw_hash40(text):
    label = param_labels().get(int(text, 16))
    return 'Hash40::new("%s")' % label if label else "Hash40::new_raw(%s)" % text


RESTORE_LOOP = os.path.join(ROOT, "tools", "restore-loop.awk")


def restore_loop(fn_text, fname):
    """The dump flattens a do-while(true) into straight-line code, rotated one block
    (memory: ssbu-dumped-scripts-lose-loops); tools/restore-loop.awk puts it back. Only the rapid
    jab's loop script needs it, as in tools/gen-moves.sh's LOOP_SCRIPTS."""
    awk = shutil.which("awk") or next((p for p in ("C:/Program Files/Git/usr/bin/awk.exe",
                                                    "C:/Program Files (x86)/Git/usr/bin/awk.exe") if os.path.isfile(p)), None)
    if not awk or not os.path.isfile(RESTORE_LOOP):
        return fn_text, False
    r = subprocess.run([awk, "-v", "loops=" + fname, "-v", "fname=" + fname, "-f", RESTORE_LOOP],
                       input=fn_text, capture_output=True, text=True)
    if r.returncode != 0 or not r.stdout.strip():
        return fn_text, False
    return r.stdout, r.stdout != fn_text


def port_script(src_text, src_name, new_name, category, host, ratio, bones, rep, slot, quarantine=(), opts=None, keep=(), articles=None,
                src=None):
    if new_name in quarantine:
        rep.warn(slot, "%s did not compile last time and is left out (the host's plays)" % src_name)
        return None
    fn = extract_fn(src_text, src_name)
    if fn is None:
        return None
    short = src_name.split("_", 1)[1] if "_" in src_name else src_name
    if short == "attack100" and category in ("game", "sound"):
        fn, looped = restore_loop(fn, short)
        if looped:
            rep.warn(slot, "%s: its loop, flattened by the dump, restored (tools/restore-loop.awk)" % src_name)
    lines = rebuild_flag_conditions(sanitize(body_lines(fn)))
    # A cloned article is named by its clone's id, asked at run time (templates/articles.rs), before
    # the foreign-constant strip would drop the line for naming the donor's own article.
    for const, n in (articles or {}).items():
        lines = [re.sub(r"\*?\b%s\b" % re.escape(const), "crate::articles::id(%d)" % n, l) for l in lines]
    for name in ("frame", "wait"):
        if any(re.search(r"\blet\s+(?:mut\s+)?%s\b" % name, l) for l in lines):
            lines = [re.sub(r"\b%s\b(?!\s*\()" % name, name + "_now", l) for l in lines]
    # A call to a macro the crate lacks but sv_animcmd has survives, and is written out raw at the
    # end (raw_unknown_macro), after the effect and sound rules have read it as the macro it is.
    lines = [fit_macro_types(bare_to_macro(l)) if bare_to_macro(l) != l else l for l in lines]
    dropped = lambda l: unexported(l) and raw_unknown_macro(l) == l
    n_unk = sum(1 for l in lines if dropped(l))
    if n_unk:
        missing = sorted({m for l in lines if dropped(l) for m in UNKNOWN_CALL.findall(l) if m not in known_macros()})
        lines = strip_statements(lines, dropped)
        rep.warn(slot, "%s: %d call(s) the crate cannot make dropped (%s)" % (src_name, n_unk, ", ".join(missing) or "dump spelling"))
    n_res = sum(1 for l in lines if RESIDUE.search(l))
    if n_res:
        lines = strip_statements(lines, lambda l: RESIDUE.search(l) is not None)
        if any(RESIDUE.search(l) for l in lines):
            rep.warn(slot, "%s is decompiler output that is not code; left out (the host's plays)" % src_name)
            return None
        rep.warn(slot, "%s: %d decompiler line(s) that are not code dropped" % (src_name, n_res))
    folded = [fold_own_state(l, host, keep) for l in lines]
    n_fold = sum(k for _l, k in folded)
    if n_fold:
        lines = [l for l, _k in folded]
        rep.warn(slot, "%s: %d condition(s) on its fighter's own state read as they start (false, 0): the branch for "
                       "playing without that system is kept" % (src_name, n_fold))
    n0 = len(lines)
    lines = strip_statements(lines, lambda l: foreign(l, host, keep))
    n_foreign = n0 - len(lines)
    if n_foreign:
        rep.warn(slot, "%s: %d line(s) of the source's own machinery stripped" % (src_name, n_foreign))
    if category == "game":
        lines = [fix_attack(l, ratio, bones, rep, slot, opts, src) for l in lines]
    elif category == "effect":
        st = {}
        donors = (opts or {}).get("_effect_donors", ())
        before = len(lines)
        lines = strip_statements(lines, lambda l: not effect_keep(l, st, donors))
        if before - len(lines):
            rep.warn(slot, "%s: %d fighter effect line(s) dropped (%s)" % (
                src_name, before - len(lines), "kept: sys_* and transplanted donors" if donors else "sys_* kept"))
        lines = [fix_effect_bone(l, bones, rep, slot) for l in lines]
    elif category == "sound":
        before = len(lines)
        lines = strip_statements(lines, lambda l: not sound_keep(l))
        if before - len(lines):
            rep.warn(slot, "%s: %d fighter sound call(s) dropped (no bank on the host)" % (src_name, before - len(lines)))
    lines = [raw_unknown_macro(l) for l in lines]
    return 'unsafe extern "C" fn %s(agent: &mut L2CAgentBase) {\n%s\n}\n' % (new_name, "\n".join(lines))


# ---- animations --------------------------------------------------------------------------------

def port_animation(src_path, dst_path, ratio, host_bones, work):
    """The source's animation for the host: Rot scaled by ratio, foreign bone tracks trimmed."""
    os.makedirs(work, exist_ok=True)
    stem = hashlib.sha1(src_path.encode()).hexdigest()[:12]
    j_in, j_out = os.path.join(work, stem + ".in.json"), os.path.join(work, stem + ".out.json")
    r = subprocess.run([SSBH, src_path, j_in], capture_output=True, text=True)
    if r.returncode != 0 or not os.path.isfile(j_in):
        return "ssbh could not read %s" % src_path
    d = json.load(open(j_in, encoding="utf-8"))
    kept_bones = 0
    for g in d.get("groups", []):
        t = g.get("group_type")
        if t == "Transform":
            nodes = []
            for n in g.get("nodes", []):
                nm = n.get("name", "").lower()
                if nm == "rot" and abs(ratio - 1.0) > 1e-6:
                    for tr in n.get("tracks", []):
                        vals = tr.get("values", {}).get("Transform", [])
                        for v in vals:
                            for k in ("scale", "translation"):
                                for ax in ("x", "y", "z"):
                                    v[k][ax] *= ratio
                if nm in ("trans", "rot") or not host_bones or nm in host_bones:
                    nodes.append(n)
            g["nodes"] = nodes
            kept_bones += len(nodes)
        elif t in ("Visibility", "Material"):
            # The host's meshes are not in the local extraction, so the source's mesh tracks --
            # named for the source's own meshes -- are dropped rather than guessed at.
            g["nodes"] = []
    names = [n.get("name", "").lower() for g in d.get("groups", []) if g.get("group_type") == "Transform" for n in g["nodes"]]
    if "trans" not in names or "rot" not in names:
        return "trimming left no Trans/Rot track in %s" % os.path.basename(src_path)
    json.dump(d, open(j_out, "w", encoding="utf-8"))
    os.makedirs(os.path.dirname(dst_path), exist_ok=True)
    r = subprocess.run([SSBH, j_out, dst_path], capture_output=True, text=True)
    # The JSON is ten to forty times the animation's size: once the .nuanmb is written it is
    # deleted, or a character's work folder runs past 100 MB.
    for j in (j_in, j_out):
        try:
            os.remove(j)
        except OSError:
            pass
    if r.returncode != 0 or not os.path.isfile(dst_path):
        return "ssbh could not write %s" % dst_path
    return None


# ---- the generator -----------------------------------------------------------------------------

PLUGIN_HEADER = '''// @generated by mod-builder/app/generate.py -- DO NOT EDIT BY HAND. Edit the character in the
// builder and generate again.
#![feature(proc_macro_hygiene)]
#![allow(unused_imports, unused_macros, unused_variables, unused_assignments, unused_unsafe,
         non_upper_case_globals, non_snake_case, clippy::borrow_interior_mutable_const)]

mod acmd_ext;
mod moves;

/// The costumes this character plays on. Every agent below is gated to them, so the host's own
/// eight costumes never run any of it.
pub const COSTUMES: &[usize] = &[%(costumes)s];

#[skyline::main(name = "%(crate)s")]
pub fn main() {
    moves::install();
}
'''

MOVES_HEADER = '''// @generated by mod-builder/app/generate.py -- DO NOT EDIT BY HAND.
// %(name)s on %(host)s, costumes %(first)d-%(last)d. Each script is the source fighter's own, from
// vendor/SSBU-Dumped-Scripts, installed under the host's script name for the same motion.
use {
    smash::{
        lua2cpp::*,
        phx::*,
        app::{sv_animcmd::*, lua_bind::*, *},
        lib::{lua_const::*, L2CValue, L2CAgent},
        hash40
    },
    smash_script::*,
    smashline::{*, Priority::*}
};
use crate::acmd_ext as macros;
// The throws' cut-in calls name `singletons::FighterCutInManager()`: the smash_singletons
// dependency's library is named `singletons`, so that path resolves with no import, as in Rat of Doom.

'''


# EVERY HOOK A FIGHTER'S PLUGIN DEFINES IS NAMED fb_*, AND THE CRATE LINKS -Bsymbolic (BUILD_RS).
# `#[skyline::hook]` exports a hook under its own name, and a plugin takes its hooks' addresses
# through that name from whichever module loaded first. Seven fighters on the card (2026-10-21) all
# exported `get_param_float`, `is_flag`, `fighter_setup`..., so each installed the first one's hooks
# (or Rat of Doom's `fighter_setup`), never its own. -Bsymbolic makes each plugin bind its own; the
# prefix keeps a third-party plugin that is not -Bsymbolic from binding to ours.
# tools/check-plugin-binding.py checks the built plugin (build()).
HOOK_PREFIX = "fb_"
BUILD_RS = """// @generated by mod-builder/app/generate.py: this plugin binds its own hooks (generate.HOOK_PREFIX).
fn main() {
    println!("cargo:rustc-cdylib-link-arg=-Bsymbolic");
}
"""


def smashline_api(plugin=None):
    """Which `clone_weapon` the smashline crate Rat of Doom pins has: "1.6" for (donor, base kind,
    owner, name, original code) -> clone index, or "87" for HDR-Development/smashline#87's (owner,
    name, base kind, original code) -> {generate_id, weapon_id}. Read from the pinned checkout's own
    source when cargo has fetched it; a rev it has not is taken as 1.6, the released line."""
    toml = open(os.path.join(plugin or RAT_PLUGIN, "Cargo.toml"), encoding="utf-8").read()
    m = re.search(r'^smashline\s*=.*rev\s*=\s*"([0-9a-f]+)"', toml, re.M)
    if not m:
        return "1.6"
    root = os.path.join(os.path.expanduser("~"), ".cargo", "git", "checkouts")
    for d in (os.listdir(root) if os.path.isdir(root) else []):
        if not d.startswith("smashline-"):
            continue
        for rev in os.listdir(os.path.join(root, d)):
            lib = os.path.join(root, d, rev, "crates", "smashline", "src", "lib.rs")
            if m.group(1).startswith(rev) and os.path.isfile(lib):
                return "87" if "-> CloneWeapon" in open(lib, encoding="utf-8").read() else "1.6"
    return "1.6"


def clone_name(name_id, src, art):
    """The name a clone registers under. smashline #87 panics at boot when one body gets the same
    donor article under two names, and returns the existing clone for the same name again: there,
    every character on a body that clones one donor's article shares it, named for the donor. Under
    1.6, the character's own name, as Article Test was proven with."""
    return "%s_%s" % (src if smashline_api() == "87" else name_id, art)


def clone_one_rs(api):
    """articles.rs's clone call, for smashline_api(). Both answer the clone's index past the host's
    own articles (articles::real adds HOST_ARTICLES back), negative when it did not clone."""
    if api == "87":
        return ("/// smashline #87: the owner, the new name, the BASE weapon's kind, original code; the answer is the\n"
                "/// article id itself, and the clone runs as a weapon kind of its own.\n"
                "fn clone_one(c: &Clone) -> i32 {\n"
                "    let w = smashline::clone_weapon(HOST, c.name, c.weapon, true);\n"
                "    if w.generate_id < HOST_ARTICLES { -1 } else { w.generate_id - HOST_ARTICLES }\n"
                "}\n")
    return ("/// smashline 1.6: the donor, its weapon kind, the owner, the new name, original code; the answer is\n"
            "/// the clone's index in the owner's clone list.\n"
            "fn clone_one(c: &Clone) -> i32 {\n"
            "    smashline::clone_weapon(c.donor, c.weapon, HOST, c.name, true)\n"
            "}\n")


def cargo_toml(crate):
    """The moveset crate's manifest, its pins taken from Rat of Doom's (the same runtime on the card).
    The roster row lives in the roster owner, so this crate needs neither CSK nor prc-rs."""
    src = open(os.path.join(RAT_PLUGIN, "Cargo.toml"), encoding="utf-8").read()
    deps = src[src.index("[dependencies]"):src.index("[profile.dev]")]
    want = ("skyline ", "skyline_smash ", "smash_script ", "smashline ", "smash_singletons ")
    keep = ["[dependencies]", "# Pinned to Rat of Doom's crate (pikachu-moveset/plugin/Cargo.toml): smashline's",
            "# crate is game-version-specific and must match the runtime on the card."]
    keep += [line for line in deps.splitlines() if line.startswith(want)]
    return ('[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2018"\n\n[package.metadata.skyline]\n'
            'titleid = "01006A800016E000"\n\n[lib]\ncrate-type = ["cdylib"]\n\n%s\n'
            '[profile.dev]\npanic = "abort"\n\n[profile.release]\nopt-level = \'z\'\npanic = "abort"\nlto = true\n'
            'codegen-units = 1\n') % (crate, "\n".join(keep))


def enum_int(value):
    r = subprocess.run([sys.executable, "-I", SSBU_PY, "const", str(value).upper()], capture_output=True, text=True)
    for line in r.stdout.splitlines():
        p = line.split("\t")
        if len(p) >= 2 and p[1] == str(value).upper():
            return int(p[0], 16)
    return None


def generate(spec, db=None, progress=None):
    t0 = time.time()
    db = db or gamedb.load()
    say = progress or (lambda m: sys.stderr.write("  %s\n" % m))
    rep = Report()
    errors, warnings = validate(spec, db)
    if errors:
        return {"ok": False, "errors": errors, "warnings": warnings}
    fighters = {f["id"]: f for f in db["fighters"]}
    host = spec["host"]
    hf = fighters[host]
    name_id = spec["name_id"]
    base, n = int(spec["base"]), int(spec["colours"])
    costumes = list(range(base, base + n))
    first = "c%d" % base
    out = os.path.join(OUT_ROOT, spec["id"])
    mod = os.path.join(out, "mod")
    plugin = os.path.join(out, "plugin")
    work = os.path.join(out, "work")
    # Regenerated from scratch, except the plugin's target/ (a warm build) and quarantine.json. The
    # report and the row go first: a run that fails part-way leaves no report, so nothing downstream
    # (the Build tab, deploy, the SD zip) mistakes the half-written tree for the last good one.
    for f in (os.path.join(out, "report.json"), os.path.join(out, "roster", name_id + ".row"),
              os.path.join(out, "roster", name_id + ".json"), os.path.join(out, VL_ADDS)):
        if os.path.isfile(f):
            os.remove(f)
    for d in (mod, os.path.join(plugin, "src"), work):
        if os.path.isdir(d):
            shutil.rmtree(d)
    os.makedirs(mod, exist_ok=True)
    os.makedirs(os.path.join(plugin, "src"), exist_ok=True)
    os.makedirs(work, exist_ok=True)
    sq = sqlite3.connect(gamedb.SQLITE)
    opts = dict(spec.get("options") or {})
    if opts.get("effects") == "source":
        opts["_effect_donors"] = local_effect_donors() - {host}
    # Scripts the last build could not compile (server.py's build step writes them): left out.
    qpath = os.path.join(OUT_ROOT, spec["id"], "quarantine.json")
    quarantine = load_quarantine(qpath)
    host_bones = set(b.lower() for b in hf["bones"])
    # The body's size as the character will have it: its own `scale` stat when the spec sets one
    # (the roster owner writes it into the fighter's param copy), else the host's.
    own_scale = (spec.get("stats") or {}).get("scale")
    host_scale = float(own_scale) if isinstance(own_scale, (int, float)) and not isinstance(own_scale, bool) and own_scale > 0 \
        else (hf["scale"] or 1.0)

    # The host's motion list, to edit.
    host_ml_bin = os.path.join(gamedb.EXTRACTED, "fighter", host, "motion", "body", "c00", "motion_list.bin")
    host_ml_json = os.path.join(work, "host_motion_list.json")
    r = subprocess.run([ML_TO, host_ml_bin, host_ml_json], capture_output=True, text=True)
    if r.returncode != 0:
        return {"ok": False, "errors": ["could not read %s's motion list: %s" % (host, r.stderr.strip())], "warnings": warnings}
    ml = json.load(open(host_ml_json, encoding="utf-8"))
    entries = ml["list"]

    fns, installs = [], []
    native_needs, native_ports, native_scripts = {}, [], []
    clones, clone_index, native_article_map = [], {}, []
    ported_ids = set()
    native_article_calls = set()
    emitted = set()
    shipped_anims = 0
    ported_slots = 0
    for slot_id, label, group, kinds in catalog.SLOTS:
        src = (spec.get("moves") or {}).get(slot_id)
        if not src or src == host:
            rep.slot(slot_id, status="host", label=label)
            continue
        smove = db["moves"].get(src, {}).get(slot_id)
        if not smove:
            rep.slot(slot_id, status="missing", label=label, source=src)
            continue
        native = None
        if smove["klass"] == 3:
            sc = write_scaffold(out, slot_id, label, src, fighters[src]["name"], smove, host, fighters.get(host, {}).get("name", host))
            why = None
            if opts.get("native_specials"):
                # RUN THE SOURCE'S OWN STATUS CODE (templates/native.rs) when the move is self-contained
                # and its statuses land on nothing this character still uses (needs.py).
                need = needs.analyse(src, slot_id, smove)
                plan = needs.native_plan(src, slot_id, host, need, clone_articles=bool(opts.get("clone_articles")))
                clash = needs.collisions(host, dict(native_needs, **{slot_id: (src, need)}))
                if not plan["problems"] and clash and opts.get("remap_statuses"):
                    # STAGE 3: install the colliding statuses at free numbers (templates/native.rs, REMAP).
                    plan = remap_statuses(host, slot_id, need, plan, native_ports, native_needs)
                    rep.warn(slot_id, "%s's own status(es) %s would land on %s's; installed at %s instead, and its code "
                             "sees its own numbers (experimental: status remapping)" % (
                                 fighters[src]["name"], ", ".join("0x%x" % a for a, _b in plan["remap"]), hf["name"],
                                 ", ".join("0x%x" % b for _a, b in plan["remap"])))
                    clash = []
                if plan["problems"]:
                    why = "; ".join(plan["problems"])
                elif clash:
                    why = "its status %s would land on %s's own %s (used by its %s)" % (
                        clash[0][3].split("_STATUS_KIND_")[-1].lower(), hf["name"], clash[0][0].split("_STATUS_KIND_")[-1].lower(),
                        catalog.SLOT_BY_ID.get(clash[0][1], (0, clash[0][1]))[1] if clash[0][1] in catalog.SLOT_BY_ID else clash[0][1])
                else:
                    native = plan
                    native_needs[slot_id] = (src, need)
                    if plan.get("zero_start"):
                        # needs.written_work: set only by the source's own code, which never runs here.
                        rep.warn(slot_id, "reads %s, which only %s's own code sets: here it starts at 0 and stays there" % (
                            ", ".join(w.split("_INSTANCE_WORK_ID_")[-1].lower() for w in plan["zero_start"]), fighters[src]["name"]))
                    if need.get("native_entry"):
                        # needs.native_entries: entered on the source by its fighter callbacks in main.
                        rep.warn(slot_id, "%s's %s: nothing in %s's lua enters it. On %s a fighter callback in main does, "
                                 "and that callback never runs on %s, so here it may never be reached" % (
                                     fighters[src]["name"], ", ".join(need["native_entry"]), fighters[src]["name"],
                                     fighters[src]["name"], fighters[host]["name"]))
                    if need.get("callback_reads"):
                        rep.warn(slot_id, "reads %s, which nothing in %s's lua or scripts sets. On %s a fighter callback in "
                                 "main sets it (on a hit, a counter or a catch), and that callback never runs on %s" % (
                                     ", ".join(w.split("_STATUS_", 1)[-1].lower() for w in need["callback_reads"]),
                                     fighters[src]["name"], fighters[src]["name"], fighters[host]["name"]))
                    # ITS INPUT VERSIONS (needs.COMMANDS): Ryu's hadoken by quarter circle, Terry's Rising
                    # Tackle by charge -- entered by a command checker the character installs, as the
                    # source's own agent init does (templates/native.rs, `check_special_command`).
                    if opts.get("command_inputs"):
                        cmds, cwhy = needs.command_plan(src, slot_id, host, plan)
                        if cwhy:
                            rep.warn(slot_id, "%s's input versions do not come: %s; the button versions do" % (fighters[src]["name"], cwhy))
                        elif cmds:
                            native = dict(plan, commands=cmds)
                            rep.warn(slot_id, "input versions (experimental, untested on a console): %s" % ", ".join(c["what"] for c in cmds))
                    # Its articles, cloned: the guard maps the source's number to the clone's.
                    for value, const in plan.get("clone", []):
                        ap = article_plan(src, const, host)
                        key = (src, ap["weapon"])
                        if key not in clone_index:
                            clone_index[key] = len(clones)
                            clones.append({"src": src, "weapon": ap["weapon"], "art": ap["art"], "files": ap["files"],
                                           "name": clone_name(name_id, src, ap["art"]), "donor_params": ap.get("donor_params")})
                        native_article_map.append((value, clone_index[key], src, ap["art"]))
            if native is None:
                rep.slot(slot_id, status="kept-host", label=label, source=src, scaffold=sc,
                         reason="%s's %s is a status machine (class 3): the host keeps its own%s; a transcription "
                                "scaffold is in %s" % (fighters[src]["name"], label,
                                                       " (native: %s)" % why if why else "", sc))
                continue
        ratio = (fighters[src]["scale"] or 1.0) / host_scale
        # The move's articles, cloned when the option is on and the article qualifies
        # (templates/articles.rs); the scripts then name the clone instead of the donor's number.
        art_map = {}
        if opts.get("clone_articles") and not native:
            for a in smove.get("articles") or []:
                plan = article_plan(src, a, host)
                if not plan.get("ok"):
                    rep.warn(slot_id, "article %s not cloned: %s" % (a.split("_ARTICLE_")[-1].lower(), plan.get("why")))
                    continue
                key = (src, plan["weapon"])
                if key not in clone_index:
                    clone_index[key] = len(clones)
                    clones.append({"src": src, "weapon": plan["weapon"], "art": plan["art"], "files": plan["files"],
                                   "name": clone_name(name_id, src, plan["art"]), "donor_params": plan.get("donor_params")})
                art_map[a] = clone_index[key]
                rep.warn(slot_id, "article %s cloned from %s (%s); %s" % (
                    plan["art"], fighters[src]["name"],
                    "its spawn code reads %s's params, so the character makes %s's param object at the start of "
                    "each match, through the game's own creator" % (fighters[src]["name"], fighters[src]["name"])
                    if plan.get("donor_params") else "audit: clean",
                    "its model ships" if any("/model/" in f for f in plan["files"])
                    else "it has no model: what shows of it is effects"))
        say("%s: %s from %s (size ratio %.3f)" % (label, ", ".join(smove["motions"]), fighters[src]["name"], ratio))
        motions_done = []
        src_entries = source_list(src, work)
        for kind in smove["motions"]:
            row = sq.execute("select game_script, scripts, animation from motions where fighter=? and agent='body' and kind=?",
                             (src, kind)).fetchone()
            sentry = (src_entries or {}).get(hx(kind))
            if not row or sentry is None:
                continue
            gs, scripts, anim = row
            scripts = json.loads(scripts) if scripts else []
            anim = json.loads(anim) if anim else []
            key = hx(kind)
            hentry = entries.get(key)
            synth = hentry is None
            # THE ANIMATION DECIDES WHETHER THE MOTION IS PORTED AT ALL. The source's hitboxes are
            # anchored to the source's animation (ADR 0003); on the host's they land somewhere else.
            # A motion whose animation cannot be shipped is left to the host, scripts and all.
            new_anims = []
            for a in anim:
                srcp = os.path.join(gamedb.EXTRACTED, "fighter", src, "motion", "body", "c00", a)
                if not os.path.isfile(srcp):
                    rep.warn(slot_id, "%s's animation %s is not extracted locally" % (src, a))
                    continue
                dst = os.path.join(mod, "fighter", host, "motion", "body", first, a)
                err = port_animation(srcp, dst, ratio if (spec.get("options") or {}).get("scale_hitboxes", True) else 1.0,
                                     host_bones, os.path.join(work, "anim"))
                if err:
                    rep.warn(slot_id, err)
                    continue
                new_anims.append(a)
                shipped_anims += 1
            if anim and not new_anims:
                rep.warn(slot_id, "%s left to the host: none of its animation could be shipped" % kind)
                continue
            # THE ENTRY IS REPOINTED AT THE SOURCE'S SCRIPT NAMES, and the ported scripts are
            # installed under exactly those names. The host's list carries its names as hashes only,
            # so this is the one naming both sides can agree on without a label table, and it is the
            # source's own: the motion plays game_<x> because its entry says game_<x>.
            for nm in [gs] + scripts:
                if not nm:
                    continue
                cat = nm.split("_", 1)[0]
                if cat not in ("game", "effect", "sound", "expression"):
                    continue
                f_row = sq.execute("select motion_file from acmd where fighter=? and agent=? and script=?", (src, src, nm)).fetchone()
                fn_name = "%s_%s_%s" % (slot_id, src, nm)
                if not f_row:
                    # A NAME THE SOURCE'S ENTRY CARRIES AND THE SOURCE HAS NO SCRIPT FOR: Mii Gunner's
                    # forward-air landing has no game script. On the source it runs nothing, so it
                    # runs nothing here: left out, the HOST's own script of that name played instead
                    # (Fox's landing hit under Article Test's forward air, 2026-10-22).
                    if fn_name not in emitted:
                        emitted.add(fn_name)
                        fns.append("// ---- %s: %s has no %s, so nothing runs (not %s's own) ----\n"
                                   "unsafe extern \"C\" fn %s(_agent: &mut L2CAgentBase) {}\n" % (label, src, nm, host, fn_name))
                        installs.append('        .%s_acmd("%s", %s, Default)' % (cat, nm, fn_name))
                    continue
                text = open(os.path.join(ROOT, f_row[0]), encoding="utf-8", errors="replace").read()
                # Motions of one slot can share a script (Pichu's three ftilt angles all play
                # game_attacks3): it is written and installed once.
                if fn_name in emitted:
                    continue
                emitted.add(fn_name)
                # A NATIVE move runs the source's own compiled script (templates/native.rs, "the
                # scripts"), when the module registers it and the host has every bone it uses; the
                # dumped port below stays as its fallback.
                compiled = native_script(src, nm, host_bones, sq, ratio, opts) if native else None
                if native:
                    # The script's own ArticleModule calls, for the guard's scope.
                    native_article_calls.update(re.findall(r"ArticleModule::([a-z0-9_]+)\(", extract_fn(text, nm) or ""))
                code = port_script(text, nm, fn_name, cat, host, ratio, host_bones, rep, slot_id, quarantine, opts,
                                   keep=native_keep(src, native_needs[slot_id][1]) if native else (), articles=art_map, src=src)
                if code is None:
                    continue
                fns.append("// ---- %s: %s's %s, on %s ----\n%s" % (label, src, nm, host, code))
                if compiled is not None:
                    native_scripts.append((src, nm, cat, compiled, fn_name))
                    installs.append('        .%s_acmd("%s", %s, Default)' % (cat, nm, "native_" + fn_name))
                else:
                    installs.append('        .%s_acmd("%s", %s, Default)' % (cat, nm, fn_name))
            # The source's own entry -- its flags, timing, scripts and animation -- with the host's
            # blend into it, the one field that belongs to the motion the fighter comes FROM.
            entry = json.loads(json.dumps(sentry))
            if hentry is not None:
                entry["blend_frames"] = hentry["blend_frames"]
            entries[key] = entry
            motions_done.append(kind + (" (new)" if synth else ""))
        # AN ANGLE THE SOURCE DOES NOT HAVE plays its straight version (handbook/porting-a-move.md:
        # repoint the entry at the animation the source does have), not the host's own angled move.
        for alias, straight in ANGLES.items():
            if slot_id in ("ftilt", "fsmash") and hx(straight) in entries and any(k.startswith(straight) for k in motions_done) \
                    and alias not in smove["motions"] and hx(alias) in entries:
                entries[hx(alias)] = json.loads(json.dumps(entries[hx(straight)]))
                motions_done.append("%s (plays %s)" % (alias, straight))
        # NOTHING OF THE HOST'S MOVE RUNS UNDER THE REPLACED ONE. A motion of the slot that the source
        # has no shippable version of (an animation not extracted, a hold or landing it lacks) keeps
        # the host's entry, scripts and all, and the host's hitboxes would come out of the new move:
        # Article Test's Mii Gunner forward air landed with Fox's own landing hit (2026-10-22). Such a
        # motion keeps the host's animation, and its game script, by the host's own name, is
        # registered empty: no hitbox of the host's version is left.
        done_kinds = {m.split(" ")[0] for m in motions_done}
        installed_names = {re.search(r'_acmd\("([a-z0-9_]+)"', x).group(1) for x in installs if '_acmd("' in x}
        for k in catalog.SLOT_BY_ID[slot_id][3]:
            if k in done_kinds or not motions_done:
                continue
            hrow = sq.execute("select game_script from motions where fighter=? and agent='body' and kind=?", (host, k)).fetchone()
            hgs = hrow[0] if hrow and hrow[0] else None
            if not hgs or hgs in installed_names:
                continue
            fn_name = "%s_%s_without_%s" % (slot_id, host, hgs)
            if fn_name not in emitted:
                emitted.add(fn_name)
                fns.append("// ---- %s: %s's %s plays without its hitboxes (%s has none to ship) ----\n"
                           "unsafe extern \"C\" fn %s(_agent: &mut L2CAgentBase) {}\n" % (label, host, k, src, fn_name))
                installs.append('        .game_acmd("%s", %s, Default)' % (hgs, fn_name))
                installed_names.add(hgs)
            rep.warn(slot_id, "%s has no %s that could be shipped: %s's own animation plays there, without its hitboxes" % (
                fighters[src]["name"], k, hf["name"]))
        if not motions_done:
            # Nothing shipped (no motion whose animation could be carried): the slot is the host's.
            rep.slot(slot_id, status="kept-host", label=label, source=src,
                     reason="none of %s's %s motions could be shipped; the host keeps its own" % (fighters[src]["name"], label))
            continue
        ported_slots += 1
        ported_ids.add(slot_id)
        if native:
            native_ports.append(native)
        if native:
            mine = [x for x in native_scripts if x[4].startswith("%s_%s_" % (slot_id, src))]
            rep.warn(slot_id, "native: %d of the move's scripts are %s's own compiled ones (%s); hitboxes at %s's own sizes"
                     % (len(mine), fighters[src]["name"], ", ".join(x[1] for x in mine) or "none", fighters[src]["name"]))
        rep.slot(slot_id, status="ported", label=label, source=src, motions=motions_done, ratio=round(ratio, 4),
                 klass=smove["klass"], overrides=smove.get("overrides", []), native=bool(native),
                 native_lines=len(native["lines"]) if native else 0, native_blank=len(native["blank"]) if native else 0,
                 native_params=len(native["params"]) if native else 0)

    # THE SOURCES' OWN OVERRIDES OF COMMON STATUSES (mod-builder/ANY-MOVE.md, "status overrides").
    # A normal whose source overrides the common status it runs in (Peach's aerials run her own
    # AttackAir) ports its scripts, and the status code under them is the host's. With the native
    # option on, the source's override runs here too, as a native port of that common kind -- when
    # EVERY slot that uses the status comes from that source. The status is shared (five aerials, one
    # AttackAir), so a mixed set has no single right owner, and the host's own moves under a
    # source's override would be wrong.
    if opts.get("native_specials"):
        users = status_users(db)
        ported_from = {sid: src for sid, src in (spec.get("moves") or {}).items()
                       if isinstance(src, str) and src != host and sid in ported_ids}
        taken = {k for p in native_ports for k in p["kinds"]}
        seen = set()
        for slot_id, src in sorted(ported_from.items()):
            smove = db["moves"].get(src, {}).get(slot_id) or {}
            if smove.get("klass") == 3:
                continue
            for o in smove.get("overrides") or []:
                if (src, o) in seen:
                    continue
                seen.add((src, o))
                others = sorted(x for x in users.get(o, ()) if ported_from.get(x) != src)
                if others:
                    rep.warn(slot_id, "%s overrides the %s status; its override does not run here, because %s do not come from %s "
                             "(the host's status code runs under the ported scripts)" % (
                                 fighters[src]["name"], o, ", ".join(catalog.SLOT_BY_ID.get(x, (0, x))[1] for x in others),
                                 fighters[src]["name"]))
                    continue
                key = "ov_" + o.lower()
                need = needs.analyse(src, key, {"klass": 3, "statuses": [o], "articles": []})
                plan = needs.native_plan(src, key, host, need, clone_articles=bool(opts.get("clone_articles")))
                if not plan["problems"] and any(k in taken for k in plan["kinds"]):
                    plan["problems"].append("its status is already run natively here")
                if plan["problems"]:
                    rep.warn(slot_id, "%s's own %s status code does not run here: %s (the host's runs under the ported scripts)" % (
                        fighters[src]["name"], o, "; ".join(plan["problems"])))
                    continue
                native_ports.append(plan)
                native_needs[key] = (src, need)
                taken |= set(plan["kinds"])
                for value, const in plan.get("clone", []):
                    ap = article_plan(src, const, host)
                    ckey = (src, ap["weapon"])
                    if ckey not in clone_index:
                        clone_index[ckey] = len(clones)
                        clones.append({"src": src, "weapon": ap["weapon"], "art": ap["art"], "files": ap["files"],
                                       "name": clone_name(name_id, src, ap["art"]), "donor_params": ap.get("donor_params")})
                    native_article_map.append((value, clone_index[ckey], src, ap["art"]))
                rep.warn(slot_id, "native: %s's own %s status code runs here (%d line(s)), because every slot that uses it (%s) "
                         "comes from %s" % (fighters[src]["name"], o, len(plan["lines"]),
                                            ", ".join(catalog.SLOT_BY_ID.get(x, (0, x))[1] for x in sorted(users.get(o, ()))),
                                            fighters[src]["name"]))

    # The motion list.
    ml_out = os.path.join(work, "motion_list.json")
    json.dump(ml, open(ml_out, "w", encoding="utf-8"))
    ml_bin = os.path.join(mod, "fighter", host, "motion", "body", first, "motion_list.bin")
    os.makedirs(os.path.dirname(ml_bin), exist_ok=True)
    r = subprocess.run([ML_FROM, ml_out, ml_bin], capture_output=True, text=True)
    if r.returncode != 0:
        return {"ok": False, "errors": ["motion list did not write: %s" % (r.stderr or r.stdout).strip()], "warnings": warnings}

    # Names.
    labels = [("nam_chr0_00_%s" % name_id, spec["name"]), ("nam_chr1_00_%s" % name_id, spec["name"]),
              ("nam_chr2_00_%s" % name_id, spec["name"].upper()), ("nam_chr3_00_%s" % name_id, spec["name"]),
              ("nam_stage_name_00_%s" % name_id, spec["name"])]
    xmsbt = '<?xml version="1.0" encoding="utf-16"?>\n<xmsbt>\n' + "".join(
        '\t<entry label="%s">\n\t\t<text>%s</text>\n\t</entry>\n' % (l, esc_xml(t)) for l, t in labels) + "</xmsbt>\n"
    os.makedirs(os.path.join(mod, "ui", "message"), exist_ok=True)
    with open(os.path.join(mod, "ui", "message", "msg_name.xmsbt"), "wb") as fh:
        fh.write(b"\xff\xfe" + xmsbt.encode("utf-16-le"))
    with open(os.path.join(mod, "info.toml"), "w", encoding="utf-8", newline="\n") as fh:
        # builder_id marks the folder as this character's, so a deploy never moves a mod aside that
        # merely shares the folder name (deploy.py).
        # Basic TOML strings, escaped by json's rules (a subset of TOML's): a quote or a backslash in
        # the name cannot end the string early.
        fh.write('display_name = %s\nauthors = "mod-builder"\nversion = "1.0"\ncategory = "Fighter"\n'
                 'builder_id = "%s"\n'
                 'description = %s\n'
                 % (json.dumps(spec["name"]), name_id,
                    json.dumps("%s on %s, costumes %d-%d. Generated by mod-builder/app." % (spec["name"], hf["name"], base, base + n - 1))))

    # The plugin crate.
    crate = "custom_" + name_id
    with open(os.path.join(plugin, "Cargo.toml"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(cargo_toml(crate))
    with open(os.path.join(plugin, "build.rs"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(BUILD_RS)
    shutil.copyfile(os.path.join(RAT_PLUGIN, "Cargo.lock"), os.path.join(plugin, "Cargo.lock"))
    shutil.copytree(os.path.join(RAT_PLUGIN, "src", "acmd_ext"), os.path.join(plugin, "src", "acmd_ext"))
    if clones:
        shutil.copyfile(os.path.join(HERE, "templates", "articles.rs"), os.path.join(plugin, "src", "articles.rs"))
        with open(os.path.join(plugin, "src", "articles_table.rs"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write("// @generated by mod-builder/app/generate.py: the cloned articles, in clone order.\n")
            fh.write('pub const HOST: &str = "%s";\n' % host)
            fh.write("/// %s's own articles, 0..%d (FIGHTER_%s_GENERATE_ARTICLE_*).\n" % (host, host_article_count(host) - 1, host.upper()))
            fh.write("pub const HOST_ARTICLES: i32 = %d;\n" % host_article_count(host))
            fh.write("pub static CLONES: [Clone; %d] = [\n" % len(clones))
            donor_order = []
            for cl in clones:
                dp = cl.get("donor_params")
                if dp and dp["donor"] not in donor_order:
                    donor_order.append(dp["donor"])
            for cl in clones:
                dp = cl.get("donor_params")
                fh.write('    Clone { donor: "%s", weapon: 0x%x, name: "%s", index: AtomicI32::new(-1), donor_params: %s }, // %s\'s %s\n'
                         % (cl["src"], cl["weapon"], cl["name"], "Some(%d)" % donor_order.index(dp["donor"]) if dp else "None",
                            cl["src"], cl["art"]))
            fh.write("];\n")
            fh.write(clone_one_rs(smashline_api()))
        shutil.copyfile(os.path.join(HERE, "templates", "donor_params.rs"), os.path.join(plugin, "src", "donor_params.rs"))
        with open(os.path.join(plugin, "src", "donor_params_table.rs"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write(donor_params_table(clones, spec["id"], enum_int("FIGHTER_KIND_" + host.upper()), host, name_id, base))
    native_fns, native_regs = [], []
    if native_ports:
        shutil.copyfile(os.path.join(HERE, "templates", "native.rs"), os.path.join(plugin, "src", "native.rs"))
        with open(os.path.join(plugin, "src", "native_articles.rs"), "w", encoding="utf-8", newline="\n") as fh:
            # Always, with native ports: the guard keeps the source's code off the host's articles even
            # when nothing is cloned (Mario's Cappy is Fox's Arwing shot).
            used = {x for _slot, (_src, need) in native_needs.items() for x in need.get("article_calls", [])}
            used |= {x for x in native_article_calls}
            fh.write(article_hooks(True, used, item_route=any(p.get("items") for p in native_ports)))
        sources = sorted({p["source"] for p in native_ports})
        host_kind = enum_int("FIGHTER_KIND_" + host.upper())
        # A remapped source's reads are translated only for callers in its own code (native.rs,
        # read_context), so its code's size must be known: without it, its own comparisons would see
        # the numbers here and every remapped status would misread.
        unsized = sorted({p["source"] for p in native_ports if p.get("remap") and not nro_text(p["source"])})
        if unsized:
            return {"ok": False, "errors": ["status remapping needs lua2cpp_%s.nro's header (its code size), and it "
                                            "is not on this computer" % ", lua2cpp_".join(unsized)], "warnings": warnings}
        table = ["// @generated by mod-builder/app/generate.py: the native specials' sources and params.",
                 "/// text: the size of the source module's code, from its NRO's header: a status read is",
                 "/// answered in the source's numbering only to a caller in [base, base + text).",
                 "pub struct Source { pub name: &'static str, pub base: AtomicU64, pub text: u64 }",
                 "pub const HOST_KIND: i32 = %d;" % host_kind,
                 'pub const LOG_PATH: &str = "sd:/ultimate/mod-builder/%s-native.log";' % crate,
                 "pub static SOURCES: [Source; %d] = [%s];" % (len(sources), ", ".join(
                     'Source { name: "%s", base: AtomicU64::new(0), text: 0x%x }' % (x, nro_text(x)) for x in sources)),
                 "/// Instance-work ids past the host's arrays, kept in native.rs's side table: %s" % (", ".join(
                     w for p in native_ports for _k, _v, w in p.get("shim", [])) or "none"),
                 "pub static SHIM_INT: &[i32] = &[%s];" % ", ".join("0x%x" % v for p in native_ports for k, v, _w in p.get("shim", []) if k in ("INT", "INT64")),
                 "pub static SHIM_FLOAT: &[i32] = &[%s];" % ", ".join("0x%x" % v for p in native_ports for k, v, _w in p.get("shim", []) if k == "FLOAT"),
                 "pub static SHIM_FLAG: &[i32] = &[%s];" % ", ".join("0x%x" % v for p in native_ports for k, v, _w in p.get("shim", []) if k == "FLAG"),
                 "/// Of those, the host's own ids: kept apart only while the source's code runs.",
                 "pub static SHIM_CTX: &[i32] = &[%s];" % ", ".join("0x%x" % v for p in native_ports for v in p.get("shim_ctx", [])),
                 "/// Inside a native status, the source's article number -> its clone (crate::articles).",
                 "pub static NATIVE_ARTICLES: &[(i32, usize)] = &[%s];" % ", ".join(
                     "(%d, %d)" % (v, n) for v, n, _s, _a in native_article_map),
                 "/// Inside a native status, the source's article number -> the item it makes instead: %s" % (", ".join(
                     sorted({"%s's %s" % (p["source"], name) for p in native_ports for _v, _k, name in p.get("items", [])})) or "none"),
                 "pub static NATIVE_ITEMS: &[(usize, i32, i32)] = &[%s];" % ", ".join(
                     sorted({"(%d, %d, %d)" % (sources.index(p["source"]), v, k) for p in native_ports for v, k, _n in p.get("items", [])})),
                 ("pub unsafe fn clone_id(n: usize) -> Option<i32> { crate::articles::real(n) }" if clones
                  else "pub unsafe fn clone_id(_n: usize) -> Option<i32> { None }"),
                 "/// The status kinds that run a source's code here: the article guard acts inside them.",
                 "pub static NATIVE_KINDS: &[i32] = &[%s];" % ", ".join("0x%x" % k for k in sorted({k for p in native_ports for k in p["kinds"]})),
                 "/// Which source each native status here belongs to, for status remapping.",
                 "pub static NATIVE_SOURCE: &[(i32, usize)] = &[%s];" % ", ".join(
                     "(0x%x, %d)" % (k, sources.index(p["source"])) for p in native_ports for k in p["kinds"]),
                 "/// (source, its status number, the number it is installed at here): status remapping.",
                 "pub static REMAP: &[(usize, i32, i32)] = &[%s];" % ", ".join(
                     "(%d, 0x%x, 0x%x)" % (sources.index(p["source"]), a, b) for p in native_ports for a, b in p.get("remap", [])),
                 "/// The input versions the command checker enters, in each source checker's order (needs.COMMANDS).",
                 "pub static COMMANDS: &[InputCommand] = &[%s];" % ", ".join(
                     "InputCommand { cat4: 0x%x, term: 0x%x, term2: 0x%x, kind: 0x%x, air: %s, disguise: %s }" % (
                         c["cat4"], c["term"], c.get("term2", 0), c["kind"], "true" if c["air"] else "false",
                         "true" if c.get("disguise", True) else "false")
                     for p in native_ports for c in p.get("commands", [])),
                 "/// Not spawned (cosmetic: no hitbox in any script): %s" % (", ".join(
                     "%s's %s" % (p["source"], a) for p in native_ports for a in p["suppressed"]) or "none"),
                 "/// (param object, key, the source's value): %s" % ", ".join(sorted({q[3].split(".")[0] for p in native_ports for q in p["params"]})),
                 "pub static PARAMS: &[(u64, u64, f64)] = &["]
        for p in native_ports:
            for obj, key, val, label in p["params"]:
                table.append("    (%s, %s, %r), // %s's %s" % (obj, key, float(val), p["source"], label))
        table.append("];")
        with open(os.path.join(plugin, "src", "native_table.rs"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write("\n".join(table) + "\n")
        for src_name, nm, cat, offset, fallback in native_scripts:
            si = sources.index(src_name)
            native_fns.append(
                "// %s's own compiled %s, at +0x%x in lua2cpp_%s.nro; the dumped port is the fallback\n"
                "unsafe extern \"C\" fn native_%s(agent: &mut L2CAgentBase) {\n"
                "    if !crate::native::script(%d, 0x%x, agent) {\n"
                "        %s(agent);\n"
                "    }\n}\n" % (src_name, nm, offset, src_name, fallback, si, offset, fallback))
        # The resets the sources' overrides of common statuses make to their own instance work
        # (needs.reset_ops), per (status, line): made before whatever runs on that line here.
        reset_at = {}
        for p in native_ports:
            for r in p.get("resets", []):
                op = (sources.index(p["source"]), RESET_OPS[r["op"]], r["id"], float(r["value"]))
                entry = reset_at.setdefault((r["kind"], r["line"]), {"ops": [], "why": [], "host_line": False})
                entry["host_line"] = entry["host_line"] or r.get("host_line", False)
                if op not in entry["ops"]:
                    entry["ops"].append(op)
                    entry["why"].append("%s's %s %s(%s)" % (p["source"], r["status"], r["op"], r["work"].split("_INSTANCE_WORK_ID_")[-1].lower()))

        def reset_call(kind, line):
            e = reset_at.pop((kind, line), None)
            if not e:
                return ""
            return "    // %s\n    crate::native::resets(fighter, &[%s]);\n" % (", ".join(e["why"]), ", ".join(
                "(%d, %d, 0x%x, %s)" % (s, o, i, rust_f32(v)) for s, o, i, v in e["ops"]))

        for p in native_ports:
            si = sources.index(p["source"])
            for kind, line, offset in p["lines"]:
                marker = needs.LINE_RUST[line]
                name = "native_%s_%s_%x_%s" % (p["slot"], p["source"], kind, line)
                # The line's own signature (smashline's markers): a CheckAttack takes two L2CValues.
                n_args = needs.LINE_ARGS.get(line, 0)
                params = "".join(", a%d: &L2CValue" % i for i in range(n_args))
                args = "".join(", a%d" % i for i in range(n_args))
                suffix = str(n_args) if n_args else ""
                native_fns.append(
                    "// %s's own %s line of status 0x%x, at +0x%x in lua2cpp_%s.nro\n"
                    "unsafe extern \"C\" fn %s(fighter: &mut L2CFighterCommon%s) -> L2CValue {\n"
                    "%s"
                    "    match crate::native::function%s(%d, 0x%x) {\n"
                    "        Some(f) => crate::native::run_with(fighter, %d, |fighter| f(fighter%s)),\n"
                    "        None => %s,\n"
                    "    }\n}\n" % (p["source"], line, kind, offset, p["source"], name, params, reset_call(kind, line), suffix, si, offset, si, args,
                                   # A remapped status exists only here: with no module there is no
                                   # host line to fall back on (and nothing enters it but the source).
                                   "crate::native::blank%s(fighter%s)" % (suffix, args) if kind in {b for _a, b in p.get("remap", [])}
                                   else "smashline::original_status(%s, fighter, 0x%x)(fighter%s)" % (marker, kind, args)))
                native_regs.append("        .status(%s, 0x%x, %s)" % (marker, kind, name))
            for kind, line in p["blank"]:
                n_args = needs.LINE_ARGS.get(line, 0)
                suffix = str(n_args) if n_args else ""
                call = reset_call(kind, line)
                if call:
                    name = "reset_%x_%s" % (kind, line)
                    native_fns.append("// not a line of %s's status, but resets are made there\n"
                                      "unsafe extern \"C\" fn %s(fighter: &mut L2CFighterCommon%s) -> L2CValue {\n%s"
                                      "    crate::native::blank%s(fighter%s)\n}\n" % (
                                          p["source"], name, "".join(", a%d: &L2CValue" % i for i in range(n_args)), call,
                                          suffix, "".join(", a%d" % i for i in range(n_args))))
                    native_regs.append("        .status(%s, 0x%x, %s)" % (needs.LINE_RUST[line], kind, name))
                    continue
                native_regs.append("        .status(%s, 0x%x, crate::native::blank%s) // not a line of %s's status" % (
                    needs.LINE_RUST[line], kind, suffix, p["source"]))
        # The rest run the host's own line after them, or return 0 where the host has none.
        for (kind, line) in sorted(reset_at):
            marker = needs.LINE_RUST[line]
            n_args = needs.LINE_ARGS.get(line, 0)
            args = "".join(", a%d" % i for i in range(n_args))
            name = "reset_%x_%s" % (kind, line)
            after = ("smashline::original_status(%s, fighter, 0x%x)(fighter%s)" % (marker, kind, args) if reset_at[(kind, line)]["host_line"]
                     else "crate::native::blank%s(fighter%s)" % (str(n_args) if n_args else "", args))
            native_fns.append("// the host's own %s line of status 0x%x, after the sources' resets\n"
                              "unsafe extern \"C\" fn %s(fighter: &mut L2CFighterCommon%s) -> L2CValue {\n%s"
                              "    %s\n}\n" % (line, kind, name, "".join(", a%d: &L2CValue" % i for i in range(n_args)),
                                              reset_call(kind, line), after))
            native_regs.append("        .status(%s, 0x%x, %s)" % (marker, kind, name))
        native_regs.append("        .on_start(crate::native::on_start)")
        if any(p.get("commands") for p in native_ports):
            native_regs.append("        .on_line(Main, crate::native::commands_frame)")
    with open(os.path.join(plugin, "src", "lib.rs"), "w", encoding="utf-8", newline="\n") as fh:
        header = PLUGIN_HEADER % {"costumes": ", ".join(map(str, costumes)), "crate": crate}
        if native_ports:
            header = header.replace("mod moves;\n", "mod moves;\nmod native;\n").replace(
                "    moves::install();\n", "    native::install();\n    moves::install();\n")
        if clones:
            # Cloned first, before anything else this plugin installs.
            header = header.replace("mod moves;\n", "mod articles;\nmod moves;\n").replace(
                "pub fn main() {\n", "pub fn main() {\n    articles::install();\n")
        # Every log goes through a writer thread (templates/cardlog.rs), started before anything
        # can log: the game thread never touches the card. The move log (templates/movelog.rs) is in
        # every character: what it did, from the game, beside what a test saw.
        shutil.copyfile(os.path.join(HERE, "templates", "cardlog.rs"), os.path.join(plugin, "src", "cardlog.rs"))
        shutil.copyfile(os.path.join(HERE, "templates", "movelog.rs"), os.path.join(plugin, "src", "movelog.rs"))
        with open(os.path.join(plugin, "src", "movelog_names.rs"), "w", encoding="utf-8", newline="\n") as nf:
            nf.write(movelog_names(spec, crate, host, ml, native_ports, native_needs))
        header = header.replace("mod acmd_ext;\n", "mod acmd_ext;\nmod cardlog;\nmod movelog;\n").replace(
            "pub fn main() {\n", "pub fn main() {\n    cardlog::install();\n")
        fh.write(header)
    with open(os.path.join(plugin, "src", "moves.rs"), "w", encoding="utf-8", newline="\n") as fh:
        # The name sits in a // comment: one line, whatever validate let through.
        fh.write(MOVES_HEADER % {"name": re.sub(r"[\x00-\x1f\x7f]", " ", spec["name"]), "host": host, "first": base, "last": base + n - 1})
        fh.write("\n".join(fns))
        if native_fns:
            fh.write("\n// ---- native specials: the source's own status functions and scripts (src/native.rs) ----\n")
            fh.write("\n".join(native_fns))
        fh.write("\npub fn install() {\n")
        movelog_regs = ["        .on_start(crate::movelog::on_start)", "        .on_line(Main, crate::movelog::frame)"]
        fh.write('    Agent::new("%s")\n        .set_costume(crate::COSTUMES.to_vec())\n%s\n        .install();\n'
                 % (host, "\n".join(installs + native_regs + movelog_regs)))
        fh.write("}\n")
    if clones:
        # The ArticleModule calls the ported scripts make with a clone's virtual id (templates/articles.rs).
        with open(os.path.join(plugin, "src", "articles_hooks.rs"), "w", encoding="utf-8", newline="\n") as fh:
            used = set(re.findall(r"ArticleModule::([a-z0-9_]+)\(", "\n".join(fns)))
            fh.write(article_hooks(True, used, router="crate::articles::route(boma, a0)", prefix="clone_", probe=True))
        sigs = binding_sigs("ArticleModule")
        unrouted = sorted(f for f in used if f in sigs and any("Vector3f" in t and not t.startswith("*") for t in sigs[f][0] + [sigs[f][1]]))
        if unrouted:
            rep.say("note: %s take a phx::Vector3f by value, so no hook routes a clone's id through them; a ported "
                    "script that calls one with a cloned article does nothing there" % ", ".join("ArticleModule::" + f for f in unrouted))

    # The source effects, transplanted (the option): every donor effect the generated scripts name,
    # merged into one archive by tools/build-effects.py (EffectConverter + effmerge, the Smash
    # Ultimate Modding Workshop's transplant), shipped under effect/fighter/<host>/transplant/, and
    # declared by gen-config under fighter/<host>/cmn. Without the archive the names spawn nothing.
    if opts.get("effects") == "source":
        if not opts.get("_effect_donors"):
            rep.warn("effects", "no donor effect archive is on this machine (work/effects/arc); sys_* only")
        else:
            # The cloned articles' own effects come too (a pure-effect projectile is invisible
            # without them): --weapon donor:article for each clone.
            weapon_args = [x for cl in clones for x in ("--weapon", "%s:%s" % (cl["src"], cl["art"]))]
            r = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "tools", "build-effects.py"),
                                "--src", os.path.join(plugin, "src"), "--ship", mod, "--fighter", host,
                                "--name", name_id, "--no-articles", "--lenient"] + weapon_args, capture_output=True, text=True)
            if r.returncode != 0:
                rep.warn("effects", "the transplant did not build, so donor effects will not show: %s"
                         % (r.stderr or r.stdout).strip()[-300:])
            else:
                say(r.stdout.strip())
                rep.say(r.stdout.strip())

    # THE BODY IS SHIPPED, NOT SHARED, when the host's vanilla files are on disk. Shared from the
    # host's c0K (share-to-added), the added costume takes whatever a skin on the card did to c0K:
    # the first hardware test of a generated character (Test Fox, 2026-10-21) drew nothing but a
    # scrap of the face, because "Melee style Fox" replaces Fox's numshb/numdlb/numatb in every
    # costume and the added slot read them out of step with the rest. A copy of the vanilla files
    # under c<base+K> is the costume's own, whatever else is installed. gen-config shares only what
    # the mod does not ship, so shipping them is the whole change.
    body = body_files(host, n)
    if body["missing"]:
        rep.warn("body", "%d of %d of %s's model files are not on disk (work/builder/vanilla), so the body is SHARED from "
                 "%s's costumes: a skin over %s on the card can break it. Fetch the host's files (Build tab, Smash running) "
                 "and generate again." % (len(body["missing"]), len(body["paths"]), hf["name"], hf["name"], hf["name"]))
    else:
        for path in body["paths"]:
            m = re.match(r"^fighter/%s/model/([a-z0-9_]+)/c(\d\d)/(.+)$" % host, path)
            k = int(m.group(2))
            dst = os.path.join(mod, "fighter", host, "model", m.group(1), "c%d" % (base + k), *m.group(3).split("/"))
            if os.path.exists(dst):
                continue   # a ported move's own file (an article model) wins
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copyfile(os.path.join(VANILLA, *path.split("/")), dst)
        rep.say("body: %d vanilla model file(s) shipped for c%d-c%d" % (len(body["paths"]), base, base + n - 1))

    # THE CLONED ARTICLES' FILES, as real copies in every one of the host's own costumes and in this
    # character's: every fighter of the host kind preloads every article the kind owns, at its own
    # costume (Rat of Doom's two crashes, tools/gen-config.py "the added articles").
    host_costume_dirs = sorted({m.group(1) for m in (re.match(r"^fighter/%s/[^/]+/[^/]+/(c0[0-7])/" % host, x) for x in arc_list()) if m})
    for cl in clones:
        for path in cl["files"]:
            m = re.match(r"^fighter/%s/(model|motion)/%s/c00/(.+)$" % (re.escape(cl["src"]), re.escape(cl["art"])), path)
            for cdir in host_costume_dirs + ["c%d" % c for c in costumes]:
                dst = os.path.join(mod, "fighter", host, m.group(1), cl["name"], cdir, *m.group(2).split("/"))
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                shutil.copyfile(os.path.join(VANILLA, *path.split("/")), dst)
        rep.say("article %s: %d file(s) in %d costume folder(s)" % (cl["name"], len(cl["files"]), len(host_costume_dirs) + len(costumes)))

    # THE DONOR PARAM FILES of every weapon cloned with donor params, as copies under new paths (never
    # the donor's own), declared under directories a match loads: this character's own costumes for
    # a weapon that reads them when it spawns (gen-config --costume-extra), and the host's own eight
    # too for one whose class reads them as every fighter of the kind loads (--host-extra). Not
    # fighter/<host>/cmn: a match never loads it (Article Test's copy was found and never resident,
    # 2026-10-22).
    costume_extra, host_extra = [], []
    for cl in clones:
        dp = cl.get("donor_params")
        if not dp:
            continue
        for src_path in dp["param_files"]:
            dst = donor_copy_path(host, name_id, dp["donor"], src_path)
            if dst in costume_extra or dst in host_extra:
                continue
            os.makedirs(os.path.join(mod, *dst.split("/")[:-1]), exist_ok=True)
            shutil.copyfile(game_file(src_path), os.path.join(mod, *dst.split("/")))
            (host_extra if dp.get("setup") else costume_extra).append(dst)
        rep.say("donor params for %s's %s: made %s from %s" % (dp["donor"], cl["art"],
            "at fighter initialisation" if dp.get("setup") else "at its first spawn", ", ".join(
            donor_copy_path(host, name_id, dp["donor"], x) for x in dp["param_files"])))

    # THE CLONES' OWN PARAMS, IN THE HOST'S vl.prc UNDER THE CLONE'S NAME. smashline 1.6 answers a
    # clone weapon's param reads from the host's param object, keeping only `param_<clone name>`
    # (its params.rs, init_fighter_p_object) and mapping the donor's `param_<article>` onto it. With
    # none there, Article Test's Mii Gunner bullet read its life as 0 and expired on its first frame,
    # every shot (2026-10-22) -- Rat of Doom's Ptooie ball did the same on 10-18, and Rat ships
    # param_spikeball in Pikachu's vl.prc for it. The donor's own object is copied under the clone's
    # name (tools/prc-tool vlmerge --as). Ships the host's whole vl.prc, so two characters on one
    # host that both clone conflict there: one's clones would read nothing.
    # NOT SHIPPED IS NOT BUILT. A clone whose donor has the object and does not get it here plays
    # as a weapon that dies on its first frame, which looks like "no projectile" on the console and
    # took six rebuilds to find; so it is an error, checked against the file actually written. A
    # donor whose vl.prc has no such object at all reads none of its params by that name.
    vl_adds, vl_errors = [], []
    for cl in clones:
        donor_vl = game_file("fighter/%s/param/vl.prc" % cl["src"])
        if donor_vl:
            vl_adds.append((cl, donor_vl, "param_%s" % cl["art"], "param_%s" % cl["name"]))
        else:
            vl_errors.append("%s's vl.prc is not on this computer, so %s's clone %s gets none of its params "
                             "(its life would read 0)" % (cl["src"], cl["art"], cl["name"]))
    host_vl = game_file("fighter/%s/param/vl.prc" % host)
    if vl_adds and not (host_vl and os.path.isfile(VLMERGE) and os.path.isfile(VLKEYS)):
        vl_errors.append("no %s vl.prc, or tools/prc-tool is not built (vlmerge, vlkeys): the clones' params "
                         "cannot be shipped" % host)
    elif vl_adds:
        out_vl = os.path.join(mod, "fighter", host, "param", "vl.prc")
        os.makedirs(os.path.dirname(out_vl), exist_ok=True)
        shutil.copyfile(host_vl, out_vl)
        added, wanted = [], []
        for cl, donor_vl, obj, as_name in vl_adds:
            r = subprocess.run([VLMERGE, "--as", as_name, out_vl, donor_vl, obj, out_vl], capture_output=True, text=True)
            if r.returncode == 0:
                added.append(as_name)
                wanted.append(as_name)
            elif "donor has no " in (r.stderr + r.stdout):
                rep.say("%s's vl.prc has no %s: its clone %s reads no params by that name" % (cl["src"], obj, cl["name"]))
            else:
                vl_errors.append("%s's %s could not be copied in as %s (%s)" % (
                    cl["src"], obj, as_name, (r.stderr or r.stdout).strip()[-160:]))
        have = set()
        if added:
            r = subprocess.run([VLKEYS, out_vl], capture_output=True, text=True)
            for m in re.finditer(r"^\s+0x([0-9a-f]+)\s", r.stdout, re.M):
                have.add(int(m.group(1), 16))
        missing = [n for n in wanted if h40(n) not in have]
        if missing:
            vl_errors.append("the shipped %s vl.prc lacks %s: those clones' lives would read 0" % (host, ", ".join(missing)))
        if added and not missing:
            rep.say("the clones' params, in %s's vl.prc (checked in the file written): %s" % (host, ", ".join(added)))
            with open(os.path.join(out, VL_ADDS), "w", encoding="utf-8", newline="\n") as fh:
                json.dump({"host": host, "adds": [["fighter/%s/param/vl.prc" % cl["src"], obj, as_name]
                                                  for cl, _dv, obj, as_name in vl_adds if as_name in added]}, fh, indent=1)
        elif not added:
            os.remove(out_vl)
    if vl_errors:
        return {"ok": False, "errors": vl_errors, "warnings": warnings}

    # config.json, from the files actually generated.
    listing = os.path.join(work, "listing.txt")
    files = []
    for b, _d, names in os.walk(mod):
        for f in names:
            files.append(os.path.relpath(os.path.join(b, f), mod).replace(os.sep, "/"))
    with open(listing, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("".join(p + "\n" for p in sorted(files)))
    r = subprocess.run([sys.executable, "-I", GEN_CONFIG, "--fighter", host, "--costume-list", ",".join(map(str, costumes)),
                        "--name", name_id, "--listing", listing, "--out", os.path.join(mod, "config.json")] +
                       (["--costume-extra", ",".join(costume_extra)] if costume_extra else []) +
                       (["--host-extra", ",".join(host_extra)] if host_extra else []),
                       capture_output=True, text=True)
    if r.returncode != 0:
        return {"ok": False, "errors": ["gen-config failed: %s" % (r.stderr or r.stdout).strip()], "warnings": warnings}
    rep.say(r.stdout.strip())

    # The roster row and its stats, for the roster owner.
    stat_types = {f["name"]: f["type"] for f in db["stats"]["fields"]}
    fields = []
    for k, v in sorted((spec.get("stats") or {}).items()):
        t = stat_types.get(k)
        if t == "hash40":
            iv = enum_int(v)
            if iv is None:
                rep.warn("stats", "%s = %s is not a game constant; left as the host's" % (k, v))
                continue
            fields.append({"hash": hx(k), "name": k, "type": "enum", "value": iv})
        else:
            fields.append({"hash": hx(k), "name": k, "type": t, "value": v})
    roster = {
        "format": 1,
        "name": spec["name"], "name_id": name_id,
        "ui_chara": hx("ui_chara_" + name_id), "layout": hx("ui_chara_" + name_id + "_00"),
        "host": host, "host_ui_chara": hx("ui_chara_" + HOST_UI_CHARA.get(host, host)),
        "host_layout": hx("ui_chara_" + HOST_UI_CHARA.get(host, host) + "_00"),
        "costumes": costumes,
        "stats": fields,
        "generated": time.strftime("%Y-%m-%d %H:%M:%S"),
    }
    os.makedirs(os.path.join(out, "roster"), exist_ok=True)
    json.dump(roster, open(os.path.join(out, "roster", name_id + ".json"), "w", encoding="utf-8"), indent=2)
    # The same row in the form the roster owner reads (pikachu-moveset/plugin/src/charaslot/roster.rs):
    # key=value lines, so the plugin needs no parser crate.
    # The host's FIGHTER_KIND, from the game's own constant table (tools/ssbu.py const). Not
    # scales.tsv's index: that is the fighter_param ROW, and Pikachu's row is 7 while his kind is 8.
    kind = enum_int("FIGHTER_KIND_" + host.upper())
    if kind is None:
        return {"ok": False, "errors": ["no FIGHTER_KIND_%s in the game's constant table" % host.upper()], "warnings": warnings}
    code = {"float": "f", "int": "i", "bool": "b", "enum": "e"}
    lines = ["# @generated by mod-builder/app/generate.py: %s on %s" % (spec["name"], hf["name"]),
             "format=1", "name=%s" % spec["name"].replace("\n", " "), "name_id=%s" % name_id, "kind=%d" % kind,
             "ui_chara=%s" % roster["ui_chara"], "layout=%s" % roster["layout"],
             "host_ui_chara=%s" % roster["host_ui_chara"], "host_layout=%s" % roster["host_layout"],
             "costumes=%s" % ",".join(map(str, costumes))]
    for f in fields:
        v = f["value"]
        if f["type"] == "bool":
            v = 1 if v else 0
        elif f["type"] == "float":
            v = repr(float(v))
        lines.append("stat=%s;%s;%s;%s" % (f["hash"], code[f["type"]], v, f["name"]))
    # The dodges and rolls (fighter_param_motion): no per-instance copy, read by the status scripts,
    # so the roster owner answers them in its script-param hook for this character, as it does Rat
    # of Doom's air dodges. Answered as floats, the table's own type.
    mtypes = {f["name"]: f["type"] for f in db.get("motion", {}).get("fields", [])}
    for k, v in sorted((spec.get("motion") or {}).items()):
        if k in mtypes and isinstance(v, (int, float)) and not isinstance(v, bool):
            lines.append("motion=%s;f;%r;%s" % (hx(k), float(v), k))
    with open(os.path.join(out, "roster", name_id + ".row"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(lines) + "\n")

    result = {
        "ok": True, "id": spec["id"], "out": os.path.relpath(out, ROOT).replace(os.sep, "/"),
        "errors": [], "warnings": warnings,
        "slots": rep.slots, "notes": rep.lines,
        "counts": {"ported": ported_slots, "scripts": len(fns), "animations": shipped_anims,
                   "files": len(files) + 1, "stats": len(fields)},
        # Which of the builder's experimental parts this character uses, for the Build tab: each has
        # its own hardware test (mod-builder/ANY-MOVE.md), so a report says which are in play.
        "features": {
            "native_moves": sorted({p["slot"] for p in native_ports if not p["slot"].startswith("ov_")}),
            "overrides": sorted({p["slot"][3:] for p in native_ports if p["slot"].startswith("ov_")}),
            "remapped": sum(len(p.get("remap", [])) for p in native_ports),
            "context_shims": sum(len(p.get("shim_ctx", [])) for p in native_ports),
            # (status, line) pairs where a source's reset of its own instance work is made here
            "resets": len({(r["kind"], r["line"]) for p in native_ports for r in p.get("resets", [])}),
            # the input versions the command checker enters (needs.COMMANDS)
            "commands": [c["what"] for p in native_ports for c in p.get("commands", [])],
            "clones": [c["art"] for c in clones],
            "donor_params": sorted({c["donor_params"]["donor"] for c in clones if c.get("donor_params")}),
        },
        "seconds": round(time.time() - t0, 1),
        "spec_digest": spec_digest(spec),
        "generator": generator_digest(),
    }
    json.dump(result, open(os.path.join(out, "report.json"), "w", encoding="utf-8"), indent=2)
    return result


# The game's own files, pulled from the running game's data.arc (tools/arc-fetch.sh: arc-pull through
# libarc_network, which reads rom:/data.arc, so they are vanilla whatever mods the card has).
VANILLA = os.path.join(ROOT, "work", "builder", "vanilla")
EXTRACTED = os.path.join(ROOT, "extracted")


def movelog_names(spec, crate, host, ml, native_ports, native_needs):
    """templates/movelog.rs's table: the status names at their numbers here (the host's, then each
    ported source's own at the number it is installed at), the source numbers of those, and the
    motion list's names."""
    c = needs.consts()
    labels = param_labels()
    by_value = {}
    for name, v in c.items():
        if name.endswith(("_NUM", "_TERM", "_PREV")) or "_STATUS_KIND_" not in name or not 0 <= v <= 0x7fffffff:
            continue
        if name.startswith("FIGHTER_STATUS_KIND_") or name.startswith("FIGHTER_%s_STATUS_KIND_" % host.upper()):
            by_value.setdefault(v, []).append(name)
    names = {v: sorted(ns, key=lambda n: (not n.startswith("FIGHTER_%s_" % host.upper()), len(n)))[0] for v, ns in by_value.items()}
    sources = []
    for p in native_ports:
        src = p["source"]
        remap = dict((b, a) for a, b in p.get("remap", []))
        need = next((nd for _slot, (s2, nd) in native_needs.items() if s2 == src and set(p["kinds"]) & {
            remap.get(k, k) for k in p["kinds"]}), None)
        theirs_names = {st["value"]: st["kind"] for st in (need or {}).get("statuses", []) if st.get("value") is not None and st.get("kind")}
        for k in p["kinds"]:
            theirs = remap.get(k, k)
            names[k] = theirs_names.get(theirs) or names.get(k) or "?"
            sources.append((k, src, theirs))
    short = lambda n: n.replace("FIGHTER_STATUS_KIND_", "").replace("_STATUS_KIND_", ":").replace("FIGHTER_", "", 1) if n else "?"
    motions = []
    for h in sorted(ml.get("list", {})):
        try:
            hv = int(h, 16)
        except ValueError:
            continue
        nm = labels.get(hv)
        if nm:
            motions.append((hv, nm))
    out = ["// @generated by mod-builder/app/generate.py: templates/movelog.rs's names.",
           "pub const ON: bool = %s;" % ("false" if (spec.get("options") or {}).get("move_log") is False else "true"),
           'pub const LOG_PATH: &str = "sd:/ultimate/mod-builder/%s-moves.log";' % crate,
           'pub const NAME: &str = "%s";' % re.sub(r'[\\"\x00-\x1f]', " ", spec["name"]),
           'pub const BUILT: &str = "%s";' % time.strftime("%Y-%m-%d %H:%M"),
           "pub static STATUS_NAMES: &[(i32, &str)] = &[%s];" % ", ".join(
               '(0x%x, "%s")' % (v, short(n)) for v, n in sorted(names.items())),
           "/// (the number here, the source, its own number): the statuses that run a source's code.",
           "pub static SOURCE_NUMBERS: &[(i32, &str, i32)] = &[%s];" % ", ".join(
               '(0x%x, "%s", 0x%x)' % x for x in sorted(set(sources))),
           "pub static PORTED: &[i32] = &[%s];" % ", ".join("0x%x" % k for k in sorted({x[0] for x in sources})),
           "pub static MOTION_NAMES: &[(u64, &str)] = &[%s];" % ", ".join('(0x%x, "%s")' % m for m in motions)]
    return "\n".join(out) + "\n"


def nro_text(fighter):
    """The code size of lua2cpp_<fighter>.nro (its NRO header's text size), or 0 when it is not here."""
    for d in (needs.NRO_DIR, os.path.join(ROOT, "vendor", "nro", "prebuilt", "nro", "release")):
        try:
            with open(os.path.join(d, "lua2cpp_%s.nro" % fighter), "rb") as fh:
                head = fh.read(0x40)
        except OSError:
            continue
        if head[0x10:0x14] == b"NRO0":
            return int.from_bytes(head[0x24:0x28], "little")
    return 0


def game_file(path):
    """A game file on disk: the copy pulled from the running game (VANILLA), else the extracted
    archive, which is the same game: all 503 files the two share were identical (2026-10-22)."""
    for root in (VANILLA, EXTRACTED):
        q = os.path.join(root, *path.split("/"))
        if os.path.isfile(q):
            return q
    return None
ARC_PATHS = os.path.join(ROOT, "work", "acquire", "arc-paths.txt")
_ARC_LIST = None


def arc_list():
    global _ARC_LIST
    if _ARC_LIST is None:
        _ARC_LIST = [l.strip() for l in open(ARC_PATHS, encoding="utf-8", errors="replace")] if os.path.isfile(ARC_PATHS) else []
    return _ARC_LIST


def body_files(host, colours):
    """The host's model files for the costumes the colours wear (colour K wears c0K): every part
    (body, and props like Fox's blaster), from the archive's own file list. {paths, missing}."""
    pat = re.compile(r"^fighter/%s/model/[a-z0-9_]+/c(0[0-7])/" % re.escape(host))
    want = {"%02d" % k for k in range(min(colours, 8))}
    paths = [p for p in arc_list() if (lambda m: m and m.group(1) in want)(pat.match(p))]
    missing = [p for p in paths if not os.path.isfile(os.path.join(VANILLA, *p.split("/")))]
    return {"paths": paths, "missing": missing}


def vanilla_needed(spec, db=None):
    """The arc paths a spec's character needs from the game and does not have yet, for the fetch:
    its host's body, and the files of every article its ported moves would clone."""
    need = list(body_files(spec["host"], int(spec.get("colours") or 1))["missing"])
    if (spec.get("options") or {}).get("clone_articles"):
        db = db or gamedb.load()
        for slot, src in (spec.get("moves") or {}).items():
            m = db["moves"].get(src, {}).get(slot) if isinstance(src, str) else None
            for a in (m or {}).get("articles") or []:
                plan = article_plan(src, a, spec["host"])
                if plan.get("ok_but_files"):
                    need += [p for p in plan["files"] if not os.path.isfile(os.path.join(VANILLA, *p.split("/")))]
                    need += [p for p in (plan.get("donor_params") or {}).get("param_files", []) if not game_file(p)]
    return sorted(set(need))


def effects_needed(spec, db=None):
    """The effect archives a spec's character needs and does not have, for the fetch (into
    work/effects/arc): with the source-effects option, each source's, and each cloned article's donor's."""
    if (spec.get("options") or {}).get("effects") != "source":
        return []
    have = local_effect_donors()
    arc = set(arc_list())
    want = {src for src in (spec.get("moves") or {}).values() if isinstance(src, str) and src != spec.get("host")}
    return sorted("effect/fighter/%s/ef_%s.eff" % (f, f) for f in want
                  if f not in have and "effect/fighter/%s/ef_%s.eff" % (f, f) in arc)


ARTICLE_AUDIT = os.path.join(ROOT, "work", "builder", "article-audit.json")
_AUDIT = (None, None)


def article_verdicts():
    """The donor-param audit's verdicts, re-read whenever the file changes: a re-run audit (the
    descriptor callbacks were added 2026-10-21) must reach a server that is already running."""
    global _AUDIT
    try:
        mtime = os.path.getmtime(ARTICLE_AUDIT)
    except OSError:
        mtime = None
    if _AUDIT[0] != mtime or _AUDIT[1] is None:
        try:
            a = json.load(open(ARTICLE_AUDIT, encoding="utf-8"))
            _AUDIT = (mtime, a["verdicts"] if a.get("controls_ok") else {})
        except (OSError, ValueError, KeyError):
            _AUDIT = (mtime, {})
    return _AUDIT[1]


# Clones the SSBU modding community reports crashing (mod-builder/docs/discord-research-2026-10-21.md,
# section 3): most DLC fighters' articles (C#, 12/2023), hosts with ten or more articles of their own
# (PhazoGanon, 7/2025), Snake as a host (C#) and Kirby as a host (C#, mRama, 4/2024).
DLC_DONORS = {"packun", "jack", "brave", "buddy", "dolly", "master", "tantan", "pickel", "edge", "eflame", "elight", "demon", "trail"}
NO_CLONE_HOSTS = {"kirby", "snake"}
MAX_HOST_ARTICLES = 10


def article_plan(src, const, host=None):
    """Whether a source's article can be cloned onto a host, and what it takes:
    {const, art, weapon (WEAPON_KIND_* value), files (its arc paths, c00), why (when it cannot)}.

    It can when its WEAPON_KIND exists, the donor-param audit calls it clean
    (work/builder/article-audit.json, tools/check-article-donor-params.sh with AUDIT_IN), the
    archive has files for it, and neither the donor nor the host (when given) is one the community
    reports crashing. `ok_but_files` means everything but the files being on disk."""
    m = re.match(r"^FIGHTER_([A-Z0-9]+)_GENERATE_ARTICLE_([A-Z0-9_]+)$", const)
    out = {"const": const, "files": []}
    if not m:
        out["why"] = "not an article constant"
        return out
    if src in DLC_DONORS:
        out["why"] = "%s's own articles are DLC, and modders report most of those crash when cloned" % src
        return out
    if host in NO_CLONE_HOSTS or (host and host_article_count(host) >= MAX_HOST_ARTICLES):
        out["why"] = "%s can't take more articles: modders report a crash on a host %s" % (
            host, "like it" if host in NO_CLONE_HOSTS else "with ten or more of its own")
        return out
    art = article_dir(src, m.group(2).lower())
    out["art"] = art
    # An echo's code names its base's constants (Toon Link's arrow is FIGHTER_LINK_GENERATE_ARTICLE_
    # BOWARROW), but the id is an index into the SOURCE's own article table, whose weapon is its own:
    # WEAPON_KIND_TOONLINK_BOWARROW, not Link's. The constant's prefix only when the source has none.
    wk = "WEAPON_KIND_%s_%s" % (src.upper(), m.group(2))
    if wk not in needs.consts():
        wk = "WEAPON_KIND_%s_%s" % (m.group(1), m.group(2))
    wv = needs.consts().get(wk)
    item = needs.article_item(src, const)
    if item:
        out["item"] = item
        out["why"] = "%s is %s (%s), and only weapons are cloned" % (art, "an item" if wv is None else "an item's carrier", item)
        return out
    if wv is None:
        out["why"] = "%s is not a weapon (no WEAPON_KIND of that name)" % art
        return out
    out["weapon"] = wv
    # A WEAPON NAME THE BODY ALREADY HAS: smashline #87 panics at boot on it ("its param_<name>
    # lookups would be remapped to the clone"), because there a clone runs as a kind of its own and
    # finds its params by name: Falco's blaster on Fox, Mario's fireball on Luigi. 97 weapon names
    # are shared that way. Under 1.6 a clone runs as its donor's kind, and the name never matters.
    wname = wk.split("_", 3)[3] if wk.count("_") >= 3 else ""
    if host and smashline_api() == "87" and "WEAPON_KIND_%s_%s" % (host.upper(), wname) in needs.consts():
        out["why"] = "%s has an article named %s of its own, and the two would share its settings" % (host, wname.lower())
        return out
    v = article_verdicts().get("%s:%s" % (src, wk))
    if v is None:
        out["why"] = "%s has not been audited (run the donor-param audit)" % art
        return out
    if not v["clean"]:
        # DIRTY ONLY IN ITS SPAWN CALLBACK: the character makes the donor's param object itself, at
        # the start of the match and through the game's own creator, and guards the callback
        # (templates/donor_params.rs). A dirty vtable slot runs where no guard reaches (the rope's
        # slot 3 ran at match load), so those stay refused.
        callbacks = v.get("dirty_callbacks") or []
        vl = "fighter/%s/param/vl.prc" % src
        expr = "fighter/%s/param/expression_vl.prc" % src
        kind = needs.consts().get("FIGHTER_KIND_%s" % src.upper())
        arc = set(arc_list())
        # DIRTY IN ITS CLASS TOO ("setup" mode): pooled weapons are given their kind while the match
        # loads, for every fighter of the host kind, so the object must exist by then. The character
        # ships a copy of the donor's vl.prc that loads with the kind (fighter/<host>/cmn) and makes
        # the object in its own hook on fighter setup (templates/donor_params.rs).
        if (kind is not None and vl in arc and all(c.startswith("on_init ") for c in callbacks)
                and (callbacks or v.get("dirty_slots"))):
            out["donor_params"] = {"donor": src, "kind": kind, "vl": h40(vl),
                                   "expr": h40(expr) if expr in arc else 0,
                                   "guards": sorted(int(c.split()[1], 16) for c in callbacks),
                                   "setup": bool(v.get("dirty_slots")),
                                   # THE COPIES, IN EITHER MODE: the donor's own file is never loaded mid-
                                   # match for a fighter that isn't in it. Article Test's guard declined
                                   # every bullet ("vl.prc not resident", 10-22); the copy loads with the
                                   # body, so the object can be made from it.
                                   "param_files": [vl] + ([expr] if expr in arc else [])}
        else:
            out["why"] = "%s's own code reads %s's param entry unguarded (%d function(s)%s): it would crash without %s in the match" % (
                art, src, v["unguarded_fns"], ", in its class" if v.get("dirty_slots") else "", src)
            return out
    pat = re.compile(r"^fighter/%s/(model|motion)/%s/c00/" % (re.escape(src), re.escape(art)))
    out["files"] = [x for x in arc_list() if pat.match(x)]
    if not out["files"]:
        out["why"] = "the archive has no files for %s" % art
        return out
    out["ok_but_files"] = True
    missing = [x for x in out["files"] if not os.path.isfile(os.path.join(VANILLA, *x.split("/")))] + [
        x for x in (out.get("donor_params") or {}).get("param_files", []) if not game_file(x)]
    if missing:
        out["why"] = "%d of %s's %d files are not on disk: fetch them (Build tab, Smash running)" % (
            len(missing), art, len(out["files"]) + len((out.get("donor_params") or {}).get("param_files", [])))
        return out
    out["ok"] = True
    return out


_STATUS_USERS = None


def status_users(db):
    """{common status dir: the slots that run in it}, from every fighter's overrides in the move
    database: AttackAir -> the five aerials, Attack -> the jabs, Throw -> the four throws."""
    global _STATUS_USERS
    if _STATUS_USERS is None:
        out = {}
        for _f, moves in db["moves"].items():
            for slot, m in moves.items():
                if m and m.get("klass") != 3:
                    for o in m.get("overrides") or []:
                        out.setdefault(o, set()).add(slot)
        _STATUS_USERS = out
    return _STATUS_USERS


def remap_statuses(host, slot_id, need, plan, native_ports, native_needs):
    """The plan with every own status that collides moved to a free number: above the host's status
    count, its own kinds, and every number another native port here already took. A collision is
    what needs.collisions finds: a host status whose slot is not being ported natively, or another
    port's status. plan["remap"] = [(the source's number, the number here)]; the lines register at
    the new numbers, and the host keeps its own status at the old one, so no line of it is blanked."""
    c = needs.consts()
    hk = needs.host_kinds(host)
    replaced = set(native_needs) | {slot_id}
    in_use = {v for v, (_name, slot) in hk.items() if slot not in replaced}
    taken = {k for p in native_ports for k in p["kinds"]}
    own = sorted({st["value"] for st in need.get("statuses", []) if st.get("own") and st.get("value") is not None})
    # The first free number is the host's status COUNT (FIGHTER_<HOST>_STATUS_KIND_NUM, Fox's 0x1EA),
    # where the community numbers custom statuses from, or past anything already in use.
    top = max([c.get("FIGHTER_%s_STATUS_KIND_NUM" % host.upper(), 0)] +
              [k + 1 for k in list(hk) + list(taken) + own + [h for p in native_ports for _s, h in p.get("remap", [])]])
    remap = []
    for v in own:
        if v in in_use or v in taken:
            remap.append((v, top))
            top += 1
    moved = dict(remap)
    out = dict(plan)
    out["remap"] = remap
    out["lines"] = [(moved.get(k, k), line, off) for k, line, off in plan["lines"]]
    out["blank"] = [(k, line) for k, line in plan["blank"] if k not in moved]
    out["kinds"] = sorted({moved.get(k, k) for k in plan["kinds"]})
    return out


# needs.reset_ops's ops as templates/native.rs `resets` numbers them.
RESET_OPS = {"off_flag": 0, "on_flag": 1, "set_int": 2, "set_float": 3}


def rust_f32(v):
    """A float as a Rust literal the compiler takes for an f32: 0.0, -1.5, 1e-05."""
    s = repr(float(v))
    return s if any(c in s for c in ".en") else s + ".0"


def donor_copy_path(host, name_id, donor, src_path):
    """Where a setup-mode donor's param file ships: a new path, loaded with the host kind (cmn)."""
    return "fighter/%s/param/%s_%s_%s" % (host, name_id, donor, os.path.basename(src_path))


def donor_params_table(clones, char_id, host_kind, host, name_id, base=None):
    """donor_params_table.rs: the donors whose param objects this character makes, and one guard per
    spawn callback that reads them (templates/donor_params.rs). Empty when no clone needs it."""
    donors, guards = [], []
    for cl in clones:
        dp = cl.get("donor_params")
        if not dp:
            continue
        if dp["donor"] not in [d["donor"] for d in donors]:
            donors.append(dp)
        i = [d["donor"] for d in donors].index(dp["donor"])
        for off in dp["guards"]:
            if off not in [g for g, _ in guards]:
                guards.append((off, i))
    if len(donors) > 16:
        raise ValueError("more than 16 donor param objects")
    lines = ["// @generated by mod-builder/app/generate.py: whose param objects this character makes.",
             'pub const LOG_PATH: &str = "sd:/ultimate/mod-builder/custom_%s-articles.log";' % char_id,
             "pub const HOST_KIND: i32 = %d;" % host_kind,
             "/// A file this character's own costume loads, for the residency probe's control (donor_params.rs).",
             "pub const PROBE_FILE: u64 = 0x%x; // %s" % (h40("fighter/%s/model/body/c%02d/model.numdlb" % (host, base or 0)),
                                                       "fighter/%s/model/body/c%02d/model.numdlb" % (host, base or 0)),
             "pub static DONORS: &[Donor] = &[%s];" % ", ".join(
                 'Donor { kind: 0x%x, name: "%s", vl: 0x%x, expr: 0x%x, copy_vl: 0x%x, copy_expr: 0x%x, setup: %s }' % (
                     d["kind"], d["donor"], d["vl"], d.get("expr", 0),
                     next((h40(donor_copy_path(host, name_id, d["donor"], f)) for f in d.get("param_files", []) if f.endswith("/vl.prc")), 0),
                     next((h40(donor_copy_path(host, name_id, d["donor"], f)) for f in d.get("param_files", []) if f.endswith("/expression_vl.prc")), 0),
                     "true" if d.get("setup") else "false")
                 for d in donors), ""]
    for n, (off, i) in enumerate(guards):
        lines += ["/// %s's spawn callback, main 0x%x: (generator, owner) -> created." % (donors[i]["donor"], off),
                  "#[skyline::hook(offset = 0x%x)]" % off,
                  "unsafe fn %sguard_%d(a: u64, b: u64, c: u64, d: u64) -> bool {" % (HOOK_PREFIX, n),
                  "    if !ready(%d) {" % i,
                  "        return false;",
                  "    }",
                  "    original!()(a, b, c, d)",
                  "}", ""]
    lines += ["fn install_guards() {"]
    if guards:
        lines.append("    skyline::install_hooks!(%s);" % ", ".join("%sguard_%d" % (HOOK_PREFIX, n) for n in range(len(guards))))
    lines += ["}", ""]
    return "\n".join(lines)


def article_dir(src, name):
    """An article's own name as the game spells its folders and scripts: the constant has
    underscores (FIGHTER_NESS_GENERATE_ARTICLE_PK_FIRE) where the archive and the dumps may not
    (fighter/ness/motion/pkfire, lua2cpp_ness/ness_pkfire). The constant's spelling when the
    archive has it, else the archive's own with the underscores dropped."""
    names = {x.split("/")[3] for x in arc_list() if x.startswith("fighter/%s/" % src) and x.count("/") > 4
             and x.split("/")[2] in ("model", "motion")}
    if name in names:
        return name
    return next((n for n in sorted(names) if n.replace("_", "") == name.replace("_", "")), name)


def host_article_count(host):
    """The host's own article count: its FIGHTER_<HOST>_GENERATE_ARTICLE_* run 0..N-1 (Pikachu's
    0..5, the six static_article_info descriptors Rat of Doom read out of the game)."""
    vals = [v for n, v in needs.consts().items() if n.startswith("FIGHTER_%s_GENERATE_ARTICLE_" % host.upper())]
    return max(vals) + 1 if vals else 0


# ONE TARGET DIRECTORY FOR EVERY CHARACTER. The crates share their whole dependency tree (skyline,
# smash, smashline at Rat of Doom's pins), so with one target the first build compiles it and every
# other character's builds in seconds (measured: 3 s against 1-2 minutes). cargo-skyline honours
# CARGO_TARGET_DIR, and each crate's plugin keeps its own name (libcustom_<name_id>.nro).
SHARED_TARGET = os.path.join(ROOT, "work", "builder", "target")


def cargo_env():
    home = os.path.expanduser("~")
    path = os.pathsep.join([os.path.join(home, ".cargo", "bin"), os.environ.get("PATH", ""), os.path.join(home, "w64devkit", "bin")])
    return shutil.which("cargo", path=path), dict(os.environ, PATH=path, CARGO_TARGET_DIR=SHARED_TARGET)


def nro_path(spec):
    return os.path.join(SHARED_TARGET, "aarch64-skyline-switch", "release", "libcustom_%s.nro" % spec["name_id"])


def fn_at_lines(moves_rs, lines):
    """The generated function each compiler error line falls in."""
    owner, cur = {}, None
    for i, l in enumerate(open(moves_rs, encoding="utf-8").read().split("\n"), 1):
        m = re.match(r'^unsafe extern "C" fn ([a-z0-9_]+)\(', l)
        if m:
            cur = m.group(1)
        elif l.startswith("pub fn install"):
            cur = None
        owner[i] = cur
    return sorted({owner.get(n) for n in lines if owner.get(n)})


def error_lines(lines):
    """The moves.rs lines rustc reports ERRORS at. A warning's or a note's location is not one: a
    function that only warns is not quarantined because another failed the build."""
    at, mode = [], None
    for l in lines:
        head = re.match(r"^(error|warning)(\[[A-Z0-9]+\])?:", l)
        if head:
            mode = head.group(1)
        m = re.search(r"-->\s*src[\\/]moves\.rs:(\d+):\d+", l)
        if m and mode == "error":
            at.append(int(m.group(1)))
    return at


def build(spec, db=None, log=None, rounds=4):
    """cargo skyline build, quarantining what does not compile.

    A SCRIPT THAT DOES NOT COMPILE IS QUARANTINED, NOT HAND-FIXED (PLAN.md decision 16: never a stub
    that compiles). Each failing function is named from the compiler's own error lines, recorded
    in quarantine.json, and the character generated again without it -- the host's own script then
    plays for that motion, and the report says so."""
    log = log or (lambda m: None)
    exe, env = cargo_env()
    if not exe:
        return {"ok": False, "errors": ["cargo is not installed (looked in ~/.cargo/bin and PATH)"]}
    plugin = os.path.join(OUT_ROOT, spec["id"], "plugin")
    if not os.path.isfile(os.path.join(plugin, "Cargo.toml")):
        return {"ok": False, "errors": ["generate the character first"]}
    qpath = os.path.join(OUT_ROOT, spec["id"], "quarantine.json")
    quarantined = []
    ansi = re.compile(r"\x1b\[[0-9;]*m")
    # rounds quarantines, then one more build: the tree regenerated after the last quarantine is
    # compiled too, not reported as failing unbuilt.
    for n in range(rounds + 1):
        log("== build pass %d: cargo skyline build --release ==" % (n + 1))
        p = subprocess.Popen([exe, "skyline", "build", "--release"], cwd=plugin, env=env, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        lines = []
        for line in p.stdout:
            line = ansi.sub("", line.rstrip("\n"))
            lines.append(line)
            log(line)
        rc = p.wait()
        nro = nro_path(spec)
        if rc == 0 and os.path.isfile(nro):
            # The plugin must reach its own hooks itself, not through a name another plugin also
            # exports (HOOK_PREFIX): the check reads the built NRO's relocations.
            chk = subprocess.run([sys.executable, "-I", BINDING_CHECK, nro], capture_output=True, text=True)
            log(chk.stdout.strip())
            if chk.returncode != 0:
                return {"ok": False, "errors": ["the plugin reaches its own hooks by name, so another plugin's copy "
                                                "could run instead: " + chk.stdout.strip()], "quarantined": quarantined}
            return {"ok": True, "nro": os.path.relpath(nro, ROOT).replace(os.sep, "/"), "bytes": os.path.getsize(nro),
                    "quarantined": quarantined, "passes": n + 1}
        bad = fn_at_lines(os.path.join(plugin, "src", "moves.rs"), error_lines(lines))
        if not bad:
            return {"ok": False, "errors": ["the plugin did not compile (rc %d), and not in a ported script" % rc],
                    "quarantined": quarantined}
        if n == rounds:
            break
        save_quarantine(qpath, load_quarantine(qpath) | set(bad))
        quarantined += bad
        log("quarantined %d script(s) that do not compile: %s" % (len(bad), ", ".join(bad)))
        res = generate(spec, db, log)
        if not res.get("ok"):
            return res
    return {"ok": False, "errors": ["still not compiling after %d passes" % rounds], "quarantined": quarantined}


STATUS_ROOT = os.path.join(ROOT, "vendor", "ssbu-status-all", "ghidra_scripts")


def write_scaffold(out, slot_id, label, src, src_name, smove, host, host_name):
    """A class-3 move, made cheap to transcribe and hard to transcribe incompletely (PLAN.md, "the
    hard class"): one module per status the source has for it, one function per LINE that status
    really has (the directory listing -- the cargo carry's missing Exec line was this exact bug),
    each with the game's own decompiled C inline, and a checklist of what the move reaches for:
    the params it reads, the articles it spawns, the motions it plays.

    Written beside the plugin, never into it: a scaffold is not code until someone writes it."""
    rel = os.path.join("scaffold", "%s_%s" % (slot_id, src))
    base = os.path.join(out, rel)
    if os.path.isdir(base):
        shutil.rmtree(base)
    os.makedirs(base)
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % src, src, src, "status")
    statuses = [x for x in smove.get("statuses", []) if os.path.isdir(os.path.join(sdir, x))]
    params, consts = set(), set()
    index = []
    for st in statuses:
        lines = sorted(f[:-2] for f in os.listdir(os.path.join(sdir, st)) if f.endswith(".c"))
        body = ["// SCAFFOLD for %s's %s status %s, on %s. Generated by mod-builder/app; NOT compiled." % (src_name, label, st, host),
                "// One function per line the game's own status has; each holds the decompiled C to transcribe.",
                "// Register them with smashline as Rat of Doom's src/specials do:",
                "//     Agent::new(\"%s\").set_costume(crate::COSTUMES.to_vec())" % host]
        for ln in lines:
            body.append("//         .status(%s, <status kind>, %s_%s)" % (ln_to_smashline(ln), st.lower(), ln))
        body.append("")
        for ln in lines:
            c = open(os.path.join(sdir, st, ln + ".c"), encoding="utf-8", errors="replace").read()
            # The decompile names params by raw hash40: each one is resolved through ParamLabels.
            labels = param_labels()
            params |= {labels[int(h, 16)] for h in re.findall(r"0x([0-9a-f]{9,10})\b", c) if int(h, 16) in labels}
            consts |= set(re.findall(r"_(FIGHTER_%s_[A-Z0-9_]+)" % src.upper(), c))
            body.append("unsafe extern \"C\" fn %s_%s(fighter: &mut L2CFighterCommon) -> L2CValue {" % (st.lower(), ln))
            body.append("    // ---- the game's %s::%s, decompiled (vendor/ssbu-status-all) ----" % (st, ln))
            body += ["    // " + x for x in c.strip().split("\n")]
            body.append("    todo!(\"transcribe %s %s\")" % (st, ln))
            body.append("}")
            body.append("")
        with open(os.path.join(base, "%s.rs" % st.lower()), "w", encoding="utf-8", newline="\n") as fh:
            fh.write("\n".join(body))
        index.append((st, lines))
    md = ["# %s's %s, to transcribe onto %s" % (src_name, label, host_name), "",
          "The builder does not generate a status machine (class 3); this is the scaffold to write one, the way",
          "Rat of Doom's specials were written (pikachu-moveset/plugin/src/specials). Until it is written and",
          "added to the plugin, %s keeps its own %s." % (host_name, label), "",
          "## Statuses and the lines each really has", ""]
    for st, lines in index:
        md.append("- **%s**: %s  (`%s.rs`)" % (st, ", ".join(lines), st.lower()))
    md += ["", "## Motions it plays", "", ", ".join("`%s`" % m for m in smove.get("motions", [])), ""]
    if smove.get("articles"):
        md += ["## Articles it spawns (each needs clone_weapon, or the move ships without it)", "",
               ", ".join("`%s`" % a for a in smove["articles"]), ""]
    if consts:
        md += ["## %s's own constants it uses (instance work ids, status kinds: each needs a port-owned stand-in)" % src_name, "",
               ", ".join("`%s`" % x for x in sorted(consts)[:80]), ""]
    # Motion names are listed above, and one-letter labels (x, y, z) are vector lanes, not params.
    params = {p for p in params if len(p) > 2 and p not in set(smove.get("motions", []))}
    if params:
        md += ["## Params and labels it names (answer the ones the host lacks, as src/params does for Rat of Doom)", "",
               ", ".join("`%s`" % x for x in sorted(params)[:120]), ""]
    with open(os.path.join(base, "README.md"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write("\n".join(md) + "\n")
    return rel.replace(os.sep, "/")


_LABELS = None


def param_labels():
    """hash40 -> label, from vendor/param-labels/ParamLabels.csv (read once)."""
    global _LABELS
    if _LABELS is None:
        _LABELS = {}
        path = os.path.join(ROOT, "vendor", "param-labels", "ParamLabels.csv")
        if os.path.isfile(path):
            for line in open(path, encoding="utf-8", errors="replace"):
                a, _, b = line.strip().partition(",")
                try:
                    _LABELS[int(a, 16)] = b
                except ValueError:
                    pass
    return _LABELS


def ln_to_smashline(ln):
    """The smashline line a decompiled status file is (pre.c -> Pre, main_loop.c -> Main's loop)."""
    return {"pre": "Pre", "init": "Init", "main": "Main", "exec": "Exec", "end": "End", "exit": "Exit",
            "check_attack": "CheckAttack", "check_damage": "CheckDamage", "exec_stop": "ExecStop",
            "fix_camera": "FixCamera", "calc_param": "CalcParam", "on_change_lr": "OnChangeLr",
            "leave_stop": "LeaveStop", "notify_event_gimmick": "NotifyEventGimmick",
            # Not a line: main hands it to sub_shift_status_main, as Rat of Doom's whip does.
            "main_loop": "/* called from Main via sub_shift_status_main, not registered */ Main"}.get(ln, "/* %s */ Main" % ln)


ANGLES = {"attack_s3_hi": "attack_s3_s", "attack_s3_lw": "attack_s3_s",
          "attack_s4_hi": "attack_s4_s", "attack_s4_lw": "attack_s4_s"}

_SOURCE_LISTS = {}


def source_list(fighter, work):
    """A source fighter's own motion list, in motion_lib's serde form (cached per run)."""
    if fighter in _SOURCE_LISTS:
        return _SOURCE_LISTS[fighter]
    binp = os.path.join(gamedb.EXTRACTED, "fighter", fighter, "motion", "body", "c00", "motion_list.bin")
    out = os.path.join(work, "src_%s_motion_list.json" % fighter)
    r = subprocess.run([ML_TO, binp, out], capture_output=True, text=True)
    lst = json.load(open(out, encoding="utf-8"))["list"] if r.returncode == 0 and os.path.isfile(out) else None
    _SOURCE_LISTS[fighter] = lst
    return lst


FLAG_NAMES = ["turn", "loop", "move", "fix_trans", "fix_rot", "fix_scale", "unk_40", "unk_80", "unk_100",
              "unk_200", "unk_400", "unk_800", "unk_1000", "unk_2000"]


def decode_flags(bits):
    bits = bits or 0
    return {nm: bool(bits & (1 << i)) for i, nm in enumerate(FLAG_NAMES)}


def esc_xml(t):
    return t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


if __name__ == "__main__":
    spec = json.load(open(sys.argv[1], encoding="utf-8"))
    res = generate(spec)
    print(json.dumps({k: v for k, v in res.items() if k != "slots"}, indent=2))
