"""Moves that depend on something only their own fighter has, measured and explained.

    python -I mod-builder/app/trouble.py scan      # measure every fighter's moves (minutes)
    python -I mod-builder/app/trouble.py rescan    # analyse the last scan's outputs again (seconds)
    python -I mod-builder/app/trouble.py           # print what the last scan found

THE MEASUREMENT. Every fighter's every move is generated onto another body (Mario's, or Luigi's for
Mario's own moves), and each game script's hitboxes are counted twice: in the game's own script
(SSBU-Dumped-Scripts) and in what the generator wrote. A move whose script reads its fighter's own
state -- Steve's tool material, Inkling's ink, Robin's tome uses -- has that branch dropped on any
other body, because nothing there sets it; if the hitboxes lived inside the branch they go with it.
The scan also records which of the fighter's own instance-work values each script reads, which is
what names the system.

THE SYSTEMS (SYSTEMS below) are written by hand from those readings and the game: what the system
is, what porting a move without it does, and what could be done about it. The GUI shows them
beside the move (/api/trouble), and mod-builder/TROUBLE-MOVES.md is the report.
"""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gamedb  # noqa: E402
import generate  # noqa: E402

ROOT = generate.ROOT
OUT = os.path.join(ROOT, "work", "builder", "trouble.json")
DUMP = os.path.join(ROOT, "vendor", "SSBU-Dumped-Scripts", "smashline")
ATTACK = re.compile(r"\bATTACK(?:_ABS)?\(agent")


def dumped_scripts(f):
    """{script name: body} of fighter f's own agent, from the dumps."""
    d = os.path.join(DUMP, "lua2cpp_%s" % f, f)
    out = {}
    if not os.path.isdir(d):
        return out
    for fn in os.listdir(d):
        if not fn.endswith(".txt"):
            continue
        text = open(os.path.join(d, fn), encoding="utf-8", errors="replace").read()
        for m in re.finditer(r"unsafe extern \"C\" fn ([a-z0-9_]+)\(agent: &mut L2CAgentBase\) \{(.*?)\n\}\n", text, re.S):
            out[m.group(1)] = m.group(2)
    return out


def generated_scripts(moves_rs, f):
    """{(slot, script): body} of what the generator wrote for fighter f. A function is named
    <slot>_<fighter>_<script>, and slot ids have underscores of their own (getup_d, taunt_side)."""
    import catalog
    slots = "|".join(sorted((re.escape(s[0]) for s in catalog.SLOTS), key=len, reverse=True))
    out = {}
    text = open(moves_rs, encoding="utf-8", errors="replace").read()
    for m in re.finditer(r"unsafe extern \"C\" fn (%s)_%s_([a-z0-9_]+)\(agent: &mut L2CAgentBase\) \{(.*?)\n\}\n" % (slots, re.escape(f)), text, re.S):
        out[(m.group(1), m.group(2))] = m.group(3)
    return out


def analyse(f, moves_rs, moves, src=None):
    """{slot: [{script, boxes, kept, reads}]}: each game script of the fighter's ported slots whose
    hitboxes do not all survive, or that reads the fighter's own state."""
    src = src if src is not None else dumped_scripts(f)
    gen = generated_scripts(moves_rs, f)
    per = {}
    other = "luigi" if f == "mario" else "mario"
    for (slot, script), body in gen.items():
        if not script.startswith("game_"):
            continue
        sb = src.get(script, "")
        n_src, n_gen = len(ATTACK.findall(sb)), len(ATTACK.findall(live(body)))
        # The move as its own fighter plays it with the system off (no Arsene, no ink): the source's
        # script with the same conditions rebuilt and read as they start. What the port can match.
        folded = [generate.fold_own_state(l, other)[0] for l in generate.rebuild_flag_conditions(sb.split("\n"))]
        n_off = len(ATTACK.findall(live("\n".join(folded))))
        state = own_state(f, sb)
        if n_gen < n_src or state:
            per.setdefault(slot, []).append({"script": script, "boxes": n_src, "boxes_off": n_off, "kept": n_gen, "reads": state})
    # A slot with hitboxes in the game whose game script was not written at all lost everything.
    for slot, m in moves.items():
        if m and m.get("klass") != 3 and (m.get("hitboxes") or 0) > 0 and not any(k[0] == slot for k in gen):
            per.setdefault(slot, []).append({"script": None, "boxes": m.get("hitboxes"), "kept": 0, "reads": []})
    return per


def rescan(log=print):
    """analyse() again over the scan's existing outputs (work/builder/out/scan_<f>), no generation."""
    db = gamedb.load()
    results = {}
    for f, moves in sorted(db["moves"].items()):
        moves_rs = os.path.join(generate.OUT_ROOT, "scan_%s" % f, "plugin", "src", "moves.rs")
        if os.path.isfile(moves_rs):
            results[f] = analyse(f, moves_rs, moves)
    json.dump(results, open(OUT, "w", encoding="utf-8"), indent=1)
    log("%d fighter(s) analysed" % len(results))
    return results


def live(body):
    """The script without its dead branches: an `if false { ... }` block (a condition on the source's
    own state, read as it starts on another body: generate.fold_own_state) never runs, and its
    hitboxes don't count as kept. A matching `else` stays: that branch is the one that runs."""
    out, i = [], 0
    while True:
        j = body.find("if false {", i)
        if j < 0:
            out.append(body[i:])
            return "".join(out)
        out.append(body[i:j])
        k, depth = j + len("if false {"), 1
        while k < len(body) and depth:
            depth += {"{": 1, "}": -1}.get(body[k], 0)
            k += 1
        i = k


def own_state(f, body):
    """The fighter's own instance-work values a script reads or writes."""
    return sorted(set(re.findall(r"FIGHTER_%s_INSTANCE_WORK_ID_[A-Z0-9_]+" % f.upper(), body)))


def scan(log=print):
    db = gamedb.load()
    results = {}
    fighters = [f["id"] for f in db["fighters"] if f.get("source") == "ok" and f["id"] not in ("koopag", "nana", "miienemyf", "miienemyg", "miienemys")]
    for i, f in enumerate(fighters, 1):
        moves = db["moves"].get(f, {})
        host = "luigi" if f == "mario" else "mario"
        slots = {slot: f for slot, m in moves.items() if m and m.get("klass") != 3}
        if not slots:
            continue
        spec = {"id": "scan_%s" % f, "name": "Scan %s" % f, "name_id": "scan%s" % f, "host": host, "base": 8, "colours": 1,
                "moves": slots, "stats": {}, "options": {"clone_articles": True}}
        try:
            r = generate.generate(spec, db, progress=lambda m: None)
        except Exception as e:  # one fighter's failure is that fighter's row, not the scan's
            log("%s: generation failed: %s" % (f, e))
            continue
        moves_rs = os.path.join(generate.OUT_ROOT, spec["id"], "plugin", "src", "moves.rs")
        if not r.get("ok") or not os.path.isfile(moves_rs):
            log("%s: did not generate: %s" % (f, "; ".join(r.get("errors") or [])))
            continue
        per = analyse(f, moves_rs, moves)
        results[f] = per
        log("%d/%d %s: %d slot(s) to look at" % (i, len(fighters), f, len(per)))
    json.dump(results, open(OUT, "w", encoding="utf-8"), indent=1)
    return results


# Each fighter-wide system: what it is, what porting a move without it does today, and the way out.
# `moves`: the slots it touches ("all" for every move of the fighter), from the scan and the game.
SYSTEMS = {
    "pickel": {"name": "Steve's mining and crafting",
               "what": "Steve mines materials with his neutral special and crafts tools from them. His sword, axe, pickaxe and shovel moves "
                       "hit harder and reach further at each material tier, and break down with use.",
               "porting": "His tool moves branch on the material of the tool in hand, which only Steve has. On another body the branches "
                          "are dropped, and every hitbox that lived inside one goes with them, so most of his tool moves hit nothing.",
               "fix": "Pick one tier and port that branch (for example always diamond, or always wood), or carry the material system over."},
    "inkling": {"name": "Inkling's ink",
                "what": "Inkling has an ink tank. Her specials and smash attacks spend ink, and her hits ink opponents, who then take extra damage.",
                "porting": "Moves that check her ink play their out-of-ink versions, except where the dump nests that version inside the ink check: her forward smash, down smash and rapid jab lose their hits for now (her up smash and forward throw come over). Nothing is spent and nothing refills.",
                "fix": "Treat the tank as always full, or carry the tank (and its refill on shield) over."},
    "reflet": {"name": "Robin's tomes and Levin Sword",
               "what": "Robin's specials draw on tomes with limited uses, and the smash attacks and aerials use the Levin Sword until "
                       "its uses run out, then the weaker bronze sword.",
               "porting": "The moves play their bronze-sword versions (the Levin Sword's uses read as none left); every hitbox of those comes over.",
               "fix": "Choose Levin or bronze for every move, or carry the uses and the recharge over."},
    "jack": {"name": "Joker's Rebellion Gauge and Arsene",
             "what": "Joker's gauge fills as he takes damage. When it fills, or his counter succeeds, Arsene appears for a while and "
                     "his specials change and hit harder.",
             "porting": "No gauge fills on another body, so Arsene never appears: his normals play their Arsene-less versions (all but two hitboxes of those come over), and specials theirs.",
             "fix": "Carry the gauge over, or offer an always-Arsene version."},
    "brave": {"name": "Hero's MP and command menu",
              "what": "Hero's specials cost MP, his down special opens a menu of random spells, and his side smash can land a critical hit.",
              "porting": "No MP on another body: spells that check it may never cast, or never run out. The menu is out of reach.",
              "fix": "Infinite MP, or carry the MP bar over. The menu itself needs Hero's own code."},
    "littlemac": {"name": "Little Mac's KO Meter",
                  "what": "Little Mac's meter fills as he deals and takes damage; full, his neutral special becomes the KO Uppercut.",
                  "porting": "His neutral special doesn't come over: it compares the meter with its limit, and only his own code sets "
                             "the limit, so on another body it reads 0 and every punch would be a KO Uppercut (found 10-22; refused "
                             "since). His other specials come over.",
                  "fix": "Answer the limit with his own value; then the meter: full at each stock, or carried over."},
    "dolly": {"name": "Terry's GO and command inputs",
              "what": "At 100% or more, GO! lets Terry use Buster Wolf and Power Geyser. His specials also come out stronger from "
                      "fighting-game inputs (quarter circles, charge motions), and he always faces his opponent one on one.",
              "porting": "With \"Fighting-game inputs\" on (experimental), Rising Tackle's charge input and the 623 Power Dunk come "
                         "over; Burn Knuckle's and Crack Shoot's inputs don't (his side special isn't mapped yet), and there's no GO.",
              "fix": "Map his side special; carry the GO meter for his supers."},
    "ryu": {"name": "Ryu's command inputs", "what": "Ryu's specials and some attacks come out stronger from fighting-game inputs, and he faces his opponent one on one.",
            "porting": "With \"Fighting-game inputs\" on (experimental), the input Hadoken, Shakunetsu, Shoryuken and ground Tatsumaki "
                       "come over; the air Tatsumaki input and his command attacks don't, and he doesn't turn to face the opponent.",
            "fix": "Test on the console (Command Test); then the air Tatsumaki and the command attacks."},
    "ken": {"name": "Ken's command inputs", "what": "As Ryu: input versions of specials and attacks, and facing the opponent.",
            "porting": "As Ryu, with \"Fighting-game inputs\" on: his input specials come over, his command kicks don't.",
            "fix": "As Ryu."},
    "demon": {"name": "Kazuya's command attacks and Rage",
              "what": "Kazuya has dozens of fighting-game command attacks (Electric Wind God Fist, Spinning Demon...) and Rage at high damage, "
                      "which powers his Rage Drive.",
              "porting": "Electric Wind God Fist, Wind God Fist and Dragon Uppercut have slots of their own now (Command attacks), with "
                         "his inputs copied from his own checker, but they don't come over yet: the three share a status that can go "
                         "to his crouch dash, and that to his command grab, which isn't supported. No Rage.",
              "fix": "Send the crouch-dash exit to a plain status instead (it changes the move), or carry grabs over."},
    "cloud": {"name": "Cloud's Limit gauge", "what": "Cloud's gauge fills as he fights; full, his next special is a stronger Limit Break.",
              "porting": "No gauge on another body: specials play their normal versions only.", "fix": "Carry the gauge over."},
    "shulk": {"name": "Shulk's Monado Arts", "what": "Shulk's neutral special switches his stats between five Arts (speed, jump, shield, buster, smash).",
              "porting": "The Arts change his stats through his own code: the move would cycle nothing.", "fix": "Carry the Arts' stat multipliers over."},
    "kirby": {"name": "Kirby's Copy Ability", "what": "Kirby's neutral special swallows a fighter and copies their neutral special.",
              "porting": "The copy statuses are Kirby's own: the move can't come over.", "fix": "None planned."},
    "pfushigisou": {"name": "Pokemon Trainer's switch", "what": "The down special switches to the next Pokemon.", "porting": "Can't come over.", "fix": "None planned."},
    "pzenigame": {"name": "Pokemon Trainer's switch", "what": "The down special switches to the next Pokemon.", "porting": "Can't come over.", "fix": "None planned."},
    "plizardon": {"name": "Pokemon Trainer's switch", "what": "The down special switches to the next Pokemon.", "porting": "Can't come over.", "fix": "None planned."},
    "eflame": {"name": "Pyra and Mythra's switch", "what": "The down special switches between Pyra and Mythra.", "porting": "Can't come over.", "fix": "None planned."},
    "elight": {"name": "Pyra and Mythra's switch", "what": "The down special switches between Pyra and Mythra.", "porting": "Can't come over.", "fix": "None planned."},
    "pikmin": {"name": "Olimar's Pikmin", "what": "Olimar's smash attacks, aerials and grabs are done by the Pikmin following him.",
               "porting": "No Pikmin on another body: those moves animate and hit nothing.", "fix": "None planned yet."},
    "rosetta": {"name": "Rosalina's Luma", "what": "Luma fights beside Rosalina and copies her attacks.",
                "porting": "Only Rosalina's own half of each move comes over: Luma's hits are lost.", "fix": "None planned yet."},
    "popo": {"name": "The Ice Climbers' Nana", "what": "Nana follows Popo and repeats every move.",
             "porting": "Only Popo's half comes over.", "fix": "None needed: the move works, with one climber's damage."},
    "tantan": {"name": "Min Min's ARMS", "what": "Min Min's tilts, smash attacks and aerials punch with her extending ARMS, which are objects.",
               "porting": "The ARMS come over only as cloned objects; where they can't be, those moves hit nothing.", "fix": "Clone the ARMS (projectile files and checks)."},
    "wario": {"name": "Wario's Waft", "what": "Wario's down special charges over time; the longer he waits, the stronger it is.",
              "porting": "The charge timer is Wario's: the waft stays at its weakest.", "fix": "Carry the timer over."},
    "bayonetta": {"name": "Bayonetta's Bullet Arts and Witch Time",
                  "what": "Holding the attack button after many of her moves fires her guns; her dodge-counter slows opponents down.",
                  "porting": "Bullet Arts are her own code: the moves come over without the bullets.", "fix": "None planned yet."},
    "edge": {"name": "Sephiroth's wing", "what": "Behind on stocks, Sephiroth grows his wing and gets stronger and faster.",
             "porting": "No wing on another body.", "fix": "None needed for the moves themselves."},
    "lucario": {"name": "Lucario's Aura", "what": "Lucario hits harder the more damage he has taken.",
                "porting": "Moves deal Lucario's base damage, with no aura scaling.", "fix": "Optional: scale damage by the user's own percent."},
    "buddy": {"name": "Banjo's Wonderwing feathers", "what": "Banjo's side special has five uses per stock.",
              "porting": "Without the count it may be usable without limit.", "fix": "Carry the count over."},
    "robot": {"name": "R.O.B.'s fuel", "what": "R.O.B.'s up special burns fuel that refills on the ground.",
              "porting": "Without the fuel gauge the hover lasts its full length every time.", "fix": "Carry the gauge over."},
    "gamewatch": {"name": "Mr. Game & Watch's bucket and Judge", "what": "The bucket fills from projectiles; Judge rolls a random number.",
                  "porting": "The bucket can't fill on another body; Judge needs his own code.", "fix": "None planned yet."},
    "pacman": {"name": "Pac-Man's Bonus Fruit and hydrant", "what": "The neutral special cycles through fruit; the hydrant is an object.",
               "porting": "Fruit cycling is his own code.", "fix": "None planned yet."},
    "murabito": {"name": "Villager's Pocket", "what": "Villager pockets and reuses projectiles and items.", "porting": "The pocket keeps what it catches in Villager's own state.", "fix": "None planned yet."},
    "shizue": {"name": "Isabelle's Pocket", "what": "As Villager's.", "porting": "As Villager's.", "fix": "None planned yet."},
    "packun": {"name": "Piranha Plant's Ptooie", "what": "The spiked ball is an object whose code reads Piranha Plant's own data.",
               "porting": "Its ball crashes on another body, so it is never cloned.", "fix": "None planned yet."},
}


def load():
    try:
        return json.load(open(OUT, encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def summary():
    """{fighter: {system: {...}, moves: {slot: [{script, boxes, kept, reads}]}}} for the GUI."""
    found = load()
    out = {}
    for f in set(found) | set(SYSTEMS):
        moves = found.get(f, {})
        if moves or f in SYSTEMS:
            out[f] = {"system": SYSTEMS.get(f), "moves": moves}
    return out


REPORT = os.path.join(ROOT, "mod-builder", "TROUBLE-MOVES.md")

# The questions only the user can answer: what the builder should do with each kind of move.
DECISIONS = [
    ("Steve's tool moves", "Their hitboxes depend on the tool's material, which only Steve mines and crafts.",
     ["Always one material (wood, stone, iron, gold or diamond: which?). The dumps compare the material through a helper "
      "the dump prints as an address; its meaning (equality) needs one check before the builder folds it.",
      "Leave them out of the move list on other bodies.",
      "Carry mining and crafting over (large)."]),
    ("Min Min's ARMS moves", "Most of her attacks branch on which ARM is equipped (her punch kind).",
     ["Always one ARM (Spring, Megawatt, Ramram, Dragon: which?), folded like Steve's material.",
      "Leave them out."]),
    ("Robin's Levin Sword", "Smash attacks and aerials use the Levin Sword until its uses run out, then the bronze sword.",
     ["Always the Levin Sword.", "Always bronze.", "Carry the uses and recharge over."]),
    ("Inkling's ink", "Specials and smash attacks spend ink; hits ink opponents.",
     ["Treat the tank as always full.", "Carry the tank and its refill over.", "Leave ink moves out."]),
    ("Joker's Arsene", "Arsene comes with a gauge only Joker fills.",
     ["Never Arsene (today).", "Always Arsene.", "Carry the gauge over."]),
    ("Hero's MP and menu", "Spells cost MP; the menu is random.",
     ["Infinite MP.", "Carry MP over.", "Leave Hero's specials out."]),
    ("Little Mac's KO Uppercut", "His neutral special is refused for now: on another body the meter's limit reads 0, which made "
     "every neutral special a KO Uppercut. Once the limit has his own value, the meter still has to fill.",
     ["Never: the plain neutral special only.", "Full at the start of each stock.", "Carry the meter over."]),
    ("Terry, Ryu, Ken: command inputs", "Built on 10-22 as \"Fighting-game inputs\" under Advanced move options, OFF by default: "
     "the character turns on FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND and installs a checker at global_table[0x3C] "
     "copied branch for branch from the source's own (needs.COMMANDS), for the specials it ports. Not on a body with its own "
     "inputs (Terry, Ryu, Ken, Kazuya). Command Test (c24) is the console test.",
     ["Keep it off by default until Command Test passes.", "Turn it on by default now.", "Leave it out of the app."]),
    ("Kazuya's command attacks (Electric Wind God Fist and dozens more)", "Built on 10-22: a Command attacks group with Electric "
     "Wind God Fist, Wind God Fist and Dragon Uppercut, entered by his own checker's branches (623 strict, 623, 623 held). All "
     "three are refused for now: their shared status can go to his crouch dash, which leads into his command grab. Nobody on the "
     "modding Discord has tried his flags on another fighter; one console test would settle whether they fire.",
     ["Leave them refused until grabs come over.", "Send the crouch-dash exit to Wait (the move loses its crouch-dash cancel).",
      "Drop the command attacks group."]),
    ("Cloud's Limit, Shulk's Arts, Wario's Waft, R.O.B.'s fuel, Banjo's feathers",
     "Each is a gauge or count only its fighter keeps.",
     ["Normal versions only (today).", "Carry each one over, one at a time (say which matter most)."]),
    ("Kirby's copy, Pokemon Trainer's and Pyra/Mythra's switches", "They turn into another fighter.",
     ["Never (today): keep them out of the move list on other bodies?"]),
    ("Olimar's Pikmin moves and Rosalina's Luma moves", "Half of each move (or all of Olimar's) is a companion that doesn't exist on another body.",
     ["Allow them with the warning (today).", "Hide them from the move list."]),
    ("Items as projectiles (Link's bombs, Diddy's banana, Simon's holy water and others)",
     "A fighter's own item needs its owner in the match: modders report have_item of Young Link's bomb crashing at once on Link "
     "without Young Link. The item route is built but switched off.",
     ["Keep them refused (today).", "Load the owner's files for the match some other way (a hidden fighter or CPU, as modders do), "
      "then switch the route on.", "Try Item Test on the console anyway, to confirm."]),
    ("Projectiles that make projectiles (Pikachu's thunder, Din's Fire, F.L.U.D.D., Nikita, Duck Hunt's gunmen, Final Cutter)",
     "Smashline can only clone a weapon for a fighter, not a weapon's own weapons.",
     ["Keep them refused.", "Extend the cloning to a weapon's children (a smashline change)."]),
    ("Moves that only partly come over", "Some hitboxes are lost (see the tables above).",
     ["Allow them with the warning (today).", "Hide them from the move list."]),
    ("Projectiles from DLC fighters, and bodies with many articles", "Modders report most DLC fighters' projectiles crash when "
     "cloned, and so do bodies with ten or more articles of their own, Snake and Kirby: the builder refuses those now.",
     ["Keep refusing them.", "Allow them, marked as risky, one at a time with a console test."]),
    ("Villager and Isabelle pocketing a cloned projectile", "Modders report a crash when a pocketed clone is thrown back: the "
     "clone shares the original weapon's id.", ["Mark every clone unpocketable (to build).", "Leave it."]),
    ("How each move's own effects come over", "The builder transplants them (one archive under the body's effect folder). "
     "Modders report transplanted effects showing on some colours and not others, and recommend merging the emitters into "
     "the body's own effect file instead (joobert's EffectLibrary v1.10).", ["Keep the transplant (proven on Test Fox's first colour).",
      "Switch to merging into the body's file."]),
    ("New fighters start with every option on", "Specials, clashing specials, projectiles and each move's own effects.",
     ["Keep that.", "Start with only what's proven on a console."]),
    ("The roster owner in a shared mod", "Make mod includes Rat of Doom's plugin, which also adds Rat of Doom's and George's rows.",
     ["Fine for your own card.", "Build a stand-alone roster plugin for mods you share with others."]),
]
SLOT_LABEL = {}


def label(slot):
    if not SLOT_LABEL:
        import catalog
        SLOT_LABEL.update({sid: lab for sid, lab, _g, _k in catalog.SLOTS})
    return SLOT_LABEL.get(slot, slot)


def lost_slots(moves, system_off=True):
    """{slot: (hitboxes lost, hitboxes to have, gone entirely)} of a fighter's scan rows. With
    system_off, measured against the move as its fighter plays it with its system off (the
    system-only versions, Arsene's or the ink's, don't count as lost: nothing on another body
    turns them on); else against every hitbox in the game's script."""
    out = {}
    for slot, rows in moves.items():
        # A system-off version with no hitboxes at all, where the script has some, is the dump's
        # nesting, not a move: Inkling's forward smash prints its out-of-ink branch inside the ink
        # check, so folding the check kills both. Counted against the whole script then.
        boxes = sum((r.get("boxes_off") or r["boxes"] if system_off else r["boxes"]) or 0 for r in rows)
        kept = sum(r["kept"] or 0 for r in rows)
        gone = any(r["script"] is None for r in rows)
        if boxes - kept > 0 or gone:
            out[slot] = (boxes - kept if not gone else boxes, boxes, gone)
    return out


def report(blocked=None):
    """mod-builder/TROUBLE-MOVES.md: every move that leans on its own fighter, measured, and the
    decisions they need. `blocked`: {(fighter, slot): plain reason} for specials (server.fits)."""
    import gamedb as g
    names = {f["id"]: f["name"] for f in g.load()["fighters"]}
    found = load()
    lines = ["# Moves that depend on their own fighter", "",
             "Generated by `mod-builder/app/trouble.py` from a scan: each fighter's moves generated onto another body "
             "(Mario's), each game script's hitboxes counted in the game's script and in what the generator wrote. "
             "A move whose hitboxes sit inside a branch on its fighter's own state (Steve's tool material, Inkling's ink) "
             "loses them on any other body, because nothing there sets that state.", ""]
    total = sum(len(lost_slots(m)) for m in found.values())
    lines += ["%d non-special moves lose some or all of their hitboxes on another body, across %d fighters." % (
        total, sum(1 for m in found.values() if lost_slots(m))), ""]
    lines += ["## The systems", ""]
    for f in sorted(SYSTEMS, key=lambda x: names.get(x, x)):
        s = SYSTEMS[f]
        lost = lost_slots(found.get(f, {}))
        lines += ["### %s" % s["name"], "", "- **What it is:** %s" % s["what"], "- **Porting a move today:** %s" % s["porting"],
                  "- **The way out:** %s" % s["fix"]]
        if lost:
            lines.append("- **Measured:** %s." % "; ".join("%s %s" % (label(sl), "doesn't come over" if gone else "loses %d of %d hitboxes" % (n, b))
                                                       for sl, (n, b, gone) in sorted(lost.items(), key=lambda kv: -kv[1][0])))
        lines.append("")
    # Sora's moves are lost whole for another reason: his animations were never extracted here.
    unextracted = {f for f, moves in g.load()["moves"].items() if moves and not any((m or {}).get("anim_local") for m in moves.values())}
    if unextracted & set(found):
        lines += ["## Fighters whose animations aren't on this computer", "",
                  "%s: none of their moves can be ported until their animation files are extracted from the game "
                  "(DLC fighters the extraction missed). The builder keeps the body's own moves there and says so." % ", ".join(
                      names.get(f, f) for f in sorted(unextracted & set(found))), ""]
    others = {f: lost_slots(m) for f, m in found.items() if f not in SYSTEMS and f not in unextracted and lost_slots(m)}
    if others:
        lines += ["## Other moves that lose hitboxes", "",
                  "Fighters with no fighter-wide system, whose moves still branch on their own state somewhere.", ""]
        for f, lost in sorted(others.items(), key=lambda kv: names.get(kv[0], kv[0])):
            reads = sorted({r for rows in found[f].values() for row in rows for r in row["reads"]})
            lines.append("- **%s:** %s.%s" % (names.get(f, f), "; ".join("%s %s" % (label(sl), "doesn't come over" if gone else "loses %d of %d" % (n, b))
                                                                         for sl, (n, b, gone) in sorted(lost.items())),
                                              (" Reads " + ", ".join(x.split("_INSTANCE_WORK_ID_")[-1].lower() for x in reads[:6]) + ".") if reads else ""))
        lines.append("")
    if blocked:
        lines += ["## Specials that can't come over to Fox", "", "From the move browser's verdicts for Fox's body.", ""]
        by = {}
        for (f, slot), why in blocked.items():
            if f in ("koopag", "nana", "miienemyf", "miienemyg", "miienemys"):
                continue  # not playable
            by.setdefault(why, []).append("%s's %s" % (names.get(f, f), label(slot).lower()))
        for why, who in sorted(by.items(), key=lambda kv: -len(kv[1])):
            lines.append("- **%s** (%d): %s." % (why, len(who), ", ".join(sorted(who))))
        lines.append("")
    lines += ["## Decisions for you", ""]
    for i, (what, why, options) in enumerate(DECISIONS, 1):
        lines += ["%d. **%s.** %s" % (i, what, why)] + ["   - %s" % o for o in options]
    lines.append("")
    open(REPORT, "w", encoding="utf-8").write("\n".join(lines))
    return REPORT


if __name__ == "__main__":
    if sys.argv[1:] == ["scan"]:
        scan()
    elif sys.argv[1:] == ["rescan"]:
        rescan()
    for f, s in sorted(summary().items()):
        lost = {slot: rows for slot, rows in s["moves"].items() if any(r["kept"] < (r["boxes"] or 0) or r["script"] is None for r in rows)}
        if lost or s["system"]:
            print("%-12s %-40s %d slot(s) lose hitboxes: %s" % (f, (s["system"] or {}).get("name", ""), len(lost), ", ".join(sorted(lost))[:120]))
