"""What a move needs beyond its scripts and animation: the feasibility oracle (PLAN.md), measured.

For a status-machine move (class 3) it reads the source fighter's own decompiled status code
(vendor/ssbu-status-all) and status map (work/rea/<f>-statusmap.txt) and reports:

  statuses        every status the move runs, its status kind's VALUE (work/emu/consts-1305.csv,
                  recovered from 13.0.5 main by emulation) and whether the map has its functions
  transitions     the source's own status kinds the code changes to, which must all be ported
  instance_work   the source's instance-work ids it reads or writes (fighter-wide state)
  articles        the articles it generates
  specializer     FighterSpecializer_<Source>::<fn> calls (code in main), as Source::fn; the ones not in
                  GENERIC_SPECIALIZER (read, and found to touch only what every fighter has) are own_code
  victim          whether it holds another fighter (a grab or a carry: kind-keyed engine code)
  params          the param labels it names

and puts it in a TIER, with the reasons:

  self-contained  its own statuses only: the candidate for running the source's own code
  articles        also spawns objects, which need cloning (smashline::clone_weapon)
  fighter-system  calls code that assumes the source's own layout (a specializer, a meter)
  grab            holds a victim, whose half is kind-keyed engine code (handbook/grabs-and-victims)
  unmapped        a status the map does not cover: the source's functions cannot be found

And, for a host, which of the host's own statuses a ported status would land on (collisions): every
fighter numbers its own statuses from the same base, so Incineroar's side-B statuses (0x1E1-0x1E5)
are Fox's up-B and down-B (0x1E1-0x1E6). A status installed at its number replaces the host's.
"""
import functools
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gamedb  # noqa: E402

ROOT = gamedb.ROOT
STATUS_ROOT = os.path.join(ROOT, "vendor", "ssbu-status-all", "ghidra_scripts")
CONSTS = os.path.join(ROOT, "work", "emu", "consts-1305.csv")
CODE_INDEX = os.path.join(ROOT, "work", "code-index", "ssbu-code.sqlite")
CONST_TABLE = os.path.join(ROOT, "vendor", "main", "lua-const-table.tsv")
REA = os.path.join(ROOT, "work", "rea")
NRO_BASE = 0x7100000000

# A status map line names it LUA_SCRIPT_STATUS_FUNC_<X>; the decompile's files name it by line.
MAP_LINE = {"STATUS_PRE": "pre", "STATUS_MAIN": "main", "STATUS_END": "end", "INIT_STATUS": "init",
            "EXEC_STATUS": "exec", "EXIT_STATUS": "exit", "CHECK_ATTACK": "check_attack",
            "CHECK_DAMAGE": "check_damage", "EXEC_STOP": "exec_stop", "FIX_CAMERA": "fix_camera",
            "CALC_PARAM": "calc_param", "ON_CHANGE_LR": "on_change_lr", "LEAVE_STOP": "leave_stop",
            "NOTIFY_EVENT_GIMMICK": "notify_event_gimmick", "MAP_CORRECTION": "map_correction",
            "FIX_POS_SLOW": "fix_pos_slow", "STATUS_POST": "post"}
SLOT_OF_KIND = (("SPECIAL_N", "neutralb"), ("SPECIAL_S", "sideb"), ("SPECIAL_HI", "upb"),
                ("SPECIAL_LW", "downb"), ("FINAL", "final"))
# A fighter's own constants, whoever's prefix they carry (an echo's are its base's): not the common
# FIGHTER_STATUS_KIND_*, which has no fighter name in it.
OWN_KIND = re.compile(r"^FIGHTER_[A-Z0-9]+_STATUS_KIND_")
# `_CATCH_` but not a boomerang's: the Links catching their own boomerang is no grab (it refused
# their side special, 10-22). Nor a ledge's: Fox's up special checks for CLIFF_CATCH_MOVE in a helper
# its status calls, and read with its helpers (`helpers`) it passed as a grab.
VICTIM = re.compile(r"CaptureModule::|LINK_NO_CAPTURE|CATCHED|(?<!BOOMERANG)(?<!CLIFF)_CATCH_|capture_|FIGHTER_STATUS_KIND_CAPTURE|THROWN", re.I)

# Specializers (code in main, called straight from the status code) whose decompiles were READ and
# touch nothing of their fighter's own: common modules, status work (the same array on every fighter),
# instance work below the common terms, the item and battle-object managers. What disqualifies one is
# what a host cannot answer through it, because main calls WorkModule and ArticleModule through their
# vtables and so past the lua_bind hooks native.rs answers through: a param read (the host's table),
# instance work past the common term (the host's array, or past its end), an article id (the host's
# numbering). Out, for those: Lucario effect_suspend/resume, Brave alloc_log_group (the id it is
# passed is 0x100000c5), Robot close_burner, Rockman set_leafshield, GameWatch init_panel, Gaogaen
# revenge_off, Pacman check_have_fruit_target (instance work past the term); Purin special_n_set_power,
# Peach special_lw_check_num_of_item (params); Snake is_constraint_article (an article id);
# PFushigisou update_vine_angle (rotates a joint by name, and what a missing joint does was not read).
# Checked 2026-10-21 with scratchpad spec_work.py's vtable-offset classifier and by eye.
GENERIC_SPECIALIZER = {
    "Metaknight::check_edge_special_lw": "ground and posture, status-work floats",
    "Edge::clear_special_hi_jostle_area": "the area module's jostle area",
    "Ridley::request_special_hi_wall_effect": "the ground's touch info and an effect",
    "Master::stop_special_lw_hit_motion_rate": "the motion module's rate",
    "Master::restart_special_lw_hit_motion_rate": "the motion module's rate",
    "Demon::set_jostle_area_offset": "the fighter's common jostle area",
    "Robot::create_burner_effect": "an effect",
    "Robot::is_ownered_item": "the item manager, by object id",
    "Purin::special_n_clear_copy_attack_data": "a per-player table in main, by entry id",
    "Purin::special_n_remove_effect_flushing": "a status-work flag and an effect",
    "Purin::special_n_req_effect_dash_smoke": "posture, ground and an effect",
    "Link::set_item_hold_anim_for_script": "the item held and the fighter's common item-hold motion",
    "Dedede::end_special_n_shot_object_hit": "status work and the battle object it names",
    "EFlame::kirby_esword_update_lr": "a link event to linked objects",
    "ELight::kirby_esword_update_lr": "a link event to linked objects",
}


@functools.lru_cache(maxsize=1)
def consts():
    """name -> value, for every constant 13.0.5 main registers."""
    out = {}
    if os.path.isfile(CONSTS):
        for line in open(CONSTS, encoding="utf-8", errors="replace"):
            p = line.rstrip("\n").split(",")
            if len(p) >= 4 and p[0] == "CONST":
                try:
                    out[p[2].strip('"')] = int(p[3], 16)
                except ValueError:
                    pass
    return out


def snake(camel):
    """SpecialSLariat -> SPECIAL_S_LARIAT; SpecialHi2 -> SPECIAL_HI_2."""
    s = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])|(?<=[A-Za-z])(?=[0-9])", "_", camel)
    return s.upper()


def kind_const(fighter, status_dir):
    """The status kind constant a decompiled status directory is, and its value.

    Matched against the names the fighter's own status map registers first, compared without
    underscores: an echo registers its base's constants (Chrom's SpecialHi2 is
    FIGHTER_ROY_STATUS_KIND_SPECIAL_HI_2), and digits are spelled either way (EAT_JUMP1, HI_2)."""
    c = consts()
    want = status_dir.upper()
    key = lambda name: name.split("_STATUS_KIND_", 1)[1].replace("_", "")
    smap = status_map(fighter) or {}
    for name in sorted({k for k, _ln in smap}):
        if "_STATUS_KIND_" in name and key(name) == want and name in c:
            return name, c[name]
    sn = snake(status_dir)
    for name in ("FIGHTER_%s_STATUS_KIND_%s" % (fighter.upper(), sn), "FIGHTER_STATUS_KIND_%s" % sn):
        if name in c:
            return name, c[name]
    return None, None


@functools.lru_cache(maxsize=None)
def status_map(fighter):
    """{(kind name, line): address in the module} from work/rea/<f>-statusmap.txt."""
    out = {}
    # vendor/main first, as tools/rea-elf.py reads them (Incineroar's and DK's live only there).
    p = next((x for x in (os.path.join(ROOT, "vendor", "main", "%s-statusmap.txt" % fighter),
                          os.path.join(REA, "%s-statusmap.txt" % fighter)) if os.path.isfile(x)), None)
    if p is None:
        return None
    for line in open(p, encoding="utf-8", errors="replace"):
        f = line.split()
        if len(f) >= 3 and f[0].startswith("0x") and f[2].startswith("LUA_SCRIPT_STATUS_FUNC_"):
            out[(f[1], MAP_LINE.get(f[2][len("LUA_SCRIPT_STATUS_FUNC_"):], f[2]))] = int(f[0], 16)
    return out


def host_kinds(host):
    """{value: (constant, slot)} for every fighter-specific status the host has: what a ported
    status installed at its own number would land on."""
    out = {}
    prefix = "FIGHTER_%s_STATUS_KIND_" % host.upper()
    for name, v in consts().items():
        if name.startswith(prefix) and not name.endswith(("_NUM", "_TERM")):
            rest = name[len(prefix):]
            slot = next((s for k, s in SLOT_OF_KIND if rest.startswith(k)), "other")
            out[v] = (name, slot)
    return out


# A status kind the code names -- not one followed by a field access, which is Ghidra mislabelling a
# global (Zelda's Final pre reads `FIGHTER_LITTLEMAC_STATUS_KIND_SPECIAL_N_MAX_DASH_TURN._4_4_`).
TRANSITION = re.compile(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_STATUS_KIND_[A-Z0-9_]+)(?![A-Za-z0-9_.])")


# THE STATUS CODE'S OWN HELPERS. A line in the dumps is often a thunk: Ryu's SpecialN main is one
# call, FUN_710001ccc0, and his Hadoken is generated two functions further down (FUN_710001be80).
# Reading only the status's own files missed it, and his neutral special passed as article-free
# (2026-10-22). The code index (work/code-index) has every function of lua2cpp_<fighter>; its
# decompile names a constant by its const_value_table__ offset, which lua-const-table.tsv turns back
# into the name the dumps print. Ghidra calls a function it found by a pointer LAB_ (a status's loop,
# handed to sub_shift_status_main) and one it found by a call FUN_.
HELPER_REF = re.compile(r"(?<![A-Za-z0-9_])(?:FUN|LAB)_(71[0-9a-f]{8})(?![0-9a-f])")
CONST_ALIAS = re.compile(r"(\w+) = PTR_const_value_table___[0-9a-f]+;")
CONST_READ = re.compile(r"\*\([a-z0-9 ]+\*\)\((PTR_const_value_table___[0-9a-f]+|\w+) \+ 0x([0-9a-f]+)\)")


@functools.lru_cache(maxsize=1)
def const_offsets():
    """{byte offset in const_value_table__: constant name}."""
    out = {}
    if not os.path.isfile(CONST_TABLE):
        return out
    for line in open(CONST_TABLE, encoding="utf-8"):
        if line.startswith("#"):
            continue
        f = line.rstrip("\n").split("\t")
        if len(f) >= 2:
            try:
                out[int(f[0], 16)] = f[1]
            except ValueError:
                pass
    return out


@functools.lru_cache(maxsize=None)
def module_functions(fighter):
    """(decompile path, {entry: (offset, length)}) of lua2cpp_<fighter> in the code index, or None."""
    import sqlite3
    if not os.path.isfile(CODE_INDEX):
        return None
    db = sqlite3.connect(CODE_INDEX)
    try:
        row = db.execute("select decomp_path from modules where module=?", ("lua2cpp_" + fighter,)).fetchone()
        if not row or not row[0]:
            return None
        fns = {e: (o, n) for e, o, n in db.execute(
            "select entry, decomp_off, decomp_len from functions where module=? and decomp_off is not null",
            ("lua2cpp_" + fighter,))}
    finally:
        db.close()
    return os.path.join(ROOT, row[0]), fns


@functools.lru_cache(maxsize=None)
def helper_text(fighter, entry):
    """One function of lua2cpp_<fighter>, its constants named as the dumps name them, or ""."""
    mod = module_functions(fighter)
    if not mod or entry not in mod[1]:
        return ""
    off, n = mod[1][entry]
    with open(mod[0], "rb") as fh:
        fh.seek(off)
        text = fh.read(n).decode("utf-8", errors="replace")
    aliases = set(CONST_ALIAS.findall(text))
    names = const_offsets()

    def name(m):
        if m.group(1) not in aliases and not m.group(1).startswith("PTR_const_value_table___"):
            return m.group(0)
        nm = names.get(int(m.group(2), 16))
        return "_" + nm if nm else m.group(0)
    return CONST_READ.sub(name, text)


def helpers(fighter, text, cap=48):
    """The text of every function of the fighter's own module the given status code reaches through
    calls and pointers, followed until nothing new turns up (at most `cap` functions)."""
    mod = module_functions(fighter)
    if not mod:
        return ""
    seen, out, todo = set(), [], [int(a, 16) for a in HELPER_REF.findall(text)]
    while todo and len(seen) < cap:
        e = todo.pop(0)
        if e in seen or e not in mod[1]:
            continue
        seen.add(e)
        t = helper_text(fighter, e)
        out.append(t)
        todo += [int(a, 16) for a in HELPER_REF.findall(t)]
    return "\n".join(out)


@functools.lru_cache(maxsize=None)
def status_text(fighter, path):
    """Every .c file under a status (or article) directory, and the helpers they reach."""
    parts = []
    for dp, _dn, fn in os.walk(path):
        for x in sorted(fn):
            if x.endswith(".c"):
                parts.append(open(os.path.join(dp, x), encoding="utf-8", errors="replace").read())
    text = "\n".join(parts)
    # AND FROM THE STATUS'S OWN FUNCTIONS, by their addresses in the status map: a dump can inline a
    # main and name its loop by a symbol, not an address. Meta Knight's SpecialHi main.c does, and
    # his aerial up special's loop -- the only code that enters SPECIAL_HI_LOOP -- is in no dump file
    # (2026-10-22).
    seeds = ""
    if os.path.basename(os.path.dirname(path)) == "status":
        name, _value = kind_const(fighter, os.path.basename(path))
        seeds = " ".join("FUN_%x" % a for (n, _ln), a in sorted((status_map(fighter) or {}).items()) if n == name)
    return text + "\n" + helpers(fighter, text + "\n" + seeds)


def closure_dirs(fighter, dirs, cap=24):
    """The move's status directories plus every one of the fighter's OWN statuses its code changes
    to, followed until nothing new turns up: the move index lists a move's statuses by name, so
    Ken's up special lacks SpecialHiLanding and Samus's down special its air and ground halves,
    though the move enters them. A target with no decompiled directory (Pokemon Trainer's swap)
    stays a missing target."""
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    if not os.path.isdir(sdir):
        return list(dirs)
    by_const = {}
    for d in sorted(os.listdir(sdir)):
        name, _value = kind_const(fighter, d)
        if name and OWN_KIND.match(name):
            by_const.setdefault(name, d)
    out, i = list(dirs), 0
    while i < len(out) and len(out) < cap:
        dd = os.path.join(sdir, out[i])
        i += 1
        if not os.path.isdir(dd):
            continue
        text = status_text(fighter, dd)
        for t in TRANSITION.findall(text):
            d = by_const.get(t)
            if d and d not in out:
                out.append(d)
    return out


# A STATUS NO LUA CODE ENTERS. Each fighter kind has a table of callbacks in main that the engine
# calls on damage, status change, hits and searches (fighter+0xf700; pikachu-moveset/plugin/src/
# specializer.rs), and on another body the HOST's run instead. Rat of Doom found Incineroar's counter
# and Piranha Plant's swallow there (memory: native fighter callbacks): the status they enter is
# registered and named in lua only in comparisons. A kind counts as entered when, at some mention,
# the next call is a status change or a set_int (Dancing Blade stores its next stage and changes to
# that), or when a game script names it.
_ENTRY_CALL = re.compile(r"([A-Za-z_][A-Za-z0-9_:]*(?:==|!=|<=|>=|<|>|!)?)\s*\(")
_OWN_MENTION = re.compile(r"(?<![A-Za-z0-9])_?(FIGHTER_[A-Z0-9]+_STATUS_KIND_[A-Z0-9_]+)(?![A-Za-z0-9_.])")


@functools.lru_cache(maxsize=None)
def lua_entries(fighter):
    """The status kinds some lua code of the fighter enters (changes to, or stores to change to)."""
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    out = set()
    texts = [status_text(fighter, os.path.join(sdir, d)) for d in os.listdir(sdir)
             if os.path.isdir(os.path.join(sdir, d))] if os.path.isdir(sdir) else []
    for t in texts:
        for m in _OWN_MENTION.finditer(t):
            if m.group(1) in out:
                continue
            for c in _ENTRY_CALL.finditer(t, m.end(), m.end() + 900):
                fn = c.group(1)
                if fn.startswith(("lib::L2CValue::L2CValue", "lib::L2CValue::_L2CValue", "lib::L2CValue::~L2CValue")) \
                        or fn.endswith("as_integer"):
                    continue
                if "change_status" in fn or "set_status_kind_interrupt" in fn or "set_int" in fn:
                    out.add(m.group(1))
                break
    import sqlite3
    db = sqlite3.connect(os.path.join(ROOT, "work", "move-index", "ssbu-moves.sqlite"))
    try:
        for (mf,) in db.execute("select motion_file from acmd where fighter=?", (fighter,)):
            p = os.path.join(ROOT, mf)
            if os.path.isfile(p):
                out.update(re.findall(r"\*(FIGHTER_[A-Z0-9]+_STATUS_KIND_[A-Z0-9_]+)", open(p, encoding="utf-8", errors="replace").read()))
    finally:
        db.close()
    return frozenset(out)


def native_entries(fighter, statuses):
    """The move's own statuses no lua code of the fighter enters, but its command checker's: on the
    source, main enters them, and on another body that never happens."""
    commands = {c[3] for c in COMMANDS.get(fighter, [])}
    entered = lua_entries(fighter)
    return [s["dir"] for s in statuses if s.get("own") and s["kind"] not in entered and s["kind"] not in commands]


# THE SAME CALLBACKS' OTHER TRACE: a status-work value the move reads and nothing of the fighter's
# writes. Marth's Counter reads SPECIAL_LW_FLAG_IS_ATTACK_ENEMY and Mythra's Lightning Buster
# SPECIAL_N_FLAG_HIT_ATTACK, which their callbacks set on a hit; on another body they stay unset.
_STATUS_WORK = re.compile(r"(?<![A-Za-z0-9])_?(FIGHTER_[A-Z0-9]+_STATUS_[A-Z0-9_]*?(?:FLAG|INT|FLOAT)_[A-Z0-9_]+)(?![A-Za-z0-9_])")


def _work_uses(text):
    """{status-work name: {"r", "w", "c"}}, by the WorkModule call after each mention: "c" for a
    clear (off_flag), which cannot be what makes a flag true. Captain Falcon's lua only ever clears
    FALCON_KNUCKLE_HIT and reads it; his attack-hit callback in main sets it when Raptor Boost's
    search box touches someone, so on Fox the dash passed through everyone (2026-10-22)."""
    out = {}
    for m in _STATUS_WORK.finditer(text):
        if "_INSTANCE_WORK_" in m.group(1):
            continue
        tail = text[m.end():m.end() + 700]
        w, r = WORK_WRITE.search(tail), WORK_READ.search(tail)
        if w and (not r or w.start() < r.start()):
            out.setdefault(m.group(1), set()).add("c" if w.group(1) in ("off_flag", "turn_off_flag") else "w")
        elif r:
            out.setdefault(m.group(1), set()).add("r")
    return out


@functools.lru_cache(maxsize=None)
def written_status_work(fighter):
    """The status-work values any lua code or game script of the fighter writes."""
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    out = set()
    if os.path.isdir(sdir):
        for d in os.listdir(sdir):
            if os.path.isdir(os.path.join(sdir, d)):
                out |= {k for k, v in _work_uses(status_text(fighter, os.path.join(sdir, d))).items() if "w" in v}
    import sqlite3
    db = sqlite3.connect(os.path.join(ROOT, "work", "move-index", "ssbu-moves.sqlite"))
    try:
        for (mf,) in db.execute("select motion_file from acmd where fighter=?", (fighter,)):
            p = os.path.join(ROOT, mf)
            if os.path.isfile(p):
                out.update(re.findall(r"\*(FIGHTER_[A-Z0-9_]+)", open(p, encoding="utf-8", errors="replace").read()))
    finally:
        db.close()
    return frozenset(out)


def callback_reads(fighter, text):
    """The status-work values the move's code reads that nothing of the fighter's writes."""
    written = written_status_work(fighter)
    return sorted(k for k, v in _work_uses(text).items() if "r" in v and k not in written)


def analyse(fighter, slot, smove):
    """The needs of one move; {} for a move that is not class 3."""
    if smove.get("klass") != 3:
        return {}
    named = set(smove.get("statuses", []))
    smove = dict(smove, statuses=closure_dirs(fighter, smove.get("statuses", [])))
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    smap = status_map(fighter)
    statuses, text = [], []
    by_dir = {}
    own_dirs = set(smove.get("statuses", []))
    for st in smove.get("statuses", []):
        d = os.path.join(sdir, st)
        if not os.path.isdir(d):
            continue
        lines = sorted(f[:-2] for f in os.listdir(d) if f.endswith(".c"))
        name, value = kind_const(fighter, st)
        mapped = [ln for ln in lines if smap and (name, ln) in smap]
        statuses.append({"dir": st, "kind": name, "value": value, "lines": lines, "mapped": mapped,
                         "own": bool(name and OWN_KIND.match(name))})
        for ln in lines:
            t = open(os.path.join(d, ln + ".c"), encoding="utf-8", errors="replace").read()
            text.append(t)
            by_dir.setdefault(st, []).append(t)
        h = helpers(fighter, "\n".join(by_dir.get(st, [])))
        if h:
            text.append(h)
            by_dir[st].append(h)
    c = "\n".join(text)
    own_kinds = {s["kind"] for s in statuses if s["kind"]}
    # Ghidra writes the constants with a leading underscore (_FIGHTER_MARIO_GENERATE_ARTICLE_CAPPY),
    # and \b does not fall between "_" and "F": a word boundary missed every one of them, which is how
    # Mario's up-B passed as article-free and spawned Fox's Arwing shot on hardware (2026-10-21).
    # Kirby's copy-ability kinds in another fighter's code are its branch for being Kirby (Jigglypuff's
    # Rollout goes to FIGHTER_KIRBY_STATUS_KIND_PURIN_SPECIAL_N_ROLL when the fighter is Kirby), taken
    # on no other host, and on a Kirby host they are its own statuses.
    transitions = sorted(t for t in set(TRANSITION.findall(c)) if not t.endswith("_NUM")
                         and not (fighter != "kirby" and t.startswith("FIGHTER_KIRBY_STATUS_KIND_")))
    missing_targets = [t for t in transitions if t not in own_kinds]
    work = sorted(set(re.findall(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_INSTANCE_WORK_ID_[A-Z0-9_]+)", c)))
    # Which of those the fighter's OTHER statuses also touch: a flag the move sets and its landing
    # resets (Fox's reflector, reset in Landing and CliffCatch) needs that status too.
    work_outside = {}
    if work and os.path.isdir(sdir):
        for other in os.listdir(sdir):
            od = os.path.join(sdir, other)
            if other in own_dirs or not os.path.isdir(od):
                continue
            t = "\n".join(open(os.path.join(od, x), encoding="utf-8", errors="replace").read() for x in os.listdir(od) if x.endswith(".c"))
            for w in work:
                if re.search(r"(?<![A-Za-z0-9])%s\b" % w, t):
                    work_outside.setdefault(w, []).append(other)
    # The status code's articles and the game scripts' (Duck Hunt's can is spawned by its ACMD).
    status_articles = sorted(set(re.findall(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_GENERATE_ARTICLE_[A-Z0-9_]+)", c)))
    articles = sorted(set(status_articles) | set(smove.get("articles") or []))
    # A COSMETIC article -- one whose agent has no hitbox in any script (Mario's Cappy has no scripts
    # at all), that is no item and makes nothing that hits (is_object) -- can be left unspawned
    # without changing the move; any other is the move.
    detail = [article_detail(fighter, a) for a in articles]
    move_agents = {d["agent"] for d in detail}
    for d in detail:
        if not d["hitboxes"]:
            d["feeds"] = article_feeds(fighter, d, move_agents)
    cosmetic = [d for d in detail if not is_object(d)]
    articles_real = [d["const"] for d in detail if is_object(d)]
    specializer = sorted(set(re.findall(r"FighterSpecializer_([A-Za-z]+::[a-z0-9_]+)", c)))
    # ITS OWN KINETIC TYPES. A fighter's kinetic types from 99 up (FIGHTER_KINETIC_TYPE_<F>_START)
    # are its own, set up by its own engine code: on another body change_kinetic finds nothing there,
    # or that body's own type of the same number. Mega Man's Rush Coil jumps by
    # FIGHTER_KINETIC_TYPE_ROCKMAN_SPECIAL_HI_JUMP and on Fox only fell; Meta Knight's Dimensional Cape
    # steers by ..._METAKNIGHT_SPECIAL_LW_FREE_MOVE and on Fox could not be aimed (2026-10-22).
    kc = consts()
    own_kinetics = sorted({k for k in re.findall(r"(?<![A-Za-z0-9])_?(FIGHTER_KINETIC_TYPE_[A-Z0-9_]+)", c)
                           if kc.get(k, 0) >= 99 and kc.get(k, 0) < 0x10000})
    own_code = [s for s in specializer if s not in GENERIC_SPECIALIZER]
    # The ArticleModule calls the status code makes (lua_bind ..._impl), for the guard's scope.
    article_calls = sorted(set(re.findall(r"ArticleModule__([a-z0-9_]+?)_impl", c)))
    # WHICH status holds the victim: a move that only LEADS into a grab (Kazuya's Wind God Fists
    # can go to his crouch dash, and that to his command grab) says so.
    victim_dirs = [d for d, ts in by_dir.items() if any(VICTIM.search(t) for t in ts)]
    victim = bool(victim_dirs)
    labels = gamedb_labels()
    params = sorted({labels[int(h, 16)] for h in re.findall(r"0x([0-9a-f]{9,10})\b", c) if int(h, 16) in labels})
    unmapped = [s["dir"] for s in statuses if not s["mapped"]]
    reasons = []
    if not statuses:
        tier = "unmapped"
        reasons.append("no decompiled status for it")
    elif smap is None or unmapped:
        tier = "unmapped"
        reasons.append("the status map has no functions for %s" % ", ".join(unmapped or ["any status"]))
    elif victim:
        tier = "grab"
        outside = [d for d in victim_dirs if d not in named]
        if outside and len(outside) == len(victim_dirs):
            reasons.append("leads into a grab (its %s status): the victim's half is kind-keyed engine code" % ", ".join(outside[:3]))
        else:
            reasons.append("holds a victim: the victim's half is kind-keyed engine code")
    elif own_code:
        tier = "fighter-system"
        reasons.append("calls %s's own code in main (%s)" % (fighter, ", ".join(s.split("::")[1] for s in own_code[:4])))
    elif own_kinetics:
        tier = "fighter-system"
        reasons.append("moves by %s's own kinetic types (%s), which only its engine code sets up" % (
            fighter, ", ".join(k.split("_KINETIC_TYPE_")[-1].lower() for k in own_kinetics[:3])))
    elif articles_real:
        tier = "articles"
        # Once per name: Dark Samus's code names Samus's missiles and her own.
        names = list(dict.fromkeys(a.split("_ARTICLE_")[-1].lower() for a in articles_real))
        reasons.append("spawns %s" % ", ".join(names[:4]))
    else:
        tier = "self-contained"
        if cosmetic:
            reasons.append("its cosmetic article(s) are not spawned: %s" % ", ".join(d["name"] for d in cosmetic))
    if specializer and not own_code:
        reasons.append("its code in main (%s) touches only what every fighter has" % ", ".join(s.split("::")[1] for s in specializer[:4]))
    if missing_targets:
        reasons.append("changes to statuses outside this move (%s)" % ", ".join(t.split("_STATUS_KIND_")[-1].lower() for t in missing_targets[:4]))
    # Ness's AttackAir (Lucas's, Mewtwo's, Yoshi's) hands an aerial out of the double jump the
    # double jump's own root motion (common's sub_attack_air_inherit_jump_aerial_motion_*).
    inherits = "sub_attack_air_inherit_jump_aerial_motion" in c
    return {"tier": tier, "reasons": reasons, "statuses": statuses, "transitions": transitions,
            "inherits_jump_motion": inherits,
            "native_entry": native_entries(fighter, statuses), "callback_reads": callback_reads(fighter, c),
            "missing_targets": missing_targets, "instance_work": work, "work_outside": work_outside,
            "articles": articles, "status_articles": status_articles, "article_detail": detail, "article_calls": article_calls,
            "specializer": specializer, "own_code": own_code, "own_kinetics": own_kinetics, "victim": victim,
            "params": params[:60]}


def motion_jump(fighter):
    """Whether the fighter's double jump moves by its animation (jump_aerial_f's MOVE flag)."""
    import sqlite3
    db = sqlite3.connect(gamedb.SQLITE)
    try:
        r = db.execute("select flags from motions where fighter=? and agent='body' and kind='jump_aerial_f'", (fighter,)).fetchone()
    finally:
        db.close()
    return bool(r and r[0] & 4)


def host_work(host, kind):
    """{value: name} of the host's own instance-work ids of one kind (INT, FLOAT, FLAG, INT64)."""
    prefix = "FIGHTER_%s_INSTANCE_WORK_ID_%s_" % (host.upper(), kind)
    return {v: n for n, v in consts().items() if n.startswith(prefix) and not n.endswith(("_TERM", "_START", "_NUM"))}


def work_term(host, kind):
    """Where the host's instance-work array of a kind ends: its own *_TERM, else the common one."""
    c = consts()
    k = "INT" if kind == "INT64" else kind
    return c.get("FIGHTER_%s_INSTANCE_WORK_ID_%s_TERM" % (host.upper(), k), c.get("FIGHTER_INSTANCE_WORK_ID_%s_TERM" % k, 0))


_AGENT_BOXES = {}


def article_detail(fighter, const):
    """{const, name, value, agent, hitboxes} for one of a fighter's article constants.

    THE AGENT IS MATCHED WITHOUT UNDERSCORES. The constant spells the article with them
    (FIGHTER_NESS_GENERATE_ARTICLE_PK_FIRE) and the scripts, so the database, without them
    (ness_pkfire): read as `ness_pk_fire`, PK Fire had no hitboxes, passed as cosmetic, and a native
    Ness side special would have run with its pillar suppressed (2026-10-21)."""
    name = const.split("_GENERATE_ARTICLE_")[-1].lower()
    agent, n = agent_boxes(fighter, name)
    return {"const": const, "name": name, "value": consts().get(const), "agent": agent, "hitboxes": n,
            "item": article_item(fighter, const), "spawns": article_spawns(fighter, name)}


def agent_boxes(fighter, name):
    """(the agent an article's scripts are under, its hitbox count), matched without underscores."""
    import sqlite3
    if fighter not in _AGENT_BOXES:
        sq = sqlite3.connect(gamedb.SQLITE)
        _AGENT_BOXES[fighter] = dict(sq.execute("select agent, count(*) from hitboxes where fighter=? group by agent", (fighter,)))
    boxes = _AGENT_BOXES[fighter]
    agent = "%s_%s" % (fighter, name)
    if agent not in boxes:
        agent = next((a for a in sorted(boxes) if a.replace("_", "") == agent.replace("_", "")), agent)
    return agent, boxes.get(agent, 0)


def article_item(fighter, const):
    """The ITEM_KIND an article is, or None: an article id can make an item instead of a weapon
    (Link's bomb, Diddy's banana, Simon's holy water), whose scripts are the item's and not the
    fighter's, so it has no hitboxes in the fighter's agents and only looked cosmetic: Link's down
    special passed as self-contained with its bomb suppressed (2026-10-21). An item is the move.

    A weapon with no hitboxes of its own and an item of the fighter's own name is the item's carrier
    (Robot's gyro, ITEM_KIND_ROBOTGYRO; Snake's grenade): the move too. Only the fighter's own name
    there, because a bare one is a stage item's (Kirby's hammer flip is not ITEM_KIND_HAMMER)."""
    c = consts()
    prefix, name = const[len("FIGHTER_"):].split("_GENERATE_ARTICLE_")
    bare = name[len("ITEM_"):] if name.startswith("ITEM_") else name
    names = (bare, fighter.upper() + bare, prefix + bare)
    if "WEAPON_KIND_%s_%s" % (fighter.upper(), name) in c or "WEAPON_KIND_%s_%s" % (prefix, name) in c:
        if agent_boxes(fighter, name.lower())[1]:
            return None
        names = (fighter.upper() + bare, prefix + bare)
    for cand in names:
        k = "ITEM_KIND_" + cand
        if k in c:
            return k
    flat = {n[len("ITEM_KIND_"):].replace("_", ""): n for n in c if n.startswith("ITEM_KIND_")}
    for cand in names:
        if cand.replace("_", "") in flat:
            return flat[cand.replace("_", "")]
    return None


_SPAWN = re.compile(r"(?<![A-Za-z0-9])(WEAPON_[A-Z0-9_]+?_GENERATE_ARTICLE_[A-Z0-9_]+)|ArticleModule__generate_article[a-z_]*_impl|ItemModule__have_item_impl")


def article_spawns(fighter, name):
    """What an article's own status code spawns: the constants it names, or ["something"] for a
    spawn call whose argument the dump does not name. Pikachu's thunder cloud has no hitboxes and
    spawns the bolt (WEAPON_PIKACHU_CLOUD_GENERATE_ARTICLE_KAMINARI), so suppressing it as cosmetic
    would have left Pikachu's down special with no thunder."""
    root = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter)
    if not os.path.isdir(root):
        return []
    d = next((x for x in sorted(os.listdir(root)) if x != fighter and x.replace("_", "") == name.replace("_", "")), None)
    if d is None:
        return []
    found = {m.group(1) or "something" for m in _SPAWN.finditer(status_text(fighter, os.path.join(root, d)))}
    if len(found) > 1:
        found.discard("something")
    return sorted(found)


def article_feeds(fighter, detail, move_agents):
    """The hitting agents named after an article (<agent>_*) that the move does not spawn itself:
    Din's Fire's flame (zelda_dein) has no hitboxes and its blast (zelda_dein_s) does, and nothing
    in Zelda's status code makes the blast, so the flame makes it. A blaster's bullet or a bow's
    arrow the status code spawns itself, so those stay cosmetic."""
    flat = detail["agent"].replace("_", "")
    return sorted(a for a, n in _AGENT_BOXES.get(fighter, {}).items()
                  if n and a != detail["agent"] and a.replace("_", "").startswith(flat) and a not in move_agents)


def is_object(detail):
    """Whether an article is the move rather than cosmetic: it hits, it is an item, its own code
    spawns something, or it makes a hitting agent the move does not spawn itself."""
    return bool(detail["hitboxes"] or detail.get("item") or detail.get("spawns") or detail.get("feeds"))


def collisions(host, ports):
    """[(host constant, host slot, source, source constant)] for each ported own status whose
    number the host uses for a status it still needs. ports: {slot: (source, needs)}. A host
    status belongs to a slot by its name; a slot being ported does not need its host statuses."""
    hk = host_kinds(host)
    replaced = set(ports)
    taken = {}
    out = []
    for slot, (src, need) in ports.items():
        for s in need.get("statuses", []):
            if not s.get("own") or s.get("value") is None:
                continue
            v = s["value"]
            if v in hk and hk[v][1] not in replaced:
                out.append((hk[v][0], hk[v][1], src, s["kind"]))
            if v in taken and taken[v][0] != src:
                out.append((taken[v][1], taken[v][2], src, s["kind"]))
            taken.setdefault(v, (src, s["kind"], slot))
    return out


# How many L2CValue arguments a line takes after the fighter (smashline's markers, builder.rs).
LINE_ARGS = {"check_damage": 1, "notify_event_gimmick": 1, "check_attack": 2, "on_change_lr": 2, "leave_stop": 2}

# A status line's smashline marker (smashline::StatusLine), by the decompile's file name.
LINE_RUST = {"pre": "Pre", "main": "Main", "end": "End", "init": "Init", "exec": "Exec", "exec_stop": "ExecStop",
             "post": "Post", "exit": "Exit", "map_correction": "MapCorrection", "fix_camera": "FixCamera",
             "fix_pos_slow": "FixPosSlow", "check_damage": "CheckDamage", "check_attack": "CheckAttack",
             "on_change_lr": "OnChangeLr", "leave_stop": "LeaveStop", "notify_event_gimmick": "NotifyEventGimmick",
             "calc_param": "CalcParam"}


def lines_by_value(fighter):
    """{(status kind value, line): address} of what the fighter's module registers, by VALUE: two
    fighters name the same number differently (Fox's SPECIAL_HI_RUSH and Incineroar's
    SPECIAL_S_THROW are both 0x1E1)."""
    c = consts()
    out = {}
    for (name, line), addr in (status_map(fighter) or {}).items():
        if name in c:
            out[(c[name], line)] = addr
    return out


def common_nonspecial(fighter, status_dir):
    """Whether a fighter's status directory is its override of a common status that is not a
    special or a Final Smash (Landing, Fall, CliffCatch, Dead): one that runs on any host, with the
    host's code."""
    name, _value = kind_const(fighter, status_dir)
    if not name or not name.startswith("FIGHTER_STATUS_KIND_"):
        return False
    rest = name[len("FIGHTER_STATUS_KIND_"):]
    return not rest.startswith(("SPECIAL_", "FINAL"))


# The ArticleModule calls an item made by the item route (native_plan) may get.
ITEM_ROUTE_CALLS = {"is_generatable", "generate_article_have_item"}
# OFF: a fighter's own item needs its owner in the match. have_item(ITEM_KIND_YOUNGLINKBOMB) on Link
# with no Young Link crashed at once (WuBoy and others, the modding Discord, 10/2022; mod-builder/docs/
# discord-research-2026-10-21.md, section 3). On again only if Item Test proves the Links' bombs safe.
ITEM_ROUTE_ENABLED = False

# THE INPUT VERSIONS OF A SOURCE'S SPECIALS (generate's "command_inputs" option), transcribed from
# the source's own command checker: the function its agent init stores at global_table[0x3C]
# (CHECK_SPECIAL_COMMAND), which the common statuses' sub_transition_group_check_special_command
# calls. Ryu's is lua2cpp_ryu +0x5b40 and Ken's the same code at lua2cpp_ken +0x5b80 (it branches on
# FIGHTER_KIND_KEN), Terry's lua2cpp_dolly +0x3b50 with his Rising Tackle at +0x63d0; decompiled with
# their constants named in work/rea/<fighter>-check-special-command.named.c. Each branch is: the cat4
# flag set, the transition term enabled, sub_transition_term_id_cont_disguise true, then
# change_status(<the command status>, true). In the checker's own order, per source:
# (slot, cat4 flag, transition term, status, taken in the air).
# Left out, each for a reason:
#   * Ryu's and Ken's air 214 (Tatsumaki): its branch also asks FighterSpecializer_Ryu::
#     check_special_air_s_command, which reads Ryu's param through main's own WorkModule calls (past the
#     builder's hooks) and refuses near the blast line. On the ground it is the plain branch.
#   * Ken's 41236 and 632 enter ATTACK_COMMAND2/1, command normals, not a special slot.
#   * Terry's 236 and 214 enter SPECIAL_S_COMMAND / SPECIAL_B_COMMAND, the side special the move
#     index maps no statuses for (his sideb is empty), and his supers go through his GO-meter helper.
#   * Kazuya's 623 + B (ATTACK_STEP_2S) and crouch dash (623NB, ATTACK_STEP): no slot yet.
# Kazuya's checker (lua2cpp_demon +0xda80) runs on the ground only, takes his whole 623 family when
# the side OR down special term is enabled, and asks no disguise: rows carry (terms, disguise) for
# him. Rage off (FIGHTER_DEMON_INSTANCE_WORK_ID_FLAG_ENABLE_RAGE_SYSTEM, never set on another body),
# 623 + held A is the Dragon Uppercut, not Rage Drive. His command attacks have slots of their own
# (catalog.COMMAND_SLOTS); the checker's order is 623A held, 623 strict, 623A.
DEMON_623_TERMS = ("FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_S", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_LW")
COMMANDS = {
    "ryu": [("upb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_HI_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_HI_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_HI_COMMAND", True),
            ("neutralb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_N2_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_N2_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_N2_COMMAND", True),
            ("neutralb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_N_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_N_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_N_COMMAND", True),
            ("sideb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_S_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_S_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_S_COMMAND", False)],
    "ken": [("upb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_HI_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_HI_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_HI_COMMAND", True),
            ("neutralb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_N_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_N_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_N_COMMAND", True),
            ("sideb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_S_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_S_COMMAND",
             "FIGHTER_RYU_STATUS_KIND_SPECIAL_S_COMMAND", False)],
    "dolly": [("upb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_HI2_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_HI_COMMAND",
               "FIGHTER_DOLLY_STATUS_KIND_SPECIAL_HI_COMMAND", True),
              ("downb", "FIGHTER_PAD_CMD_CAT4_FLAG_SPECIAL_HI_COMMAND", "FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_LW_COMMAND",
               "FIGHTER_DOLLY_STATUS_KIND_SPECIAL_LW_COMMAND", True)],
    "demon": [("cmd_dragon_uppercut", "FIGHTER_PAD_CMD_CAT4_FLAG_COMMAND_623ALONG", DEMON_623_TERMS,
               "FIGHTER_DEMON_STATUS_KIND_ATTACK_STEP_2L", False, False),
              ("cmd_ewgf", "FIGHTER_PAD_CMD_CAT4_FLAG_COMMAND_623STRICT", DEMON_623_TERMS,
               "FIGHTER_DEMON_STATUS_KIND_ATTACK_STEP_2F", False, False),
              ("cmd_wgf", "FIGHTER_PAD_CMD_CAT4_FLAG_COMMAND_623A", DEMON_623_TERMS,
               "FIGHTER_DEMON_STATUS_KIND_ATTACK_STEP_2", False, False)],
}
# READ BUT NEVER WRITTEN: instance work a ported status reads that none of its fighter's statuses
# writes is set by that fighter's own code in main (its init, its frame), which never runs on
# another body: there it reads 0 (the side table, templates/native.rs). For most that is where the
# source starts anyway: a charge not yet held, a gauge off, Kirby's copy id. For a limit, a
# multiplier, a position or an object id, 0 breaks the move. Little Mac's neutral special compares
# KO_GAGE_MAX_VALUE <= KO_GAGE (operator<= at lua2cpp_littlemac +0x5ea8), so at 0 every one is a KO
# Uppercut. Bowser's and Charizard's breath scale at 0 is a flame of no size, and Shulk's up special
# height multiplier at 0 goes nowhere. Measured 2026-10-22: 45 other fighters' specials that ported
# onto Fox read such work; these names refuse 12 of them.
ZERO_BREAKS = re.compile(r"_(MAX_VALUE|MUL|SCALE|POS|OBJECT_ID|ARTICLE_ID)$")
WORK_WRITE = re.compile(r"WorkModule__(set_float|set_int|set_int64|on_flag|off_flag|set_flag|add_float|add_int|sub_float|"
                        r"sub_int|mul_float|mul_int|div_float|div_int|inc_int|dec_int|count_down_int|turn_off_flag)_impl")
WORK_READ = re.compile(r"WorkModule__(get_float|get_int|get_int64|is_flag)_impl")


@functools.lru_cache(maxsize=None)
def written_work(fighter):
    """The instance work any of the fighter's statuses writes: the WorkModule call after each
    mention of the constant, as the dumps lay a call out (its L2CValue arguments, then the call)."""
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    out = set()
    if not os.path.isdir(sdir):
        return frozenset()
    pat = re.compile(r"(?<![A-Za-z0-9])_?(FIGHTER_[A-Z0-9]+_INSTANCE_WORK_ID_[A-Z0-9_]+)")
    for st in os.listdir(sdir):
        d = os.path.join(sdir, st)
        if not os.path.isdir(d):
            continue
        t = status_text(fighter, d)
        for m in pat.finditer(t):
            tail = t[m.end():m.end() + 600]
            w, r = WORK_WRITE.search(tail), WORK_READ.search(tail)
            if w and (not r or w.start() < r.start()):
                out.add(m.group(1))
    return frozenset(out)


# A body with its own checker: ours would replace it, and its own command moves would stop. And
# Kirby: modders report command inputs on Kirby crash before the match (the SSBU modding Discord,
# mod-builder/docs/discord-research-2026-10-22.md).
COMMAND_HOSTS = {"ryu", "ken", "dolly", "demon", "kirby"}


def command_plan(src, slot, host, plan):
    """The input versions a native port of the source's move brings, from COMMANDS:
    [{"cat4", "term", "kind" (the number it runs at here), "air", "what"}] in the source checker's
    order, or (None, why) when there are some and they cannot come."""
    rows = [r for r in COMMANDS.get(src, []) if r[0] == slot]
    if not rows:
        return [], None
    if host == "kirby":
        return None, "modders report command inputs on Kirby crash before the match"
    if host in COMMAND_HOSTS:
        return None, "%s has command inputs of its own, which another checker would replace" % host
    c = consts()
    moved = dict(plan.get("remap", []))
    ported = {k for k, _line, _off in plan.get("lines", [])}
    out = []
    for row in rows:
        _slot, cat4, terms, status, air = row[:5]
        disguise = row[5] if len(row) > 5 else True
        terms = (terms,) if isinstance(terms, str) else tuple(terms)
        names = (cat4, status) + terms
        if any(c.get(x) is None for x in names):
            return None, "no value for %s" % ", ".join(x for x in names if c.get(x) is None)
        kind = c[status]
        kind = moved.get(kind, kind)
        if kind not in ported:
            return None, "its input version, %s, is not among the statuses ported" % status.split("_STATUS_KIND_")[-1].lower()
        out.append({"cat4": c[cat4], "term": c[terms[0]], "term2": c[terms[1]] if len(terms) > 1 else 0, "kind": kind,
                    "air": air, "disguise": disguise,
                    "what": "%s's %s (%s)" % (src, status.split("_STATUS_KIND_")[-1].lower(), cat4.split("_CAT4_FLAG_")[-1].lower())})
    return out, None

_RESET_CALL = re.compile(r"WorkModule__(off_flag|on_flag|set_int|set_float|[a-z_]+)_impl\(this->moduleAccessor,([^;]*)\);")
_CONTROL = re.compile(r"\b(if|while|for|switch|goto)\b")


def reset_ops(src, status_dir, const):
    """[(line, op, value)] when every use of instance-work `const` in the source's override of a
    common status is a reset to a literal in a line with no control flow -- Wolf's Landing main is
    off_flag(ILLUSION_LANDING); off_flag(REFLECTOR_LANDING); then common's own Landing -- and None
    when any use is anything else (a read, a value computed, a branch). Ghidra's shape: each
    argument is an L2CValue built from the literal or the constant, then as_integer / as_number
    into the variable the call takes."""
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % src, src, src, "status", status_dir)
    out = []
    for fn in sorted(os.listdir(sdir)):
        if not fn.endswith(".c"):
            continue
        text = open(os.path.join(sdir, fn), encoding="utf-8", errors="replace").read()
        if not re.search(r"(?<![A-Za-z0-9])_?%s\b" % const, text):
            continue
        # A status line, which the character can register: not main_loop, the function a main
        # line hands the engine, which runs every frame where no line wrapper is.
        if fn[:-2] not in LINE_RUST:
            return None
        body = text[text.find("{") + 1:text.rfind("}")]
        if _CONTROL.search(body):
            return None
        # And one that wraps common's own function for the line (Wolf's Landing main ends in
        # L2CFighterCommon::status_Landing): then the host has the line too, through common, to run
        # after the resets. (work/rea/common-statusmap.txt is empty, so the map cannot say.)
        if not re.search(r"lua2cpp::L2CFighterCommon::(?:sub_)?status_", body):
            return None
        stack_of = dict(re.findall(r"(\w+) = (?:\(\w+\))?lib::L2CValue::as_(?:integer|number|bool)\((\w+)\);", body))
        built = {}
        for m in re.finditer(r"lib::L2CValue::L2CValue\s*\((\w+),([^;]*)\);|" + _RESET_CALL.pattern, body):
            if m.group(1):
                built[m.group(1)] = m.group(2).strip()
                continue
            op, args = m.group(3), [a.strip() for a in m.group(4).split(",")]
            ids = [built.get(stack_of.get(a, ""), a) for a in args]
            if not any(re.fullmatch(r"_?%s" % const, x) for x in ids):
                continue
            if op in ("off_flag", "on_flag") and len(ids) == 1:
                out.append((fn[:-2], op, None))
                continue
            if op in ("set_int", "set_float") and len(ids) == 2 and re.fullmatch(r"-?\d+(?:\.\d+)?(?:e-?\d+)?", ids[0]):
                out.append((fn[:-2], op, float(ids[0])))
                continue
            return None
        # every mention of the constant must have been one of those calls
        if len(re.findall(r"(?<![A-Za-z0-9])_?%s\b" % const, body)) != sum(1 for o in out if o[0] == fn[:-2]):
            return None
    return out


def native_plan(src, slot, host, need, clone_articles=False):
    """What running the source's own status code for one move on the host takes, or why it cannot.

    {lines: [(kind, line, offset)]   the source's functions, by offset in lua2cpp_<src>.nro
     blank: [(kind, line)]           lines the HOST registers for those kinds and the source does not:
                                     the source's status has no such line, so on the host it must be a
                                     no-op (Fox's SPECIAL_HI has init/exec/exec_stop/fix_camera; Mario's
                                     has pre/main/end only)
     params: [(object, field, value)] the source's own values for the param objects its code names,
                                     which the host would otherwise answer from its own table
     problems: [...]}                 anything that rules it out, in words"""
    import generate
    plan = {"source": src, "slot": slot, "lines": [], "blank": [], "params": [], "problems": [],
            "kinds": sorted({st["value"] for st in need.get("statuses", []) if st.get("value") is not None}),
            "suppressed": [d["name"] for d in need.get("article_detail", []) if not is_object(d)], "clone": []}
    # A move whose articles are the move (a projectile) runs natively when every one of them can be
    # cloned (generate.article_plan): the guard then hands the source's code its clone.
    tier = need.get("tier")
    # AN ITEM, made and held by the two calls Link's down special makes (is_generatable, then
    # generate_article_have_item): inside the native status those become ItemModule calls for the
    # source's OWN item (templates/native.rs, `item`). The code picks its bomb by fighter kind and
    # falls back to Link's on any other, so every item id the move names maps to the source's own:
    # Toon Link's down special on Fox holds Toon Link's bomb. Anything else done to an item refuses.
    items = [d for d in need.get("article_detail", []) if d.get("item")]
    # Made BY THAT CALL in the status code: Diddy's banana and R.O.B.'s gyro come out of their
    # scripts or main, where the route never sees them, and would be missing again.
    calls = set(need.get("article_calls", []))
    if (ITEM_ROUTE_ENABLED and tier == "articles" and clone_articles and items and "generate_article_have_item" in calls and calls <= ITEM_ROUTE_CALLS
            and all(d["const"] in need.get("status_articles", []) for d in items)):
        own = next((d["item"] for d in items if d["const"].startswith("FIGHTER_%s_" % src.upper())), None)
        kind = consts().get(own) if own else None
        if kind is not None:
            plan["items"] = [(d["value"], kind, own) for d in items]
            need = dict(need, article_detail=[d for d in need["article_detail"] if not d.get("item")])
            if not any(is_object(d) for d in need["article_detail"]):
                tier = "self-contained"
    if tier == "articles" and clone_articles:
        real = [d for d in need.get("article_detail", []) if is_object(d)]
        # An article that makes another (the thunder cloud its bolt, Din's flame its blast) does it
        # through its own article table, and a clone carries neither the child's files nor a clone of
        # it: refused until children are cloned with their parent.
        parents = [d for d in real if d.get("spawns") or d.get("feeds")]
        if parents:
            plan["problems"] += ["article %s: makes %s itself, and a clone's own articles are not cloned yet" % (
                d["name"], ", ".join(x.split("_ARTICLE_")[-1].lower() if "_ARTICLE_" in x else x for x in (d.get("spawns") or d.get("feeds"))[:3]))
                for d in parents]
            return plan
        plans = [(d, generate.article_plan(src, d["const"], host)) for d in real]
        bad = [(d, p) for d, p in plans if not p.get("ok")]
        if bad:
            plan["problems"] += ["article %s: %s" % (d["name"], p.get("why")) for d, p in bad]
            return plan
        plan["clone"] = [(d["value"], d["const"]) for d, _p in plans]
        tier = "self-contained"
    if tier != "self-contained":
        plan["problems"].append("%s: %s" % (need.get("tier"), "; ".join(need.get("reasons") or [])))
        return plan
    # AN AERIAL OUT OF A DOUBLE JUMP THAT FOLLOWS THE DOUBLE JUMP'S ANIMATION, on a body whose double
    # jump has no motion to follow: Ness's aerials on Fox stalled in mid-air out of a double jump
    # (Override Test, 2026-10-22). Fox's jump_aerial_f has no MOVE flag; Ness's, Lucas's, Mewtwo's
    # and Yoshi's do. The host's own AttackAir then runs them, as on any body.
    if need.get("inherits_jump_motion") and motion_jump(src) and not motion_jump(host):
        plan["problems"].append("an aerial out of a double jump follows %s's double jump, which moves by its "
                                "animation; %s's does not, so it would hold still in mid-air" % (src, host))
        return plan
    # INSTANCE WORK, slot by slot (mod-builder/ANY-MOVE.md, stage 2). Past the end of the host's
    # array: a side table (templates/native.rs, "the instance work"). Inside it and unused by the
    # host: the host's own slot, which nothing else touches. Used by the host for its own meaning,
    # or by the source's other statuses (a reset on landing): refused for now.
    c = consts()
    plan["shim"] = []
    for w in need.get("instance_work", []):
        m = re.match(r"^FIGHTER_[A-Z0-9]+_INSTANCE_WORK_ID_(INT64|INT|FLOAT|FLAG)_", w)
        v = c.get(w)
        if not m or v is None:
            plan["problems"].append("instance work %s has no value" % w)
            continue
        if w not in written_work(src):
            if ZERO_BREAKS.search(w):
                plan["problems"].append("it reads its %s, which only %s's own code sets: here it would be 0" % (
                    w.split("_INSTANCE_WORK_ID_")[-1].lower(), src))
                continue
            # Starts at 0 here, as it does on the source until its own code moves it (the report says so).
            plan.setdefault("zero_start", []).append(w)
        kind = m.group(1)
        # SHARED WITH ANOTHER OF THE SOURCE'S STATUSES matters only through one that runs on this
        # character with code other than the source's: a common status the source overrides
        # (Landing resetting a landing-lag frame, Fall a cancel flag). The source's own statuses, its
        # other specials and its Final Smash never run here unless they are ported natively from it,
        # and then they share the same side table, as on the source.
        harmful = [d for d in need.get("work_outside", {}).get(w, []) if common_nonspecial(src, d)]
        # ONLY RESET THERE: the source's override of that common status sets the slot to a literal
        # and nothing more (Wolf's Landing clears his reflector-landing flag, then runs common's
        # Landing). The character makes the same resets on that line itself, before the host's own
        # line runs (templates/native.rs, `resets`), and the slot is shared like any other.
        ops = {d: reset_ops(src, d, w) for d in harmful}
        bad = [d for d in harmful if ops[d] is None or kind_const(src, d)[1] is None]
        if bad:
            plan["problems"].append("its %s is also used by %s's %s" % (
                w.split("_INSTANCE_WORK_ID_")[-1].lower(), src, ", ".join(bad[:3])))
            continue
        for d in harmful:
            for line, op, value in ops[d]:
                plan.setdefault("resets", []).append({"kind": kind_const(src, d)[1], "status": d, "line": line, "op": op,
                                                      "id": v, "value": value or 0.0, "work": w})
        hostmine = host_work(host, kind)
        if v in hostmine:
            # The host's own slot, with the host's own meaning: kept in the side table too, but only
            # while the source's code or one of its statuses runs (templates/native.rs, SHIM_CTX), so
            # the host's code keeps its slot everywhere else.
            plan["shim"].append((kind, v, w))
            plan.setdefault("shim_ctx", []).append(v)
            continue
        if v >= work_term(host, kind):
            plan["shim"].append((kind, v, w))
    if need.get("missing_targets"):
        plan["problems"].append("changes to statuses outside this move (%s)" % ", ".join(
            t.split("_STATUS_KIND_")[-1].lower() for t in need["missing_targets"][:4]))
    src_lines, host_lines, common_lines = lines_by_value(src), lines_by_value(host), lines_by_value("common")
    # The host has a line there to run after the resets: its own, or common's, which the source's
    # line wraps (reset_ops).
    for r in plan.get("resets", []):
        r["host_line"] = True
    for st in need.get("statuses", []):
        v = st.get("value")
        if v is None:
            plan["problems"].append("no value for status %s" % st["dir"])
            continue
        mine = {ln: a for (k, ln), a in src_lines.items() if k == v}
        if not mine:
            plan["problems"].append("%s registers no function for %s" % (src, st["dir"]))
        for ln, addr in sorted(mine.items()):
            if ln not in LINE_RUST:
                plan["problems"].append("line %s of %s has no smashline marker" % (ln, st["dir"]))
                continue
            plan["lines"].append((v, ln, addr - NRO_BASE))
        for (k, ln) in sorted(host_lines):
            if k == v and ln not in mine:
                if (k, ln) in common_lines:
                    # The source would run the COMMON function on that line, which lives in
                    # lua2cpp_common: not wired yet.
                    plan["problems"].append("%s's %s line %s is the common module's" % (src, st["dir"], ln))
                elif ln in LINE_RUST:
                    plan["blank"].append((v, ln))
    # The source's own numbers for the param objects its code names (param_special_*), entry [0] of
    # a list, as WorkModule::get_param_* reads them.
    import sqlite3
    sq = sqlite3.connect(gamedb.SQLITE)
    objects = sorted({p for p in need.get("params", []) if p.startswith("param_special")})
    for obj in objects:
        for path, value in sq.execute("select path, value from params where fighter=? and source='vl.prc' and path like ?",
                                      (src, obj + ".%")):
            m = re.match(r"^%s\.(?:\[0\]\.)?([a-z0-9_]+)$" % re.escape(obj), path)
            try:
                num = float(value)
            except (TypeError, ValueError):
                continue
            if m:
                plan["params"].append((generate.hx(obj), generate.hx(m.group(1)), num, "%s.%s" % (obj, m.group(1))))
    return plan


DISASM = os.path.join(ROOT, "tools", "disasm", "target", "release", "disasm.exe")
NRO_DIR = os.path.join(ROOT, "work", "arc-nro", "prebuilt", "nro", "release")
ACMD_CACHE = os.path.join(ROOT, "work", "builder", "acmdmap")


def elf_functions(fighter, pattern):
    """[(name, address, size)] of the annotated ELF's symbols (work/rea/lua2cpp_<f>.elf) matching."""
    import struct
    path = os.path.join(REA, "lua2cpp_%s.elf" % fighter)
    if not os.path.isfile(path):
        return []
    data = open(path, "rb").read()
    shoff, = struct.unpack_from("<Q", data, 0x28)
    shentsize, shnum, _ = struct.unpack_from("<HHH", data, 0x3A)
    secs = [struct.unpack_from("<IIQQQQIIQQ", data, shoff + i * shentsize) for i in range(shnum)]
    out = []
    for name, typ, flags, addr, offset, size, link, info, align, entsize in secs:
        if typ not in (2, 11):
            continue
        strtab = secs[link]
        for j in range(size // 24):
            st_name, st_info, _o, _sh, value, sz = struct.unpack_from("<IBBHQQ", data, offset + j * 24)
            start = strtab[4] + st_name
            sym = data[start:data.index(b"\0", start)].decode("utf-8", "replace")
            if sym and re.search(pattern, sym) and st_info & 0xF == 2:
                out.append((sym, value, sz))
    return out


@functools.lru_cache(maxsize=None)
def acmd_map(fighter):
    """{(category, script hash): address} of the scripts the fighter's own module registers.

    Read from the module's create_agent_fighter_animcmd_<category>_<f> functions the way
    `disasm --statusmap` reads status registrations: each script is `adrp x1 / add x1` (the
    function), `mov x2 / movk x2, lsl 16 / movk x2, lsl 32` (its hash40), then a call to
    L2CAgent::sv_set_function_hash. A hash registered at two addresses (a weapon agent's script of
    the same name) is left out: which one is meant is not known. Cached in work/builder/acmdmap."""
    import json
    import subprocess
    cache = os.path.join(ACMD_CACHE, fighter + ".json")
    if os.path.isfile(cache):
        try:
            return {(c, int(h, 16)): a for c, h, a in json.load(open(cache, encoding="utf-8"))}
        except (OSError, ValueError):
            pass
    nro = os.path.join(NRO_DIR, "lua2cpp_%s.nro" % fighter)
    if not (os.path.isfile(nro) and os.path.isfile(DISASM)):
        return {}
    seen = {}
    for cat in ("game", "effect", "sound", "expression"):
        for sym, addr, size in elf_functions(fighter, r"create_agent_fighter_animcmd_%s_%s\b|create_agent_fighter_animcmd_%s_%sE" % (cat, fighter, cat, fighter)):
            r = subprocess.run([DISASM, nro, "0x%x" % addr, str(size // 4 + 1)], capture_output=True, text=True, errors="replace")
            x1 = x2 = None
            for line in r.stdout.splitlines():
                m = re.match(r"^0x([0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)$", line)
                if not m:
                    continue
                pc, ins = int(m.group(1), 16), m.group(2)
                a = re.match(r"adrp x1, \$([+-]0x[0-9a-f]+)", ins)
                if a:
                    x1 = (pc & ~0xFFF) + int(a.group(1), 16)
                    continue
                a = re.match(r"add x1, x1, #(0x[0-9a-f]+)", ins)
                if a and x1 is not None:
                    x1 += int(a.group(1), 16)
                    continue
                a = re.match(r"mov x2, #(0x[0-9a-f]+)$", ins)
                if a:
                    x2 = int(a.group(1), 16)
                    continue
                a = re.match(r"movk x2, #(0x[0-9a-f]+), lsl #(16|32)", ins)
                if a and x2 is not None:
                    x2 |= int(a.group(1), 16) << int(a.group(2))
                    continue
                if "sv_set_function_hash" in ins and x1 is not None and x2 is not None:
                    seen.setdefault((cat, x2), set()).add(x1)
                    x1 = x2 = None
    out = {k: next(iter(v)) for k, v in seen.items() if len(v) == 1}
    os.makedirs(ACMD_CACHE, exist_ok=True)
    json.dump([[c, "0x%x" % h, a] for (c, h), a in sorted(out.items())], open(cache, "w", encoding="utf-8"))
    return out


@functools.lru_cache(maxsize=1)
def gamedb_labels():
    import generate
    return generate.param_labels()


def catalog_all(db):
    """{fighter: {slot: needs}} for every class-3 move in the database."""
    out = {}
    for f, moves in db["moves"].items():
        for slot, m in moves.items():
            if m.get("klass") == 3:
                out.setdefault(f, {})[slot] = analyse(f, slot, m)
    return out


if __name__ == "__main__":
    import collections
    import json
    import sys
    db = gamedb.load()
    cat = catalog_all(db)
    tiers = collections.Counter(n["tier"] for moves in cat.values() for n in moves.values())
    print(json.dumps(dict(tiers), indent=1))
    if len(sys.argv) > 2:
        print(json.dumps(analyse(sys.argv[1], sys.argv[2], db["moves"][sys.argv[1]][sys.argv[2]]), indent=1)[:4000])
