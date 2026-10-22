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
| Article Test | c96 | a cloned article whose spawn code reads its donor's params: Mii Gunner's forward-air bullet, the character making Mii Gunner's param object (donor params, virtual article ids) | forward air: the bullet fires and the recoil pushes back | crashed on the first shot (10-21, before donor params); rebuilt, untested |
| Remap Test | c88 | status remapping: Captain Falcon's side, Marth's down and Meta Knight's up special, whose statuses land on Fox's own | each special, grounded and aerial; the native log's `remap:` lines | untested |
| Weapon Test | c72 | a weapon whose CLASS reads its donor's params (Ness's PK Fire pillar): the donor's object made at fighter setup from a shipped copy of Ness's vl.prc, for every Fox | Fox's side special: the pillar appears and hits; a vanilla Fox in the same match loads; the articles log's `made from` line. A crash while the match loads means pooled weapons got their kind before fighter setup: make the object in fighter initialisation (main 0x6079d0) instead | untested |
| Override Test | c80 | a source's override of a shared status: all five of Ness's aerials with Ness's own AttackAir | every aerial, landing from each | untested |
| Helper Test | c64 | specials whose code calls the source's helper functions in main that touch only what every fighter has (`needs.GENERIC_SPECIALIZER`): Mythra's neutral, Ridley's up and Meta Knight's down special | each special; Ridley's up special into a wall (its wall effect); Meta Knight's down special off a ledge (its edge check). No cape or sword shows (both are left out as cosmetic) | untested |
| Reset Test | c56 | a source's resets on common statuses, made on the host's lines (`templates/native.rs`, `resets`): Wolf's down special (his Landing, CliffCatch and four more clear its flag) and Mega Man's up special (GimmickTornado) | Wolf's reflector in the air, then land: the landing is normal and the next reflector works; Mega Man's up special: Fox springs up with no Rush under him (Rush is left out as cosmetic; the jump is timed by Mega Man's own code) | untested |
| Item Test | c48 | the item route: Link's down special, whose bomb is an ITEM (`ITEM_KIND_LINKBOMB`), made and held through ItemModule inside the native status. Modders report this crashes at once without Link in the match: off the deploy list; the route is switched off (needs.ITEM_ROUTE_ENABLED) | down special: Fox pulls a bomb and holds it; throw it; down special again detonates it | untested |

CSK 5.0.7 (pre-release, 13.0.5) is tested with them: every character's CSS row (these, Rat of Doom and George) and
Rat of Doom's announcer call come through CSK's API when it is loaded (`tools/install-plugin.py csk`;
`--remove --go` is the rollback).

## Putting them on the card

With the console on and FTP up, from the repository root, in this order:

1. `python -I tools/install-plugin.py csk --go`: the CSK 5.0.7 pre-release (the plan alone without `--go`).
2. `bash tools/deploy.sh`: Rat of Doom's plugin, which registers the rows through CSK when it is loaded.
3. `python -I mod-builder/app/deploy.py articletest remaptest overridetest weapontest helpertest resettest --go`.

Restart Smash, then test in the table's order. Item Test is left out: modders on the SSBU modding Discord report that giving a fighter another fighter's own item crashes the moment it runs when the owner isn't in the match (Young Link's bomb on Link, 10/2022), and the item route is switched off in the builder until something proves otherwise. Add `itemtest` to the deploy line only to confirm that on purpose. The logs to read afterwards are in
`sd:/ultimate/mod-builder/`. If CSK stops the game booting, `python -I tools/install-plugin.py csk --remove --go`
moves it to `/ultimate/disabled/` and Rat of Doom falls back to its own rows.

Optional, with Smash running: the move browser's "Fetch article files" button (on any special whose
list has a move waiting on them), or `python -I mod-builder/app/fetch_articles.py` and the
`tools/arc-fetch.sh` line it prints, pulls the 1,272 article files that 85 more native specials wait on.
