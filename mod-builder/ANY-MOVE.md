# Any move onto any character

The request (2026-10-21): the builder should port **any** move onto any host, including every
special and every move with its own effect. This file records what that takes, measured from the
game's own data, and the order it is being built in. `mod-builder/app/needs.py` computes every
number here; `work/builder/needs.json` is its cache.

## What stands in the way, by count

From the move index's 97 fighters:

| Gap | Moves | What a port needs |
|---|---|---|
| Status machines (class 3) | 333 specials, 3 normals | the source's status code running on the host |
| Articles | 335 (218 of them normals that otherwise port) | the projectile or object, cloned onto the host |
| Status overrides | 552 normals | the source's override of a common status (aerials mostly) |
| Mii sources | 3 fighters | normals are fixed sets; specials come in three variants each |

Mii Gunner's forward air, the example in the request, is in the second row, not the first. Its
recoil is `KineticModule::add_speed(-1.0, 0, 0)` on frame 10 of its own game script, which the
porter already carries. What is lost is the bullet it fires on the same frame
(`generate_article ... ATTACKAIRF_BULLET`): articles are stripped today.

## The status machines, by tier

`needs.analyse` reads each move's decompiled status code (`vendor/ssbu-status-all`), its status
map (`work/rea/<f>-statusmap.txt`, `vendor/main/` first) and the constants 13.0.5 main registers
(`work/emu/consts-1305.csv`), and sorts every class-3 move:

| Tier | Moves | Meaning |
|---|---|---|
| self-contained | 177 | its own statuses only (cosmetic articles, with no hitbox in any script, allowed) |
| articles | 82 | spawns an object with hitboxes: the object is the move |
| fighter-system | 37 | calls its fighter's own code in main (`FighterSpecializer_<X>::`), a meter, ink |
| grab | 33 | holds a victim, whose half is kind-keyed engine code (handbook/grabs-and-victims.md) |
| unmapped | 7 | the status map has no functions for it (Olimar's Pikmin agents, Sora) |

Of the self-contained specials, **78** also use no fighter-specific instance work and change to no
status outside the move: the ones native ports take today. 27 of those run **only common
statuses** (Mario's up-B is `FIGHTER_STATUS_KIND_SPECIAL_HI` alone), replacing exactly the host's
status for that slot, so they can never collide.

An earlier count said 167. It was wrong: Ghidra writes constants with a leading underscore
(`_FIGHTER_MARIO_GENERATE_ARTICLE_CAPPY`), and a `` word boundary does not fall between `_` and
`F`, so every such article, transition and instance-work id was missed.

## The approach: run the source's own code, do not transcribe it

`PLAN.md` ("the hard class") is right that transcription cannot be automated. Its four reasons are
branch selection, invisible lua-stack calls, same-frame overrides and the victim side. All four
are properties of re-writing the code. Running the source fighter's own compiled functions has
none of them: every branch, every lua-stack call and every override is the game's own.

What does not carry over is whatever is numbered or laid out per fighter. Each item is a measured
fact with its own answer:

1. **The code module.** `lua2cpp_<fighter>.nro` is loaded only while that fighter is in the match.
   smashline loads a donor's module for a cloned weapon through the game's dynamic module manager
   (its `utils.rs`), and the generated plugin does the same (`app/templates/native.rs`). The +0x133
   flag that caused the second-fight-load hang is zeroed at allocation.
2. **The functions.** The status map gives every registered function's offset in the module, for
   13.0.5. Each line becomes a smashline status script that calls the source's function there.
3. **Lines the host has and the source does not.** Fox's `SPECIAL_HI` registers init, exec,
   exec_stop and fix_camera; Mario's registers pre, main and end. Left alone, Fox's exec would run
   inside Mario's move, so those lines become no-ops. A line the common module registers is refused
   until it is wired.
4. **Params.** The source's code reads `WorkModule::get_param_*` off the host's accessor, whose
   table is the host's. A hook answers the source's values for the param objects its code names, on
   this character only, as Rat of Doom's `src/params` answers Incineroar's.
5. **Status numbering.** Every fighter numbers its own statuses from the same base, so Incineroar's
   side-B statuses (0x1E1–0x1E5) are Fox's up-B and down-B (0x1E1–0x1E6). A status installed at its
   number replaces the host's. `needs.collisions` refuses a port whose statuses land on anything the
   character still uses. That allows 60% of the 6,786 (host, clean special) pairs today. The rest
   need **remapping** (stage 3).
6. **Instance work.** Each fighter's arrays end at its own `*_TERM` (common: int 0x100000BD, float
   0x4C, flag 0x200000E0; Fox's floats run to 0x5E, Incineroar's ints to 0xC5). Above the common
   range, two fighters give the same slot their own meanings (Fox's float 0x4C is his posture
   log). Moves that use fighter instance work are refused until a shim exists (stage 2).
7. **Scripts and status code talk through flags.** Mario's up-B game script tests
   `FIGHTER_MARIO_STATUS_SPECIAL_HI_FLAG_CAPPY`, which Mario's status code sets. A normal port strips
   the source's constants (nothing would set them); a native port keeps them.
8. **Articles are numbered per fighter too.** Mario's Cappy is article 5; Fox's 5 is his Final
   Smash's Arwing shot. Mario's up-B spawns Cappy 30% of the time (`cappy_prob`), so on Fox it
   launched an Arwing shot and left Fox grounded after one hit: the first hardware test, 2026-10-21.
   While a native status runs, a guard keeps the source's code away from the host's articles
   (nothing generated, `is_exist` false, `remove_exist` a no-op). A cosmetic article is simply not
   spawned.
9. **Fallback.** If the source module has not loaded, each line runs the host's own function, so a
   failure gives the host's move, not a broken one.

## Stages

Each stage is proven on hardware before the next widens the set.

1. **Native, collision-free, self-contained** (built, experimental). First hardware test, 2026-10-21:
   "Native Test", Fox with Mario's Super Jump Punch run natively, "mostly works": Mario's own code
   ran on Fox. The failure, one hit and then grounded some of the time, was the Cappy article
   above; the guard is the fix, awaiting its test.
2. **Instance-work shim.** Route the source's fighter-specific instance-work ids to a per-object
   side table, by hooking the WorkModule get/set family for this character. That frees the moves
   refused only for instance work. The source's fighter-level callbacks (for example a flag reset on
   landing) have to come along, and the status map does not list them yet.
   * Ids past the host's array go to the side table always. That path is proven on hardware: Native
     Mix's Donkey Kong and Ken.
   * Ids the host uses for its own meaning (since 2026-10-21) go to the side table only while the
     source's code or one of its statuses runs, and the host's slot answers everywhere else
     (`SHIM_CTX`).
   * Instance work the source's other statuses also touch is refused only when one of those is a
     common, non-special status it overrides (Landing, Fall, CliffCatch, Dead). That status runs
     here with the host's code, so the source's reset would be missing. Its own statuses, other
     specials and Final Smash never run here unless ported from it, and then they share the table.
   * A move also takes the source's own statuses it changes to (`needs.closure_dirs`).
   * On Fox all of that plus remapping takes the native ports from 60 to 150 of the 329 specials
     (46%). The next blockers are fighter-system calls (36), grabs (30), instance work shared with
     a common status override (15), and changes to statuses outside the move (13).
3. **Status-kind remapping** (built 2026-10-21, the `remap_statuses` option; awaiting its hardware
   test, "Remap Test": Fox with Captain Falcon's side special, Marth's down special and Meta
   Knight's up special, all three collision-blocked before). A colliding status is installed at a
   free number above the host's count and every number in use (`generate.remap_statuses`), and
   while the source's code runs it sees its own numbering (`templates/native.rs`, `REMAP`, per
   source):
   * Requests. `fighter.change_status` (6,302 call sites in the fighter modules) calls whatever sits
     in `globalTable[0x10]`. That is common's `change_status_common`, which calls
     `StatusModule::change_status_request_from_script`. That, `change_status_request`/`_force`
     (59 direct sites) and `set_status_kind_interrupt` (265) are hooked: source numbers to here.
   * Reads. `status_kind`, `prev_status_kind`, `status_kind_next` and `_interrupt` (240 sites) are
     hooked: here to source numbers.
   * Inline reads. 701 of the 15,063 fighter status functions read `globalTable[0xb]` (the status
     kind; inside an end line, the next one) or `[0xa]` (the previous) inline, and 409 of them
     compare it with their own kinds. Each source call swaps both slots to the source's numbering
     and restores them after, writing only the engine's 16 bytes.
   * Only inside the source's own functions. The host's per-frame code asking `status_kind` during
     a remapped status must see the real number. A host status equal to one of the source's moved
     numbers is shown to the source as 0x4000 + its number.
   On Fox this unlocks 40 self-contained specials that were blocked only by collisions.
4. **Articles.** `smashline::clone_weapon` from the donor, with article ids translated in
   `ArticleModule` calls. Rat of Doom's article work applies (docs/the-article-path.md): audit each
   weapon's vtable for donor-param reads (`tools/check-article-donor-params.sh`), attach with
   `ArticleModule::have`, one new article per build. That covers 218 normals plus the articles tier.
   The audit also scans each weapon's descriptor callbacks (`on_init`, `on_fini`) since 2026-10-21.
   Mii Gunner's forward-air bullet passed the vtable scan and crashed on its first shot, because its
   `on_init` (main 0xd75440) reads Mii Gunner's entry unguarded. 154 of the 195 audited weapons are
   clean. The four found by the new scan are all bullets: Mii Gunner's forward-air and rapid-shot
   bullets, the enemy Mii Gunner's forward-air bullet, and Bayonetta's neutral special bullet.
   They clone now (2026-10-21, awaiting the hardware test on Article Test). The character makes
   the donor's param object itself, the way `fighter_initialize_object_data` (main 0x6079d0) does
   for a fighter that loads (`templates/donor_params.rs`):
   * at match start it references the donor's `vl.prc` (main 0x353da30, which queues the load);
   * under the accessor's mutex (+0x1988), when the entry's refcount (+0x60) is 0, it calls the
     per-kind creator (main 0x70c580), which parses the file into the object, and keeps a reference;
   * a guard on the spawn callback makes the object first, or declines the spawn while it cannot be
     made.
   The 36 weapons dirty in their class code clone too since 2026-10-21 ("setup" mode, awaiting its
   hardware test on Weapon Test: Ness's PK Fire on Fox). Pooled weapons are given their kind while
   the match loads (the spikeball died on load, ten boots of ten), for every fighter of the host
   kind, before any match-start hook. How:
   * make the entry in the generated plugin's own hook on fighter setup (main 0x60b6b0, which Rat
     of Doom also hooks), for every fighter of the host kind;
   * have the donor's vl.prc in memory by then. Ship a copy of it under a NEW path in the
     character's own directory. Not the donor's own path: ARCropolis's add_files_to_directory
     rewrites a listed vanilla file's FileData as an SD file (size 0x100, offset 0), which would
     break it for every fighter.
4b. **Status overrides of normals** (built 2026-10-21, awaiting the hardware test on "Override
   Test": Fox with all five of Ness's aerials). 549 ported normals run in a common status their
   source overrides: AttackAir for 39 fighters' aerials, Throw for 28, Attack for 17, and the smash
   attacks and the rest after them. With the native option, the source's override runs as a native
   port of that common kind, when every slot that uses the status comes from that source. 189 of
   the 320 (source, status) overrides fit on Fox. The rest are grabs (38), fighter-system (12),
   unmapped (10), spawn objects, or share instance work.
5. **Fighter systems and grabs.** Per fighter: specializer functions answered or emulated, meters
   carried. Grabs need the victim's side (handbook/grabs-and-victims.md) and stay last.
   Measured 2026-10-21, the 37 fighter-system specials split in two:
   * Calls that look cosmetic or module-level: Hero's `alloc_log_group`, Kazuya's
     `set_jostle_area_offset`, Sephiroth's `clear_special_hi_jostle_area`, Incineroar's
     `revenge_off`, Lucario's `effect_suspend`/`_resume`, Byleth's motion-rate pair, R.O.B.'s
     burner effects, Ridley's wall effect.
   * Calls that need the source's own fighter data: Inkling's ink, Steve's materials, Robin's
     grimoires, Joker's gauge, Piranha Plant's spikeball.
   The specializers live in main and skyline-smash binds them, so a generated hook per call can
   answer each one for this character only, as the article guard does. The first group could pass
   through or be skipped. The second needs emulation per fighter.
6. **Mii sources.** Their normals are allowed (fixed sets). The move database has no Mii specials:
   their motions are per variant (special_n1/n2/n3...), so a source there is a (fighter, variant)
   pair throughout the builder.

## Version

Status-map offsets and the module-manager offsets are 13.0.5's, like everything else in this
project. A game update means regenerating the maps (`tools/rea-elf.py`) and the constants table,
and smashline's own offsets moving with its runtime.
