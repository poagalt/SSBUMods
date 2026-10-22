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

CSK 5.0.7 (pre-release, 13.0.5) is tested with them: every character's CSS row (these, Rat of Doom and George) and
Rat of Doom's announcer call come through CSK's API when it is loaded (`tools/install-plugin.py csk`;
`--remove --go` is the rollback).
