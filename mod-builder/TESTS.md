# Hardware tests of the builder's experimental parts

Each experimental part (mod-builder/ANY-MOVE.md) is proven on the console by a character that uses
it and nothing else new, so a failure points at one thing. All are Fox, in costume slots below
Fox's own eight, and all need Rat of Doom's plugin on the card as the roster owner.

The logs a test leaves on the card are in `sd:/ultimate/mod-builder/`:
- `custom_<id>-native.log`: module bases at match start, and the first status translations;
- `custom_<id>-articles.log`: donor param objects made, and spawns declined.

| Character | Slot | What it proves | What to look at | Result |
|---|---|---|---|---|
| Test Fox | c120-121 | ported normals, stats, shipped vanilla body, source effects | moves, model, effects | works (10-21) |
| Native Test | c112 | a special runs its source's own compiled status code (Mario's up special) | grounded and aerial up special | works (10-21), after the article guard |
| Native Mix | c104 | three sources at once, the instance-work side table (Mario up, Ken side, Donkey Kong neutral) | each special; Ken's air limit | works (10-21) |
| Article Test | c96 | a cloned article whose spawn code reads its donor's params: Mii Gunner's forward-air bullet, the character making Mii Gunner's param object (donor params, virtual article ids) | forward air: the bullet fires and the recoil pushes back | **works (10-22)**, after six rounds. In order: the guard declined every spawn (Mii Gunner's vl.prc never loads mid-match), so the donor's param files ship in Fox's costume folders and are referenced at fighter init; Fox's own landing hit leaked under the port; and the bullet spawned with life 0 of 0 and vanished on its first frame. That last one was the cause, the same as Rat of Doom's Ptooie on 10-18: a clone reads its params from the HOST's vl.prc as `param_<clone name>` (ANY-MOVE.md, item 10). The generator now refuses to build without it |
| Remap Test | c88 | status remapping: Captain Falcon's side, Marth's down and Meta Knight's up special, whose statuses land on Fox's own | each special, grounded and aerial; the native log's `remap:` lines. Two parts are expected to fail, both entered on their source by a fighter callback in main that never runs on Fox (ANY-MOVE.md, item 12): Marth's Counter raises its guard but should never counter (`SPECIAL_LW_HIT`). (Meta Knight's loop was flagged too, wrongly: the dumps hide the air loop that enters it, and the builder now reads the status map's own functions.) | **10-22, partly:** (1) Captain Falcon's side special comes out with its hitbox showing and never connects. Its dash boxes are zero-damage search boxes, and the uppercut starts only when `FALCON_KNUCKLE_HIT` is set. Falcon's lua only ever clears that flag; his attack-hit callback in main sets it, and on Fox nothing does. The builder flags it now. Its ground speed looked too fast. Root motion is not rescaled, so on Fox (scale 1.08) the dash covers 1.08/1.03 of Falcon's distance, about 5% more. Rat of Doom measured and accepted the same residual (Little Mac's forward smash, 4.4%). (2) Marth's Counter guards and never counters, as predicted. (3) Meta Knight's up special fully works on the ground and **crashed the game in the air**. The air path plays `special_air_hi_start`, then changes to `SPECIAL_HI_LOOP` (his 0x1E8, installed here at 0x1EB). It is the first remapped status this test has entered. 0x1E8 is Fox's `FINAL_SCENE01`. The crash report and the native log's `remap:` lines are not read yet |
| Weapon Test | c72 | a weapon whose CLASS reads its donor's params (Ness's PK Fire pillar): the donor's object made at fighter setup from a shipped copy of Ness's vl.prc, for every Fox | Fox's side special: the pillar appears and hits; a vanilla Fox in the same match loads; the articles log's `made from` line. A crash while the match loads means pooled weapons got their kind before fighter setup: make the object in fighter initialisation (main 0x6079d0) instead | 10-22: crashed EVERY Fox loading into Training (Ness's object, FighterParamAccessor2 + 0x2a0, read in fighter initialisation, crash report 01792685848), as this row predicted. The object is now made in fighter initialisation (main 0x6079d0); the plugin is parked in /ultimate/disabled until it is tested on its own |
| Override Test | c80 | a source's override of a shared status: all five of Ness's aerials with Ness's own AttackAir | every aerial, landing from each | untested |
| Helper Test | c64 | specials whose code calls the source's helper functions in main that touch only what every fighter has (`needs.GENERIC_SPECIALIZER`): Mythra's neutral, Ridley's up and Meta Knight's down special | each special; Ridley's up special into a wall (its wall effect); Meta Knight's down special off a ledge (its edge check). No cape or sword shows (both are left out as cosmetic). Hit someone with Mythra's neutral special and watch what follows the hit: its code branches on `SPECIAL_N_FLAG_HIT_ATTACK`, which nothing in her lua sets. A fighter callback in main sets it on Mythra, so on Fox the on-hit part should be missing | untested |
| Reset Test | c56 | a source's resets on common statuses, made on the host's lines (`templates/native.rs`, `resets`): Wolf's down special (his Landing, CliffCatch and four more clear its flag) and Mega Man's up special (GimmickTornado) | Wolf's reflector in the air, then land: the landing is normal and the next reflector works. Reflect a projectile too: its hit status (`SPECIAL_LW_HIT`) is entered by a fighter callback, and works here only because Wolf's reflector uses Fox's own status numbers and Fox's callback enters the same one; Mega Man's up special: Fox springs up with no Rush under him (Rush is left out as cosmetic; the jump is timed by Mega Man's own code) | untested |
| Item Test | c48 | the item route: Link's down special, whose bomb is an ITEM (`ITEM_KIND_LINKBOMB`), made and held through ItemModule inside the native status. Modders report this crashes at once without Link in the match: off the deploy list; the route is switched off (needs.ITEM_ROUTE_ENABLED) | down special: Fox pulls a bomb and holds it; throw it; down special again detonates it | untested |
| Side Test | c16 | a special whose motions are numbered (`special_s1` to `special_s4_*`), which the builder missed until 2026-10-22 (`gamedb.slot_motions`): Marth's Dancing Blade, run natively with its statuses remapped | side special, then side again three times with up, forward or down: each stage of the combo comes out with its own animation | untested |
| Command Test | c24 | the input versions of a source's specials, entered by a command checker the character installs (`needs.COMMANDS`, `templates/native.rs` `check_special_command`): Ryu's neutral, side and up special with "Fighting-game inputs" on | 236 + B: the stronger Hadoken; 41236 + B: Shakunetsu; 214 + B on the ground: the input Tatsumaki; 623 + B: the input Shoryuken. The button versions must still come out with plain B. Inputs are read facing the way Fox faces (no auto-turnaround). **Not ready until its neutral special is rebuilt:** since 10-22 the builder reads a status's helper functions too, and it found that Ryu's neutral special spawns the Hadoken two functions below the status code. The plan built before that has no Hadoken (the guard would have fired nothing). The rebuild needs `fighter/ryu/motion/hadoken/c00/motion_list.bin` fetched from the running game so the Hadoken can be cloned | not deployed |

CSK 5.0.7 (pre-release, 13.0.5) is tested with them: every character's CSS row (these, Rat of Doom and George) and
Rat of Doom's announcer call come through CSK's API when it is loaded (`tools/install-plugin.py csk`;
`--remove --go` is the rollback).

**Every result above from before 2026-10-21 23:50 was taken with the hooks crossed.** The first boot with CSK
crashed on clicking Training: a plugin installs the first loaded plugin's hook of the same name (skyline exports
every hook by name, and nothing was linked -Bsymbolic), so CSK ran Rat of Doom's never-installed roster hooks.
The same crossing made every test character run the first one's WorkModule/StatusModule hooks instead of its own,
and made Article Test's and Weapon Test's fighter setup run Rat of Doom's, so their donor objects were never made.
All plugins are rebuilt with `-Bsymbolic` and checked by `tools/check-plugin-binding.py`. A "works" above may
change now that each character runs its own code; Article Test's first-shot crash is worth retrying first.

## Putting them on the card

With the console on and FTP up, from the repository root, in this order:

1. `python -I tools/install-plugin.py csk --go`: the CSK 5.0.7 pre-release (the plan alone without `--go`).
2. `bash tools/deploy.sh`: Rat of Doom's plugin, which registers the rows through CSK when it is loaded.
3. `python -I mod-builder/app/deploy.py articletest remaptest overridetest helpertest resettest sidetest --go`. Weapon Test goes on alone, after the others are tested, and Command Test after its rebuild (its row). A character that clones an article no longer carries Fox's vl.prc in its own folder: deploy merges every active one into `/ultimate/mods/Fighter Builder shared params (fox)` and moves older copies to `/ultimate/disabled/` (ANY-MOVE.md, item 10).

Restart Smash, then test in the table's order. Item Test is left out: modders on the SSBU modding Discord report that giving a fighter another fighter's own item crashes the moment it runs when the owner isn't in the match (Young Link's bomb on Link, 10/2022), and the item route is switched off in the builder until something proves otherwise. Add `itemtest` to the deploy line only to confirm that on purpose. The logs to read afterwards are in
`sd:/ultimate/mod-builder/`; since 10-22 they are written off the game thread, and each one's previous boot is kept beside it as `.prev`. If CSK stops the game booting, `python -I tools/install-plugin.py csk --remove --go`
moves it to `/ultimate/disabled/` and Rat of Doom falls back to its own rows.

Optional, with Smash running: the move browser's "Fetch article files" button (on any special whose
list has a move waiting on them), or `python -I mod-builder/app/fetch_articles.py` and the
`tools/arc-fetch.sh` line it prints, pulls the 1,272 article files that 85 more native specials wait on.
