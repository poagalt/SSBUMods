# Fighter callback tables and fighter-specific kinetic types (13.0.5 main)

Notes from 2026-10-22. The aim was to port the parts of a move that its own fighter's engine code
drives: Marth's Counter, Mega Man's Rush Coil, Meta Knight's Dimensional Cape. All addresses are
offsets into 13.0.5 main.

## The callback tables

Each fighter kind has a table of callbacks that shared Fighter code calls. The pointer is at
fighter+0xf700, and slot k is at table + 8k (Rat of Doom, `pikachu-moveset/plugin/src/specializer.rs`).
A slot a fighter does not override holds the default stub at **0x68d6e0 + 0x10·k**. That gives the
tables away in main's data references: an array where most entries are those stubs.

- **82 tables**, found by that test over the code index's DATA references
  (scratchpad `spec_tables.json`). Each has about 146 slots and 7 to 53 overrides.
- **Order:** the tables run alphabetically by internal name, with gaps for fighters that share or
  lack a table. Echo fighters have their own copies of the handlers, not shared entries.
- **Identified so far:**

  | fighter | table | how |
  |---|---|---|
  | Fox | 0x4fb77a8 | his entries sit beside FighterSpecializer_Fox (0xa692f0) |
  | Meta Knight | 0x4fec320 | beside FighterSpecializer_Metaknight (0xd14a60) |
  | Mega Man | 0x502cff8 | beside FighterSpecializer_Rockman::set_leafshield (0x1084400) |
  | Piranha Plant | 0x50002c8 | slot 28 = 0xe0c850, Rat of Doom's search-hit handler |
  | Marth (or Lucina, who uses Marth's constants) | 0x4fd7dd8 | slot 38 names `SPECIAL_LW_HIT` and the counter flags |

- **Slots seen:**
  - 23: a per-status handler. Mega Man's computes a position from his compiled params for
    `SPECIAL_HI` and writes two status floats.
  - 28: search hit (Piranha Plant).
  - 36: attack hit. 43: status change. 59: motion change. 68: damage (all from Rat of Doom).
  - **38: event handler.** It switches on hashed event names (none of them are in the lookup
    index). It is called from 0x6204c0.

## Marth's Counter

- Marth's slot 38 (0xc2a490, 14.9 KB) has a branch for event 0x27b8857ef6. When
  `SPECIAL_LW_FLAG_SHIELD_HIT` (0x2100000f) is set, that branch:
  - sends effect and sound requests through the accessor's +0xd0 module;
  - sets `APPLY_POWERUP_MOTION_RATE` (0x21000010) and `IS_ATTACK_ENEMY` (0x21000012).
- Its end compares the status pair 0x1e0/0x1e6/0x1e7.
- **Still to find:** what sets `SHIELD_HIT` when the counter is struck, and what then enters
  `SPECIAL_LW_HIT`. Check the shield or damage path (slot 68 or another event) before porting.
- **The port's shape:** hook the slot-38 call in 0x6204c0, as Rat of Doom hooks slot 68 at
  0x633f3c. For a builder character in the source's counter status, run a whole transcription of
  the branch. Rat of Doom already hooks slot 68, so the plugins must not fight over a call site.

## Fighter-specific kinetic types

- Kinetic types from 99 up (`FIGHTER_KINETIC_TYPE_<F>_START`) are per fighter. Fox has none.
  Mega Man's are 100 and 101; Meta Knight's are 100 to 108.
- 44 specials that otherwise read as self-contained use one. They are refused now
  (`needs.analyse`, `own_kinetics`).
- **Where they are set up is not found yet:**
  - It is not a callback-table slot. None of Mega Man's or Meta Knight's overrides tests those
    numbers.
  - It is not a plain `switch` in main either.
  - The lua_bind wrapper (0x2043ab0) calls the module at accessor+0x68 through its vtable, at
    +0x118. Matching vtables by shape found only other modules, for example an item module's
    change_kinetic at 0x4aea50 (types 0 to 9).
- **Found 2026-10-23 with the probe.** The probe logged Fox's kinetic module vtable at
  main+0x4f88568 and `change_kinetic` at main+0x4794b0. That function calls the controller at
  module+0x1c0 through its vtable +0x48, with (type, the energies at module+0x10, the owner), then
  stores the type at +0x1b8.
- **Mega Man's controller vtable** is at about 0x502da60. He overrides two slots:
  - **+0x10, `sub_1089800`: the setup when a type starts.**
    - Types under 0x60 go to the generic setup (`sub_6cdd20`).
    - For 100 (`SPECIAL_HI_JUMP`) it runs generic type 1, then:
      - energy 2: speed zeroed; +0x50 scaled by `param_special_hi`.0x1030806b9d and +0x8c by .0x1702e0ee0d;
      - energy 1: speed y set to `param_special_hi`.0xcbed5c24c, times .0x14e6560f17 while
        status flag 0x2100000c is set, and +0x38 set to .0xc4a859b86.
    - For 101 (`SPECIAL_HI_COMP`) it resets energy 3.
    - Both then switch energies 5 and 7 on flag 0x21000004.
  - **+0x20, `sub_1089b90`: the per-frame update.**
    - Type 100, energy 1: sets a field from his `air_accel_y`.
    - Type 101, energy 3: steers toward the point his slot-23 handler stores in status floats
      0x1000007/8.
    - Everything else falls through to the base `sub_6d28f0`.
- **What that means for a port.** The setups are built from generic energies and the fighter's
  own params, so they can be transcribed. They read those params through WorkModule's vtable
  (+0x270), past the lua_bind hook, so on Fox they would read Fox's table. A port is therefore a
  Rust transcription that sets the same energies with the source's values; the generator reads
  them from the source's vl.prc. Before writing one, pin down:
  - the energy index for each `FIGHTER_KINETIC_ENERGY_ID_*`;
  - the energy struct's field offsets.
- Mega Man's `SPECIAL_HI_JUMP` init line is empty. The jump's lift comes entirely from that
  kinetic type's setup.
