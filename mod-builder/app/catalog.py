"""The builder's fixed vocabulary: fighters by their internal names, the movelist slots, and the
fighter_param field groups. Everything here is a NAME for something the game database measures;
no frame data or param value is authored in this file.
"""

# Internal fighter name -> (display name, series). The internal name is the game's own folder name
# (fighter/<name>/), which is what every other part of the pipeline keys on.
FIGHTERS = {
    "mario": ("Mario", "Super Mario"), "donkey": ("Donkey Kong", "Donkey Kong"),
    "link": ("Link", "Zelda"), "samus": ("Samus", "Metroid"), "samusd": ("Dark Samus", "Metroid"),
    "yoshi": ("Yoshi", "Yoshi"), "kirby": ("Kirby", "Kirby"), "fox": ("Fox", "Star Fox"),
    "pikachu": ("Pikachu", "Pokémon"), "luigi": ("Luigi", "Super Mario"), "ness": ("Ness", "EarthBound"),
    "captain": ("Captain Falcon", "F-Zero"), "purin": ("Jigglypuff", "Pokémon"),
    "peach": ("Peach", "Super Mario"), "daisy": ("Daisy", "Super Mario"), "koopa": ("Bowser", "Super Mario"),
    "popo": ("Ice Climbers (Popo)", "Ice Climber"), "nana": ("Ice Climbers (Nana)", "Ice Climber"),
    "sheik": ("Sheik", "Zelda"), "zelda": ("Zelda", "Zelda"), "mariod": ("Dr. Mario", "Super Mario"),
    "pichu": ("Pichu", "Pokémon"), "falco": ("Falco", "Star Fox"), "marth": ("Marth", "Fire Emblem"),
    "lucina": ("Lucina", "Fire Emblem"), "younglink": ("Young Link", "Zelda"),
    "ganon": ("Ganondorf", "Zelda"), "mewtwo": ("Mewtwo", "Pokémon"), "roy": ("Roy", "Fire Emblem"),
    "chrom": ("Chrom", "Fire Emblem"), "gamewatch": ("Mr. Game & Watch", "Game & Watch"),
    "metaknight": ("Meta Knight", "Kirby"), "pit": ("Pit", "Kid Icarus"), "pitb": ("Dark Pit", "Kid Icarus"),
    "szerosuit": ("Zero Suit Samus", "Metroid"), "wario": ("Wario", "Wario"), "snake": ("Snake", "Metal Gear"),
    "ike": ("Ike", "Fire Emblem"), "ptrainer": ("Pokémon Trainer", "Pokémon"),
    "pzenigame": ("Squirtle", "Pokémon"), "pfushigisou": ("Ivysaur", "Pokémon"),
    "plizardon": ("Charizard", "Pokémon"), "diddy": ("Diddy Kong", "Donkey Kong"),
    "lucas": ("Lucas", "EarthBound"), "sonic": ("Sonic", "Sonic"), "dedede": ("King Dedede", "Kirby"),
    "pikmin": ("Olimar", "Pikmin"), "lucario": ("Lucario", "Pokémon"), "robot": ("R.O.B.", "R.O.B."),
    "toonlink": ("Toon Link", "Zelda"), "wolf": ("Wolf", "Star Fox"), "murabito": ("Villager", "Animal Crossing"),
    "rockman": ("Mega Man", "Mega Man"), "wiifit": ("Wii Fit Trainer", "Wii Fit"),
    "rosetta": ("Rosalina & Luma", "Super Mario"), "littlemac": ("Little Mac", "Punch-Out!!"),
    "gekkouga": ("Greninja", "Pokémon"), "miifighter": ("Mii Brawler", "Mii"),
    "miiswordsman": ("Mii Swordfighter", "Mii"), "miigunner": ("Mii Gunner", "Mii"),
    "palutena": ("Palutena", "Kid Icarus"), "pacman": ("Pac-Man", "Pac-Man"), "reflet": ("Robin", "Fire Emblem"),
    "shulk": ("Shulk", "Xenoblade"), "koopajr": ("Bowser Jr.", "Super Mario"), "duckhunt": ("Duck Hunt", "Duck Hunt"),
    "ryu": ("Ryu", "Street Fighter"), "ken": ("Ken", "Street Fighter"), "cloud": ("Cloud", "Final Fantasy"),
    "kamui": ("Corrin", "Fire Emblem"), "bayonetta": ("Bayonetta", "Bayonetta"), "inkling": ("Inkling", "Splatoon"),
    "ridley": ("Ridley", "Metroid"), "simon": ("Simon", "Castlevania"), "richter": ("Richter", "Castlevania"),
    "krool": ("King K. Rool", "Donkey Kong"), "shizue": ("Isabelle", "Animal Crossing"),
    "gaogaen": ("Incineroar", "Pokémon"), "packun": ("Piranha Plant", "Super Mario"), "jack": ("Joker", "Persona"),
    "brave": ("Hero", "Dragon Quest"), "buddy": ("Banjo & Kazooie", "Banjo-Kazooie"), "dolly": ("Terry", "Fatal Fury"),
    "master": ("Byleth", "Fire Emblem"), "tantan": ("Min Min", "ARMS"), "pickel": ("Steve", "Minecraft"),
    "edge": ("Sephiroth", "Final Fantasy"), "eflame": ("Pyra", "Xenoblade"), "elight": ("Mythra", "Xenoblade"),
    "demon": ("Kazuya", "Tekken"), "trail": ("Sora", "Kingdom Hearts"), "koopag": ("Giga Bowser", "Super Mario"),
}

# PLAN decision 8, "declared support tiers": a fighter's tier differs by role.
REFUSED_HOST = {
    "miifighter": "the Mii Fighters have no model/body costumes to add a slot to",
    "miiswordsman": "the Mii Fighters have no model/body costumes to add a slot to",
    "miigunner": "the Mii Fighters have no model/body costumes to add a slot to",
    "ptrainer": "Pokémon Trainer is an article of a pseudo-kind, not a fighter body",
    "element": "Pyra/Mythra's shared pseudo-kind has no body of its own",
}
CAVEAT_HOST = {
    "kirby": "Kirby's copy abilities read other fighters' data; ported specials can collide with copies",
    "pzenigame": "a Pokémon Trainer body: switching swaps fighters mid-match",
    "pfushigisou": "a Pokémon Trainer body: switching swaps fighters mid-match",
    "plizardon": "a Pokémon Trainer body: switching swaps fighters mid-match",
    "eflame": "an Aegis body: switching swaps fighters mid-match",
    "elight": "an Aegis body: switching swaps fighters mid-match",
    "popo": "the Ice Climbers are two fighters; Nana runs her own copy of every script",
    "nana": "the Ice Climbers are two fighters; Nana runs her own copy of every script",
    "koopag": "Giga Bowser is not selectable on the roster",
    # A CPU plays the body's own habits, whatever moves it has (the SSBU modding Discord: on an Olimar
    # body, CPUs wait forever for Pikmin; discord-research-2026-10-22.md, "Most useful" 12).
    "pikmin": "CPUs playing it wait for Pikmin it may no longer have: fine for players, odd against the computer",
    "rosetta": "CPUs playing it act for a Luma it may no longer have: fine for players, odd against the computer",
}
# No fighter is refused as a SOURCE any more. The Mii fighters were, on the grounds that "a Mii's
# moveset is built per Mii" -- true of their specials, which the move index does not even list, and
# not of their 28 normals each, which are fixed sets like anyone's (Mii Gunner's forward air is the
# same move on every Mii). Their normals port like any other fighter's.
REFUSED_SOURCE = set()

# The movelist. Each slot: (id, label, group, the HOST motion kinds it occupies, the source ACMD
# scripts that define it, the source motion kinds whose animation it plays).
# The motion kinds and script names are the game's own; a slot's scripts are game/effect/sound/
# expression with the same suffix.
SLOT_GROUPS = ["Jabs & tilts", "Smash attacks", "Aerials", "Grab & throws", "Specials", "Command attacks", "Defensive", "Taunts"]

SLOTS = [
    ("jab1", "Jab 1", "Jabs & tilts", ["attack_11"]),
    ("jab2", "Jab 2", "Jabs & tilts", ["attack_12"]),
    ("jab3", "Jab 3", "Jabs & tilts", ["attack_13"]),
    ("rapid", "Rapid jab", "Jabs & tilts", ["attack_100_start", "attack_100", "attack_100_end"]),
    ("dash", "Dash attack", "Jabs & tilts", ["attack_dash"]),
    ("ftilt", "Forward tilt", "Jabs & tilts", ["attack_s3_s", "attack_s3_hi", "attack_s3_lw"]),
    ("utilt", "Up tilt", "Jabs & tilts", ["attack_hi3"]),
    ("dtilt", "Down tilt", "Jabs & tilts", ["attack_lw3"]),
    ("fsmash", "Forward smash", "Smash attacks", ["attack_s4_s", "attack_s4_hi", "attack_s4_lw", "attack_s4_hold"]),
    ("usmash", "Up smash", "Smash attacks", ["attack_hi4", "attack_hi4_hold"]),
    ("dsmash", "Down smash", "Smash attacks", ["attack_lw4", "attack_lw4_hold"]),
    ("nair", "Neutral air", "Aerials", ["attack_air_n", "landing_air_n"]),
    ("fair", "Forward air", "Aerials", ["attack_air_f", "landing_air_f"]),
    ("bair", "Back air", "Aerials", ["attack_air_b", "landing_air_b"]),
    ("uair", "Up air", "Aerials", ["attack_air_hi", "landing_air_hi"]),
    ("dair", "Down air", "Aerials", ["attack_air_lw", "landing_air_lw"]),
    ("grab", "Grab", "Grab & throws", ["catch", "catch_dash", "catch_turn", "catch_pull", "catch_wait", "catch_cut"]),
    ("pummel", "Pummel", "Grab & throws", ["catch_attack"]),
    ("fthrow", "Forward throw", "Grab & throws", ["throw_f"]),
    ("bthrow", "Back throw", "Grab & throws", ["throw_b"]),
    ("uthrow", "Up throw", "Grab & throws", ["throw_hi"]),
    ("dthrow", "Down throw", "Grab & throws", ["throw_lw"]),
    ("neutralb", "Neutral special", "Specials", ["special_n", "special_air_n"]),
    ("sideb", "Side special", "Specials", ["special_s", "special_air_s"]),
    ("upb", "Up special", "Specials", ["special_hi", "special_air_hi"]),
    ("downb", "Down special", "Specials", ["special_lw", "special_air_lw"]),
    ("getup_u", "Getup attack (face up)", "Defensive", ["down_attack_u"]),
    ("getup_d", "Getup attack (face down)", "Defensive", ["down_attack_d"]),
    ("trip", "Trip attack", "Defensive", ["slip_attack"]),
    ("ledge", "Ledge attack", "Defensive", ["cliff_attack_quick"]),
    ("taunt_up", "Up taunt", "Taunts", ["appeal_hi_r", "appeal_hi_l"]),
    ("taunt_side", "Side taunt", "Taunts", ["appeal_s_r", "appeal_s_l"]),
    ("taunt_down", "Down taunt", "Taunts", ["appeal_lw_r", "appeal_lw_l"]),
]
# MOVES ENTERED BY A STICK MOTION THAT HAVE NO SLOT OF THEIR OWN: Kazuya's 623 family, from his
# command checker (lua2cpp_demon +0xda80, needs.COMMANDS). Each is one of its source's status
# machines (gamedb.MACHINE_DIRS), and on another body a NEW move added beside that body's own:
# nothing of the host's is replaced, and its motion is synthesised (generate, "new motions").
COMMAND_SLOTS = [
    ("cmd_ewgf", "Electric Wind God Fist", "Command attacks", ["attack_step_2f"]),
    ("cmd_wgf", "Wind God Fist", "Command attacks", ["attack_step_2"]),
    ("cmd_dragon_uppercut", "Dragon Uppercut", "Command attacks", ["attack_step_2l"]),
]
SLOTS += COMMAND_SLOTS
SLOT_BY_ID = {s[0]: s for s in SLOTS}

# Families a special slot owns: every motion whose kind starts with one of these belongs to it
# (special_n_start, special_air_n_loop ...). Normals are exact kinds only.
SPECIAL_PREFIX = {
    "neutralb": ("special_n", "special_air_n"),
    "sideb": ("special_s", "special_air_s"),
    "upb": ("special_hi", "special_air_hi"),
    "downb": ("special_lw", "special_air_lw"),
}

# fighter_param fields, grouped for the stats editor. A field not named here lands in "Other".
# COUPLED groups move together (PLAN, "Attributes and stats"): jump_y is an initial velocity, so it
# only produces a fighter's jump height at that fighter's gravity.
STAT_GROUPS = [
    ("Weight & size", ["weight", "scale", "shield_radius", "jab_hitstop_rate"], None),
    ("Walk", ["walk_accel_mul", "walk_accel_add", "walk_speed_max", "walk_slow_speed_mul",
              "walk_middle_ratio", "walk_fast_ratio"], None),
    ("Dash & run", ["dash_speed", "run_accel_mul", "run_accel_add", "run_speed_max", "ground_brake",
                    "dash_frame", "turn_dash_frame", "run_turn_frame"], None),
    ("Jumps", ["jump_squat_frame", "jump_speed_x", "jump_speed_x_mul", "jump_speed_x_max",
               "jump_aerial_speed_x_mul", "jump_initial_y", "jump_y", "mini_jump_y", "jump_aerial_y",
               "jump_count_max"], "jumps"),
    ("Air movement", ["air_accel_x_mul", "air_accel_x_add", "air_speed_x_stable", "air_brake_x",
                      "air_accel_y", "air_speed_y_stable", "dive_speed_y", "air_brake_y"], "jumps"),
    ("Landing lag", ["landing_attack_air_frame_n", "landing_attack_air_frame_f", "landing_attack_air_frame_b",
                     "landing_attack_air_frame_hi", "landing_attack_air_frame_lw", "landing_frame",
                     "landing_frame_light"], None),
    ("Jab combo", ["attack_combo_max", "combo_attack_12_end", "combo_attack_13_end", "attack100_type",
                   "attack_100_enable_cnt", "attack_100_rebound_count", "attack_combo_type"], "combo"),
    ("Shield & guard", ["shield_size", "shield_break_y", "guard_off_cancel_frame", "shield_strength_mul"], None),
    ("Smash charge", ["attack_4_hold_scale", "attack_4_hold_frame"], None),
]
# fighter_param_motion fields, grouped by the prefix the game names them with. The longest prefix
# wins, so the directional air dodge is not filed under the neutral one.
MOTION_GROUPS = [
    ("Spot dodge", "escape_n_"),
    ("Forward roll", "escape_f_"),
    ("Back roll", "escape_b_"),
    ("Directional air dodge", "escape_air_slide_"),
    ("Air dodge", "escape_air_"),
    ("Other dodges", "escape_"),
]

COUPLED = {
    "jumps": "Jump heights are initial velocities: they only give a fighter's jump at that fighter's "
             "gravity (air_accel_y). Copy the whole group from one fighter, or check the heights in game.",
    "combo": "The jab combo window is read by native ComboModule: these must agree with the jab "
             "scripts you picked, or the combo will drop or loop.",
}
