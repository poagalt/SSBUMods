#!/usr/bin/env python3
"""Ports a source fighter's `expression_` script to Rat of Doom.

    python tools/port-expressions.py <dump.txt> expression_<fname> [--loop clear|sync] [--report FILE]

WHY THIS EXISTS. A motion entry names four scripts and until 2026-10-20 this port installed three:
every ported move ran PIKACHU'S expression script, or none. That script is where a move keeps its
controller rumble, its camera quake, its slope alignment, its charge physics, the hand it hides a
held item from, and -- the one that is not cosmetic -- the joint its hitboxes judge direction from
(`set_attack_reference_joint_id`). docs/the-article-path.md Part 8 audited the gap and deliberately
left it; the deep per-move audit asked for every move to match "in every single way", so it is
closed here, with two things Part 8 worried about settled:

  * A HIDDEN ITEM IS NOT STRANDED BY AN INTERRUPTED MOVE. Pikachu's own taunts hide a held item and
    no script of his ever shows it again (only Skull Bash's end does), yet items reappear after a
    taunt -- the engine restores the visibility itself. So the donor's hide is safe to port as is.
  * EVERY REFERENCE JOINT THE DONORS NAME EXISTS ON PIKACHU (handr, handl, toer, armr, arml; checked
    against work/checkanim/bones.txt), so each is ported as written. A joint he lacks fails the port.

WHAT IS DROPPED, and why, each one a decision rather than an omission:

  * `VisibilityModule::set_int64` -- the donor's own mesh groups (G&W's `head` -> `head_close`).
    Pikachu has no such group; there is nothing to switch.
  * `WorkModule` calls on a DONOR-NUMBERED id (`FIGHTER_<DONOR>_...`). Every fighter numbers its
    instance work from the same base, so the id is one of Pikachu's own flags (Byleth's
    SWORD_REQ_EFFECT_AURA would set one of his). The common ids -- FIGHTER_INSTANCE_WORK_ID_*,
    FIGHTER_STATUS_* -- are ported. Byleth's sword aura is src/sword's job.

Anything else the port does not recognise is reported, and tools/gen-moves.sh fails on a report.

TWO DUMP ARTIFACTS ARE REPAIRED, both checked against the binary:

  * The held-smash test. The dump prints `WorkModule::is_flag(.., SMASH_SMASH_HOLD_TO_ATTACK);` as a
    bare statement and then `if(methodlib::L2CValue::operator==(...)(false, true)){`, a comparison
    it failed to decompile. lua2cpp_littlemac's own code (decomp line 64450) is
    `if is_flag(SMASH_HOLD_TO_ATTACK) == true { .. }`, which is what is emitted.
  * The last block's guard. The dump prints a script's final block without its `if is_excute`
    (the rapid jab's binary has one per block); a kept call outside every is_excute block is put
    back inside one, as tools/port-effects.py does for effects.

  * A `for` loop's closer. Ptooie's blow (`for _ in 0..9 { rumble; wait 14 }`) is printed with no
    `}` for the loop, so the function's own closer ends it. A `for` block still open when the body
    ends is closed there; any other open block is still an error.

LOOPS ARE READ FROM THE SCRIPT'S OWN MARKER, not from a list: whichever of `wait_loop_clear()` and
`wait_loop_sync_mot()` the dump prints decides the shape below (`--loop` is still accepted and
must agree). A list shared with the sound scripts was wrong for Ptooie's blow, whose expression
loops and whose sound does not.

LOOPS. `--loop clear` is the rapid jab: the dump prints the do/while(true) rotated, with
`wait_loop_clear()` FIRST, exactly as tools/restore-loop.awk finds the game script; the body is
rebuilt as `loop { <after> <before> wait_loop_clear }`. `--loop sync` is a motion-synced loop
(DK's carry walks): `wait_loop_sync_mot()` printed first, rebuilt as `loop { <body> sync }`, the
shape tools/extract-sounds.awk gives the same motions' sound scripts.
"""
import re
import sys

# Calls ported verbatim (after the rewrites below), matched on the statement's start.
KEEP = (
    "ControlModule::set_rumble(",
    "ItemModule::set_have_item_visibility(",
    "ItemModule::set_attach_item_visibility(",
    "AttackModule::set_attack_reference_joint_id(",
    "macros::RUMBLE_HIT(",
    "macros::QUAKE(",
    "slope!(",
    "camera!(",
    "physics!(",
    "notify_event_msc_cmd!(",
    "execute(agent.lua_state_agent, ",
)
# Calls dropped on purpose (see the module doc).
DROP = (
    "VisibilityModule::set_int64(",
)
# Joints Pikachu has, for the reference-joint call. A joint outside this set fails the port rather
# than being guessed.
JOINTS = {"handr", "handl", "toer", "armr", "arml", "top", "hip", "head", "legr", "legl",
          "footr", "footl", "kneer", "kneel", "shoulderr", "shoulderl"}
WORK = re.compile(r"^(?:if )?WorkModule::(on_flag|off_flag|is_flag)\(agent\.module_accessor, \*([A-Z0-9_]+)\)")
COMMON_ID = re.compile(r"^FIGHTER_(INSTANCE_WORK_ID|STATUS)_")


def body_of(lines, want):
    body, infn, depth = [], False, 0
    for ln in lines:
        if not infn:
            if re.match(r'unsafe extern "C" fn %s\(' % re.escape(want), ln):
                infn, depth = True, ln.count("{") - ln.count("}")
            continue
        depth += ln.count("{") - ln.count("}")
        if depth <= 0:
            break
        body.append(ln.rstrip("\n"))
    return body, infn


def port(lines, want):
    body, found = body_of(lines, want)
    out, problems = [], []
    # Each block: (emitted, is_excute). emitted is False for a block dropped with everything in it.
    stack = []
    # The flag a bare `WorkModule::is_flag(..)` statement just read, for the garbled `if` after it.
    pending_flag = None
    # Stack depths at which a `for` block was opened, innermost last.
    fors = []

    def live():
        return all(e for e, _ in stack)

    def pad():
        return "    " * (len([1 for e, _ in stack if e]) + 1)

    def guarded():
        return any(x for _, x in stack)

    def emit_call(line):
        if guarded():
            out.append(pad() + line)
        else:
            out.append(pad() + "if macros::is_excute(agent) {")
            out.append(pad() + "    " + line)
            out.append(pad() + "}")

    for raw in body:
        s = raw.strip()
        if not s:
            continue
        if s in ("wait_loop_clear();", "wait_loop_sync_mot();"):
            out.append("@@" + s)
            continue
        if s.startswith("for _ in ") and s.endswith("{") and re.match(r"^for _ in 0\.\.[0-9]+ \{$", s):
            if live():
                out.append(pad() + s)
            stack.append((True, False))
            fors.append(len(stack))
            continue
        if s == "}":
            if not stack:
                problems.append("UNBALANCED brace")
                continue
            if fors and fors[-1] == len(stack):
                fors.pop()
            emitted, _ = stack.pop()
            if emitted and live():
                out.append(pad() + "}")
            continue
        if s == "} else {":
            emitted, x = stack.pop()
            if emitted and live():
                out.append(pad() + "} else {")
            stack.append((emitted, x))
            continue
        if s == "else {":
            if live():
                out.append(pad() + "else {")
            stack.append((True, False))
            continue
        if s == "if macros::is_excute(agent) {":
            if live():
                out.append(pad() + s)
            stack.append((True, True))
            continue
        if s.startswith("if(methodlib::L2CValue::operator==") and s.endswith("(false, true)){"):
            if pending_flag is None:
                problems.append("a garbled comparison with no is_flag before it")
                stack.append((False, False))
                continue
            if COMMON_ID.match(pending_flag):
                if live():
                    out.append(pad() + "if WorkModule::is_flag(agent.module_accessor, *%s) {" % pending_flag)
                stack.append((True, False))
            else:
                stack.append((False, False))
            pending_flag = None
            continue
        m = WORK.match(s)
        if s.startswith("if ") and s.endswith("{"):
            if m and m.group(1) == "is_flag" and COMMON_ID.match(m.group(2)):
                if live():
                    out.append(pad() + s)
                stack.append((True, False))
                continue
            if m and not COMMON_ID.match(m.group(2)):
                # A test of a donor-numbered flag: the block it guards is the donor's own business.
                stack.append((False, False))
                continue
            problems.append("UNKNOWN condition: " + s)
            stack.append((False, False))
            continue
        if m and m.group(1) == "is_flag" and s.endswith(");"):
            # The bare read the garbled comparison on the next line tests; emitted with it.
            pending_flag = m.group(2)
            continue
        if not live():
            continue
        if re.match(r"^(frame|wait)\(agent\.lua_state_agent, [0-9.]+\);$", s):
            out.append(pad() + s)
            continue
        if m:
            if COMMON_ID.match(m.group(2)):
                emit_call(s)
            continue
        if s.startswith(DROP):
            continue
        # `physics(...)` is how the dump prints the smash_script macro.
        if s.startswith("physics(*"):
            s = "physics!(agent, " + s[len("physics("):]
        # The two-argument lua call `set_attach_item_visibility(visible)` reaches the C++ binding
        # with 0xff as its third argument -- lua2cpp_gamewatch's own call (decomp line 47724) is
        # `ItemModule__set_attach_item_visibility_impl(boma, visible, 0xff)` -- and skyline-smash
        # exposes all three.
        m2 = re.match(r"^ItemModule::set_attach_item_visibility\(agent\.module_accessor, (true|false)\);$", s)
        if m2:
            s = "ItemModule::set_attach_item_visibility(agent.module_accessor, %s, 0xff);" % m2.group(1)
        if s.startswith(KEEP):
            j = re.search(r'set_attack_reference_joint_id\(agent\.module_accessor, Hash40::new\("([a-z0-9_]+)"\)', s)
            if j and j.group(1) not in JOINTS:
                problems.append("UNKNOWN joint for Pikachu: " + j.group(1))
                continue
            if s.startswith("execute("):
                out.append(pad() + s)
            else:
                emit_call(s)
            continue
        problems.append("UNKNOWN statement: " + s)
    # The dump's missing `for` closers: only `for` blocks may be left open, and they close here.
    while stack and fors and fors[-1] == len(stack):
        fors.pop()
        emitted, _ = stack.pop()
        if emitted and live():
            out.append(pad() + "}")
    if stack:
        problems.append("UNBALANCED: %d block(s) left open" % len(stack))
    return out, problems, found


def loop_shape(out, kind, problems):
    marks = [i for i, ln in enumerate(out) if ln.startswith("@@")]
    rest = [ln for ln in out if not ln.startswith("@@")]
    found = None
    if marks:
        found = "clear" if "wait_loop_clear" in out[marks[0]] else "sync"
    if kind is not None and kind != found:
        problems.append("--loop %s given but the script's marker says %s" % (kind, found))
    kind = found
    if kind is None:
        return rest
    if len(marks) != 1:
        problems.append("expected exactly one loop marker, found %d" % len(marks))
        return rest
    before, after = out[:marks[0]], out[marks[0] + 1:]
    inner = ["    " + ln for ln in (after + before)]
    if kind == "clear":
        return ["    loop {"] + inner + ["        macros::wait_loop_clear(agent);", "    }"]
    return (["    loop {"] + inner +
            ["        agent.clear_lua_stack();",
             "        smash::app::sv_animcmd::wait_loop_sync_mot(agent.lua_state_agent);",
             "    }"])


def main():
    args = sys.argv[1:]
    report = None
    if "--report" in args:
        i = args.index("--report")
        report = args[i + 1]
        del args[i:i + 2]
    kind = None
    if "--loop" in args:
        i = args.index("--loop")
        kind = args[i + 1]
        del args[i:i + 2]
        if kind not in ("clear", "sync"):
            sys.exit("--loop takes clear or sync")
    src, want = args
    out, problems, found = port(open(src, encoding="utf-8").read().split("\n"), want)
    out = loop_shape(out, kind, problems)
    print("\n".join(out))
    if problems:
        for p in problems:
            sys.stderr.write("%s: %s\n" % (want, p))
        if report:
            with open(report, "a", encoding="utf-8") as fh:
                for p in problems:
                    fh.write("%s: %s\n" % (want, p))


if __name__ == "__main__":
    main()
