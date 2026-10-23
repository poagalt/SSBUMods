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
| self-contained | 156 | its own statuses only (cosmetic articles allowed: see below) |
| articles | 110 | spawns an object that is the move |
| fighter-system | 26 | calls its fighter's own code in main (`FighterSpecializer_<X>::`), a meter, ink |
| grab | 30 | holds a victim, whose half is kind-keyed engine code (handbook/grabs-and-victims.md) |
| unmapped | 7 | the status map has no functions for it (Olimar's Pikmin agents, Sora) |

(The 329 specials of the 85 fighters other than Fox, 2026-10-21.) An article is cosmetic, and left
unspawned, only when nothing hits through it (`needs.is_object`):

* it has no hitbox in any of its own scripts;
* it is not an item. An article id can make an item, whose scripts are the item's: Link's bomb,
  Diddy's banana, Simon's holy water. A weapon with no hitboxes that carries an item of its
  fighter's own name counts too: R.O.B.'s gyro, Snake's grenade;
* its own status code spawns nothing. Pikachu's thunder cloud spawns the bolt;
* no hitting agent is named after it that the move does not spawn itself. Din's Fire's flame
  (`zelda_dein`) makes the blast (`zelda_dein_s`). A blaster's bullet or a bow's arrow, which the
  fighter's status code spawns itself, leaves the blaster and the bow cosmetic.

Until 2026-10-21 only the first test applied, and 19 specials passed on Fox with their object
suppressed: every Link's bomb, R.O.B.'s gyro, Mario's F.L.U.D.D. water, Pikachu's and Pichu's
thunder, Din's Fire and others. Articles that make articles are refused for now. So are items,
except through the **item route** (since 2026-10-21, awaiting "Item Test"). The three Links' down
specials make their bomb with two calls in their status code: `is_generatable`, then
`generate_article_have_item`. Inside the native status the guard answers those two with
`ItemModule::is_have_item` and `ItemModule::have_item` for the source's own item
(`ITEM_KIND_LINKBOMB`). The code picks its bomb by fighter kind and falls back to Link's on any
other kind, so every bomb id it names maps to the source's own. A move whose items come from its
scripts or from main (Diddy's banana, R.O.B.'s gyro), or that does anything else to the item (the
holy water's `shoot_exist`), stays refused. The open question is whether the game has an item's
files loaded when no fighter who owns it is in the match.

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
10. **A clone's own params are read from the HOST's vl.prc, under the clone's name.** smashline
   1.6 keeps only `param_<clone name>` from the host's file (its params.rs) and maps the donor's
   `param_<article>` onto it. With none there every read is 0, so the weapon's life is 0 and it
   vanishes on its first frame. This happened twice: Rat of Doom's Ptooie ball (10-18) and Article
   Test's bullet, six console rounds on 10-22, fixed the same day. The generator copies the donor's
   object in under the clone's name (`tools/prc-tool` `vlmerge --as`), reads the file back
   (`vlkeys`), and **fails the build** if a clone's object is missing. The card holds one vl.prc
   per fighter. So `deploy.py` merges every active builder character on a host into one file, in
   `/ultimate/mods/Fighter Builder shared params (<host>)`, and moves older per-character copies
   aside. An export with two such characters on one host does the same. Only active characters go
   in, because Rat of Doom retired a vl.prc that declared a param object with no weapon behind it.
   Another mod that ships the same host's vl.prc is refused by name, and that includes Rat of
   Doom's own on Pikachu.
11. **The status code reaches past its own files.** A line in the dumps is often a thunk. Ryu's
   neutral-special main is one call, and his Hadoken is generated two functions further down. So
   reading only the status's files called his neutral special article-free, and on Fox it would
   have fired nothing. Since 10-22, `needs.helpers` follows every call and function pointer into the
   fighter's own module through the code index (`work/code-index`). It names the constants from
   `vendor/main/lua-const-table.tsv`, since the index prints them as `const_value_table__` offsets.
   It changed 30 of 367 verdicts. Thirteen moves that had passed as self-contained are refused now:
   * ten spawn articles: Ryu's and Ken's Hadoken, Samus's and Dark Samus's missiles and bombs,
     R.O.B.'s beam, Bowser's and Giga Bowser's breath, and Mr. Game & Watch's Chef;
   * two are grabs: Yoshi's Egg Lay and Diddy Kong's Monkey Flip;
   * Meta Knight's Mach Tornado calls his own code in main.

   Six up specials stopped reading as grabs: Pikachu's, Pichu's, Samus's, Dark Samus's, Roy's and
   Chrom's. A ledge check, `CLIFF_CATCH_MOVE`, had matched the victim pattern.
12. **The source's fighter callbacks never run here.** Each fighter kind has a table of callbacks in
   main that the engine calls on damage, status change, hits and searches (fighter+0xf700; Rat of
   Doom's `src/specializer.rs`). On another body the HOST's run instead. Incineroar's counter, its
   cancel total and Piranha Plant's swallow live there, and Rat of Doom re-made each one. The
   symptoms are visible from the lua, and the builder checks both:
   * a status the move contains that no lua code of the source enters (`needs.native_entries`).
     A mention counts as an entry when the next call is a status change, or a `set_int` that stores
     the kind for one (Dancing Blade stores its next stage);
   * a status-work value the move reads that nothing of the source writes, in lua or in a game
     script (`needs.callback_reads`). Clearing a flag does not count as writing it. Captain
     Falcon's lua only ever clears `FALCON_KNUCKLE_HIT`, and on Fox Raptor Boost passed through
     everyone (Remap Test, 10-22).

   Both also start from the status's own functions in the status map, not only the dump files.
   Meta Knight's `SpecialHi/main.c` inlines its main, and the air loop that enters
   `SPECIAL_HI_LOOP` is in no dump file, so his up special was flagged wrongly.

   Both find Rat of Doom's own cases unprompted: Incineroar's Revenge (`SpecialLwHit`,
   `SpecialLwTurn`) and Piranha Plant's Ptooie (`SpecialNEnd`). A flagged move still runs. The
   report warns, and the move browser marks the special as partial and says why. 75 of the 156
   self-contained specials are flagged. Most are counters, reflectors, absorbers, grabs of items and
   on-hit branches. In the ready tests:
   * Marth's Counter (`SpecialLwHit`, and the flags its hit sets): confirmed on the console, it
     guards and never counters;
   * Captain Falcon's Raptor Boost (`FALCON_KNUCKLE_HIT`): confirmed, its search box shows and
     never connects;
   * Mythra's Lightning Buster's on-hit branch;
   * Wolf's reflector hit, which should work on Fox only because it uses Fox's own status numbers;
   * Ken's `SpecialSEnd`, though Native Mix's Ken side special worked on 10-21.

13. **A fighter's own kinetic types are its engine code's.** Kinetic types from 99 up
   (`FIGHTER_KINETIC_TYPE_<F>_START`) are set up per fighter in main. Fox has none, so
   `change_kinetic(100)` on Fox sets up nothing and leaves gravity. Mega Man's Rush Coil reached its
   jump status and fell (`..._ROCKMAN_SPECIAL_HI_JUMP`). Meta Knight's Dimensional Cape could not be
   steered (`..._METAKNIGHT_SPECIAL_LW_FREE_MOVE`) and slid on landing. Both are from the 10-22 move
   logs. 44 specials that read as self-contained use one, among them Ryu's and Ken's Shoryuken, Sonic's
   specials and Peach's. They are refused now as fighter-system (`needs.analyse`, `own_kinetics`).
14. **A compiled script sets the source's own box sizes.** The game scales a `top` box's offsets, and
   every box's radius, by the body's `scale`. The dumped port corrects for that (`fix_attack`,
   topscale); the compiled script cannot. On Fox (1.08) Marth's (0.95) Dancing Blade reached about 14%
   past his sword. When the bodies differ by more than 2%, a game script with hitboxes runs as the
   dumped port. Effect, sound and expression scripts stay compiled.
15. **A box on a bone the host lacks goes to the nearest ancestor it has, carried through the
   source's bind pose.** Marth's `Sword1` is `HaveR`'s child with a rotation of its own, so its
   offsets kept unchanged under `haver` pointed his Counter's boxes the wrong way. Mythra's sword
   boxes found no substitute and fell to `top`, the fighter's origin. `generate.reanchor` walks the
   source's skeleton (its `model.nusktb`, cached in `work/builder/skel`). It composes the bind
   transforms up to the first bone the host has, and moves both ends of the box through them.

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
   * Unless all that override does with the slot is reset it (since 2026-10-21, awaiting "Reset
     Test"). Wolf's Landing main is `off_flag(ILLUSION_LANDING)`, `off_flag(REFLECTOR_LANDING)`,
     then common's own Landing. `needs.reset_ops` accepts a slot when every use of it in such a
     status is an off_flag/on_flag/set_int/set_float of a literal, in a line with no branch. The
     character then registers that line and makes the same resets before the host's own line
     runs, inside the source's context so the side table's slot is the one reset
     (`templates/native.rs`, `resets`). Six specials pass on Fox that way: Wolf's and Wii Fit
     Trainer's down specials, Kazuya's side and up specials, and Mega Man's and Mr. Game &
     Watch's up specials.
   * A move also takes the source's own statuses it changes to (`needs.closure_dirs`).
   * On Fox all of that plus remapping takes the native ports from 60 to 145 of the 329 specials
     (44%, 2026-10-21, after the stricter cosmetic test above, the resets below and the item
     route). The next blockers, by the first problem each meets: article files not yet fetched
     from the game (85; `app/fetch_articles.py` lists all 1,272 for one pull), grabs (30),
     fighter-system calls (26), items (12), instance work a common status override reads (8),
     articles that make articles (8), and changes to statuses outside the move (8: the Pokemon
     Trainer and Pyra/Mythra swaps, Kirby's copy, Ken's landing, which his map registers and the
     dump lacks, and Popo's jump).
   * A status name followed by a field access is not a change of status: Ghidra mislabels a global
     in Zelda's specials as `FIGHTER_LITTLEMAC_STATUS_KIND_SPECIAL_N_MAX_DASH_TURN._4_4_`. Nor are
     Kirby's copy-ability kinds in another fighter's code, its branch for being Kirby.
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
   * **10-22, from the console.** Only the source's own code may see its numbering when it reads the
     status: the read hooks check the caller's return address against the source module's code.
     Common's `sys_line_status_shift_control` reads `status_kind_interrupt` for the status being
     entered and installs that number's lines. Answered in the source's numbering, it gave Meta
     Knight's loop Fox's FINAL_SCENE01 lines, and the init crashed. Requests are translated for
     whoever makes them. A compiled script never marks the fighter as inside its source: it is
     suspended at `frame()` and abandoned when its status ends, and the mark stayed set.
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
   Measured 2026-10-21, the fighter-system specials split three ways:
   * **Generic, allowlisted** (`needs.GENERIC_SPECIALIZER`, 15 functions, each decompile read).
     They touch only what every fighter has: common modules, status work, instance work below the
     common terms, the item and battle-object managers. Twelve specials left the tier:
     Meta Knight's, Byleth's and R.O.B.'s down specials, Sephiroth's and Ridley's up specials,
     Kazuya's side special, Link's, Young Link's and Toon Link's down specials (now refused for
     their bombs, which are items), Dedede's and both Aegis' neutral specials.
   * **Fighter state reached past the hooks.** Main calls WorkModule and ArticleModule through their
     vtables, not the lua_bind functions native.rs hooks. So a specializer reading a param gets the
     host's table, one reading instance work past the common term gets the host's array (or runs
     off its end), and one passing an article id gets the host's numbering. That rules out
     Lucario's `effect_suspend`/`_resume`, Hero's `alloc_log_group` (passed int 0x100000C5),
     R.O.B.'s `close_burner`, Mega Man's `set_leafshield`, Mr. Game & Watch's `init_panel`,
     Incineroar's `revenge_off`, Pac-Man's `check_have_fruit_target` (instance work), Jigglypuff's
     `special_n_set_power` and Peach's `special_lw_check_num_of_item` (params), and Snake's
     `is_constraint_article` (an article id). The fix that frees all of them at once is answering
     at the vtable's implementations instead of lua_bind, a hot path for every object in the
     match: it wants its own hardware test.
   * **Systems of their own:** Inkling's ink, Steve's materials, Robin's grimoires, Joker's gauge,
     Hero's command menu, Piranha Plant's spikeball. Each needs emulation per fighter.
6. **Mii sources.** Their normals are allowed (fixed sets). The move database has no Mii specials:
   their motions are per variant (special_n1/n2/n3...), so a source there is a (fighter, variant)
   pair throughout the builder. What is known of the engine side (2026-10-21):
   * each Mii registers one PRE line per variant under `FIGHTER_WAZA_CUSTOMIZE_TO_SPECIAL_<N|S|HI|LW>_<1-3>`
     (Brawler's `_N_2` pre is lua2cpp_miifighter +0x3cb0: init_settings and status data, nothing more);
   * every other line of SPECIAL_N is registered once (Brawler's main, +0x3a40, shifts to one loop);
   * the choice is stored by main's `WazaCustomize` (0x6dd2a0) in common instance work 0x1000004D-50
     and WorkModule's customize number.
   Open: how the main and loop lines follow the variant. That answers whether a host can run a
   variant by registering that variant's PRE on its own special and answering the customize number.
7. **Input versions of specials** (built 2026-10-22, option "Fighting-game inputs", OFF by default,
   awaiting the hardware test on "Command Test": Fox with Ryu's neutral, side and up special).
   A fighter with inputs does two things in its agent init: it turns on
   `FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND`, and it stores its command checker at
   `global_table[0x3C]`, which the common statuses' `sub_transition_group_check_special_command`
   calls. The checkers were decompiled with their constants named (`work/rea/<fighter>-check-
   special-command.named.c`). Ryu's (lua2cpp_ryu +0x5b40, also Ken's: it branches on FIGHTER_KIND_KEN)
   tests HI (623), N2 (41236), N (236) and S (214), in that order. Each branch is: the cat4 flag, the
   transition term, `sub_transition_term_id_cont_disguise`, then `change_status(<command status>,
   true)`. Terry's (lua2cpp_dolly +0x3b50) goes supers (GO meter), Rising Tackle ([2]8, +0x63d0), 623,
   236, then 214.
   The command statuses were already part of their move slots, so a native port carries their code;
   only the way in was missing. The character now does what the agent init does: `needs.COMMANDS`
   is the transcription, and `templates/native.rs` `check_special_command` installs the same
   branches, for the specials it ports, from `on_start` (its own costumes only). Left out:
   * the air 214, whose branch also asks `FighterSpecializer_Ryu::check_special_air_s_command`, which
     reads Ryu's param through main's own WorkModule calls;
   * Ken's command normals (632/41236), which have no move slot. Kazuya's 623 family has a slot group
     of its own (`catalog.COMMAND_SLOTS`, "Command attacks"): Electric Wind God Fist
     (`COMMAND_623STRICT` into `ATTACK_STEP_2F`), Wind God Fist (623A) and Dragon Uppercut (623 held).
     His checker (lua2cpp_demon +0xda80) takes them on the ground when the side or down special term
     is enabled, and asks no disguise. All three are refused for now: their shared `AttackStep2*` main
     can go to his crouch dash (`ATTACK_STEP`), and that to his command grab;
   * Terry's 236/214 (his side special has no statuses in the move index);
   * bodies with their own checker (Ryu, Ken, Terry, Kazuya).
   A move's motions can be numbered: `special_s1` to `special_s4_*` (Dancing Blade), `special_s1/_s2`
   (the boomerangs, Simon's cross), `special_n1..3` (Steve, Sora). The slot's prefix rule missed them
   until 2026-10-22 (`gamedb.slot_motions`), so 16 playable fighters had no side special at all.
   Terry's side special is his own `special_f_*`/`special_b_*` (`gamedb.FIGHTER_SPECIAL_PREFIX`).
   Dancing Blade (all four) and Cross Slash run natively on Fox with remapping.
8. **A plugin installs its own hooks** (2026-10-21, after the Training crash): every
   `#[skyline::hook]` is `#[no_mangle]`, and the skyline target links `--export-dynamic` without
   `-Bsymbolic`. So `install_hook!` took a hook's address from the first loaded plugin exporting
   that name: seven test characters ran the first one's hooks, and CSK ran Rat of Doom's
   never-installed ones. Every generated crate links `-Bsymbolic` (`generate.BUILD_RS`) and names its
   hooks `fb_*`. `tools/check-plugin-binding.py` gates every build.

## Nothing of the host's move runs under a replaced one

Found on the console on 2026-10-22: Article Test's Mii Gunner forward air landed with Fox's own
landing hit. Two rules in `generate.py` now keep the host's version out:

* **A script the source's entry names and the source does not have runs nothing.** Mii Gunner's
  forward-air landing has no game script. The ported entry still names `game_landingairf`, and
  left unregistered, that name found Fox's own. An empty script is registered under it.
* **A motion of the slot that the source has no shippable version of plays the host's animation
  without its hitboxes.** Examples are a landing or hold it lacks, or an animation that isn't
  extracted. The host's game script for it, by the host's own name, is registered empty, and the
  report names the motion. An angle the source lacks still plays its straight version.

## Moves that depend on their own fighter (normals too)

A ported move's scripts read their fighter's own state: Joker's jab whether Arsene is out, Fox's
forward-air landing a flag of his own AttackAir, Inkling's smash attacks whether she has ink, Steve's
tool moves the material in hand. Nothing on another body sets that state. Until 2026-10-21 the
generator stripped every such condition as foreign, with its block and its `else`, so the branch
that plays without the system went too: Fox's own landing hit, most of Joker's normals.

* **Read as it starts** (`generate.fold_own_state`): on a condition line, the source's own flags
  read false and its numbers 0, and the constants compared with them become their values. The
  branch for "no Arsene", "no ink" survives; the other is dead code (`if false`).
* **Conditions the dump lost** (`generate.rebuild_flag_conditions`): the dumps print `if
  is_flag(X)` as the read alone, then `if(methodlib::L2CValue::operator==(...)const(false, B))`,
  B true for "set" and false for "clear": 794 and 737 of them across every fighter's dumps,
  common flags included. As residue they were all dropped with their blocks; they are conditions
  again now (parity with Rat of Doom still 31 of 31).
* **Still lost:** comparisons the dumps print through an address (`if(0x370870(...))`: Steve's tool
  material, Min Min's ARM, Pac-Man's and Sora's taunt picks, Robin's Levin Sword uses). Which
  comparison each address is has to be read before they can be folded.
* `app/trouble.py` measures all of it (every fighter's moves generated onto Mario's body,
  hitboxes counted in the game's script and in what can still fire), and writes
  `mod-builder/TROUBLE-MOVES.md`, the report with the decisions these moves need.

## Version

Status-map offsets and the module-manager offsets are 13.0.5's, like everything else in this
project. A game update means regenerating the maps (`tools/rea-elf.py`) and the constants table,
and smashline's own offsets moving with its runtime.

**To do: support more than one game version** (requested 2026-10-21, for some point later). The app
should build characters that work on other versions of Smash too, not only 13.0.5. That means keeping
the per-version data side by side and picking it by the version a card runs:

* the status maps, the constants table and the code index;
* every hard-coded main offset in the templates (`native.rs`, `donor_params.rs`, `articles.rs`);
* the matching smashline, ARCropolis and CSK builds.

Pattern-scanning instead of fixed offsets is the other route, as Training Modpack does
(memory: the SSBU plugin version matrix).
