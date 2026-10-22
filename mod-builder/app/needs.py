"""What a move needs beyond its scripts and animation: the feasibility oracle (PLAN.md), measured.

For a status-machine move (class 3) it reads the source fighter's own decompiled status code
(vendor/ssbu-status-all) and status map (work/rea/<f>-statusmap.txt) and reports:

  statuses        every status the move runs, its status kind's VALUE (work/emu/consts-1305.csv,
                  recovered from 13.0.5 main by emulation) and whether the map has its functions
  transitions     the source's own status kinds the code changes to, which must all be ported
  instance_work   the source's instance-work ids it reads or writes (fighter-wide state)
  articles        the articles it generates
  specializer     FighterSpecializer_<Source>:: calls (code in main that assumes the source's layout)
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
VICTIM = re.compile(r"CaptureModule::|LINK_NO_CAPTURE|CATCHED|_CATCH_|capture_|FIGHTER_STATUS_KIND_CAPTURE|THROWN", re.I)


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


TRANSITION = re.compile(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_STATUS_KIND_[A-Z0-9_]+)")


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
        text = "\n".join(open(os.path.join(dd, f), encoding="utf-8", errors="replace").read() for f in os.listdir(dd) if f.endswith(".c"))
        for t in TRANSITION.findall(text):
            d = by_const.get(t)
            if d and d not in out:
                out.append(d)
    return out


def analyse(fighter, slot, smove):
    """The needs of one move; {} for a move that is not class 3."""
    if smove.get("klass") != 3:
        return {}
    smove = dict(smove, statuses=closure_dirs(fighter, smove.get("statuses", [])))
    sdir = os.path.join(STATUS_ROOT, "lua2cpp_%s.nro" % fighter, fighter, fighter, "status")
    smap = status_map(fighter)
    statuses, text = [], []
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
            text.append(open(os.path.join(d, ln + ".c"), encoding="utf-8", errors="replace").read())
    c = "\n".join(text)
    own_kinds = {s["kind"] for s in statuses if s["kind"]}
    # Ghidra writes the constants with a leading underscore (_FIGHTER_MARIO_GENERATE_ARTICLE_CAPPY),
    # and \b does not fall between "_" and "F": a word boundary missed every one of them, which is how
    # Mario's up-B passed as article-free and spawned Fox's Arwing shot on hardware (2026-10-21).
    transitions = sorted(t for t in set(re.findall(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_STATUS_KIND_[A-Z0-9_]+)", c)) if not t.endswith("_NUM"))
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
    articles = sorted(set(re.findall(r"(?<![A-Za-z0-9])(FIGHTER_[A-Z0-9]+_GENERATE_ARTICLE_[A-Z0-9_]+)", c)) | set(smove.get("articles") or []))
    # A COSMETIC article -- one whose agent has no hitbox in any script (Mario's Cappy has no scripts
    # at all) -- can be left unspawned without changing the move; one with hitboxes is the move.
    detail = [article_detail(fighter, a) for a in articles]
    cosmetic = [d for d in detail if d["hitboxes"] == 0]
    articles_real = [d["const"] for d in detail if d["hitboxes"]]
    specializer = sorted(set(re.findall(r"FighterSpecializer_[A-Za-z]+::([a-z0-9_]+)", c)))
    # The ArticleModule calls the status code makes (lua_bind ..._impl), for the guard's scope.
    article_calls = sorted(set(re.findall(r"ArticleModule__([a-z0-9_]+?)_impl", c)))
    victim = bool(VICTIM.search(c))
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
        reasons.append("holds a victim: the victim's half is kind-keyed engine code")
    elif specializer:
        tier = "fighter-system"
        reasons.append("calls %s's own code in main (%s)" % (fighter, ", ".join(specializer[:4])))
    elif articles_real:
        tier = "articles"
        reasons.append("spawns %s" % ", ".join(a.split("_ARTICLE_")[-1].lower() for a in articles_real[:4]))
    else:
        tier = "self-contained"
        if cosmetic:
            reasons.append("its cosmetic article(s) are not spawned: %s" % ", ".join(d["name"] for d in cosmetic))
    if missing_targets:
        reasons.append("changes to statuses outside this move (%s)" % ", ".join(t.split("_STATUS_KIND_")[-1].lower() for t in missing_targets[:4]))
    return {"tier": tier, "reasons": reasons, "statuses": statuses, "transitions": transitions,
            "missing_targets": missing_targets, "instance_work": work, "work_outside": work_outside,
            "articles": articles, "article_detail": detail, "article_calls": article_calls,
            "specializer": specializer, "victim": victim, "params": params[:60]}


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
    import sqlite3
    name = const.split("_GENERATE_ARTICLE_")[-1].lower()
    if fighter not in _AGENT_BOXES:
        sq = sqlite3.connect(gamedb.SQLITE)
        _AGENT_BOXES[fighter] = dict(sq.execute("select agent, count(*) from hitboxes where fighter=? group by agent", (fighter,)))
    boxes = _AGENT_BOXES[fighter]
    agent = "%s_%s" % (fighter, name)
    if agent not in boxes:
        agent = next((a for a in sorted(boxes) if a.replace("_", "") == agent.replace("_", "")), agent)
    return {"const": const, "name": name, "value": consts().get(const), "agent": agent, "hitboxes": boxes.get(agent, 0)}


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
            "suppressed": [d["name"] for d in need.get("article_detail", []) if not d["hitboxes"]], "clone": []}
    # A move whose articles are the move (a projectile) runs natively when every one of them can be
    # cloned (generate.article_plan): the guard then hands the source's code its clone.
    tier = need.get("tier")
    if tier == "articles" and clone_articles:
        real = [d for d in need.get("article_detail", []) if d["hitboxes"]]
        plans = [(d, generate.article_plan(src, d["const"])) for d in real]
        bad = [(d, p) for d, p in plans if not p.get("ok")]
        if bad:
            plan["problems"] += ["article %s: %s" % (d["name"], p.get("why")) for d, p in bad]
            return plan
        plan["clone"] = [(d["value"], d["const"]) for d, _p in plans]
        tier = "self-contained"
    if tier != "self-contained":
        plan["problems"].append("%s: %s" % (need.get("tier"), "; ".join(need.get("reasons") or [])))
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
        kind = m.group(1)
        # SHARED WITH ANOTHER OF THE SOURCE'S STATUSES matters only through one that runs on this
        # character with code other than the source's: a common status the source overrides
        # (Landing resetting a landing-lag frame, Fall a cancel flag). The source's own statuses, its
        # other specials and its Final Smash never run here unless they are ported natively from it,
        # and then they share the same side table, as on the source.
        harmful = [d for d in need.get("work_outside", {}).get(w, []) if common_nonspecial(src, d)]
        if harmful:
            plan["problems"].append("its %s is also used by %s's %s" % (
                w.split("_INSTANCE_WORK_ID_")[-1].lower(), src, ", ".join(harmful[:3])))
            continue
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
