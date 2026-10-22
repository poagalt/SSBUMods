# Fighter Builder

A local app that builds a custom Smash Ultimate character: **any host fighter's body, any
fighter's moves in any slot, any stats.** It generates the whole mod the way Rat of Doom and
George are built, and sends it to the console.

```
python -I mod-builder/app/server.py            # opens http://127.0.0.1:8765/
python -I mod-builder/app/server.py --no-browser --port 8765
```

It needs what the rest of this repo needs: the extracted game files (`extracted/`), the move index
(`python tools/move-index.py build`), the archive map (`work/acquire/arc-paths.txt`), and the
toolchain `tools/build.sh` uses (cargo-skyline, w64devkit). The app reads; it never edits the game
files or the Rat of Doom tree.

## What a character is

The same three pieces George is made of (`tools/george-slot.py`):

| Piece | What the builder makes | Where it goes on the card |
|---|---|---|
| **Costume slots** | an ARCropolis folder declaring added costumes on the host (`c120`–`c127` by convention), every file shared from the host except what the moves need | `/ultimate/mods/<Name>/` |
| **Moveset** | a smashline plugin whose one agent is gated to those costumes, so the host's own eight never run any of it | `skyline/plugins/libcustom_<id>.nro` |
| **Roster row + stats** | a `.row` file: the character select row, its costumes, every fighter_param stat that differs from the host, and its dodge and roll values (fighter_param_motion) | `/ultimate/rat-roster/<id>.row` |

The roster row is **data, not code**. The patches that make an added row work on the character
select screen can have one owner (see `pikachu-moveset/plugin/src/charaslot/native.rs`), and that
owner is Rat of Doom's plugin: it reads every `.row` file at boot (`charaslot/roster.rs`),
registers the row, writes the stats into that fighter's own copy of the param table, exactly as it
does for George, and answers the dodge values in its script-param hook, as it does Rat of Doom's
air dodges (that table has no per-fighter copy). So **Rat of Doom's plugin must be installed** for a generated character to get
its own CSS row and stats.

## How each move is ported

For each slot whose source is not the host (`generate.py`):

- **Scripts**: the source's game, effect, sound and expression scripts, verbatim from
  `vendor/SSBU-Dumped-Scripts`, installed under the source's script names, which the motion entry
  is repointed at. Then the source's own constants are stripped (deforeign's rule), effects are
  kept to `sys_*` (ADR 0002's default), fighter sounds are dropped, `top`-anchored hitboxes are
  scaled by source/host size, a hitbox bone the host lacks is re-anchored to the nearest one it
  has, the rapid jab's flattened loop is restored, and decompiler residue that is not code is
  dropped.
- **Animation**: the source's own `.nuanmb` (ADR 0003), with `Rot` scaled by source/host size and
  every track for a bone the host lacks trimmed (`tools/anim-dropin.sh`'s two passes).
- **Motion list**: the host's own list, each ported motion carrying the source's flags, cancel frame
  and intangibility (motion-patch's rule), new motions synthesised; written with motion_lib.

A script that still does not compile is **quarantined** by the build step: named from the
compiler's own error lines, left out, and the character generated again. The report says which.

## What it does not do, and says so

- **Class-3 moves** (a special with its own status machine, or a normal like DK's cargo throw) keep
  the host's move. Rat of Doom's four specials were transcribed by hand for this reason
  (`mod-builder/PLAN.md`, "the hard class"). For each one the builder writes a **transcription
  scaffold** beside the plugin, `out/<id>/scaffold/<slot>_<source>/`: one `.rs` per status the
  source really has, one function per line (pre, main, end... from the decompile's own file list),
  the game's decompiled C inline, and a README of the motions, the source's own constants and the
  params it names (resolved through ParamLabels). The Build report links each one.
- **Articles** a move spawns (projectiles, swords) are stripped: the move ships without its object.
- **Fighter effects** of the source are dropped by default (`sys_*` only, ADR 0002). With the
  **Effects: the sources' own** option they are kept for every source whose effect archive is on
  this machine (`work/effects/arc`, pulled with `tools/arc-fetch.sh`): `tools/build-effects.py`
  merges exactly the named emitter sets into one transplant archive, as Rat of Doom's are.
- **Fighter sounds** of the source are dropped: their banks are not resident on the host.
- **Animations** keep the host's own meshes and helper bones in their bind pose, which can look
  stiff (ears, tails); the hitboxes are where the source's are.

## Checking a change to the generator

```
python -I mod-builder/app/parity.py        # the reference preset against Rat of Doom, box by box
python -I mod-builder/app/selftest.py --build   # 12 random characters: generate and compile in one pass
python -I mod-builder/app/selftest.py --build --seed 23   # another twelve; any seed is a new draw
python -I mod-builder/app/selftest.py --native --seed 5   # six hosts, a random NATIVE special per slot, every option on
```

The target is 0 quarantined scripts. When a seed finds a new script shape, give it a rule in
`generate.sanitize`, not a hand fix: `fit_types` already fits each literal argument of a module
call to the binding's own type, read from skyline-smash's `cpp.rs` at the pinned revision. Seeds
7, 11, 23 and 41 were taken to 0 this way on 2026-10-21 (from 12, 10, 3 and 4).

`parity.py` compares every generated game script of the Rat of Doom preset with the hand-built,
hardware-measured port (31 of 31 match as of 2026-10-21). `selftest.py` puts a random move in every
slot of twelve hosts, so the generator meets script shapes no hand-picked character would; a script
the build has to quarantine is counted and named, and a character that does not compile even then
fails the run. With `--build` it also builds seven fixed characters that use the options together:
native specials with a cloned article and donor params, status remapping, a source's override of a
shared status, instance work kept apart in the source's context, a class-dirty weapon, a source's
resets on common status lines, and the item route. Those options' code is generated only when a
move needs it, so a random draw rarely meets them together. `--native` builds characters whose four specials all run natively,
each chosen at random among those that fit the host: the native path generates code per move (each
line's own signature, the dumped scripts kept as fallbacks), so its moves need a draw of their own.
Its first run found three generator gaps (2026-10-21): lines with arguments (`CheckAttack` takes two
L2CValues), a macro printed bare (`AREA_WIND_2ND_RAD(...)`), and a misprinted hash
(`Hash40::new("virtualguardianb)"`). Later runs found four more: a hash cast to i64 where
`set_int64` takes u64 (Mythra), a lua const where `ATTACK`'s id is u64 (Sonic: a native port keeps
the source's constants), and Rosalina's `use_item` printed in lua order and `wait(false, 1)` with its
lua state printed as a bool.

## Seeing a move before you pick it

The move browser (Moves → any slot) and the Overview's **moveset reel** play a move on its source
fighter's own skeleton with its own animation (`pose.py`): the skeleton from `model.nusktb`, each
frame from the `.nuanmb` decoded by `vendor/ssbh_lib/ssbh_data_json.exe`, every hitbox placed on
the bone it is anchored to (spheres and capsules, coloured by id, launch angle drawn), the body's
hurtboxes from `vl.prc` `hit_data` (blue while intangible), and optionally a grey ghost of the
host's own move for reach. Frames are the frame data's: a box issued at frame N is out on frame N,
as Ultimate Frame Data lists it. FT_MOTION_RATE is shown, not applied, so a move that changes its
rate plays at the animation's own pace.

## Files

| File | |
|---|---|
| `server.py` | the GUI server and JSON API (127.0.0.1 only) |
| `gamedb.py` | the Game Database: every fighter, slot, move and stat, measured from the corpus |
| `catalog.py` | names only: fighters, slots, stat groups, support tiers |
| `generate.py` | a spec -> the mod tree, the plugin crate, the roster row |
| `deploy.py` | FTP to the console: dry run first, nothing deleted, everything verified |
| `pose.py` | a motion posed frame by frame, its hitboxes and hurtboxes on their bones |
| `parity.py` | the reference preset against Rat of Doom's port |
| `selftest.py` | random characters, generated and compiled |
| `web/` | the GUI |

Characters are saved as specs in `work/builder/characters/<id>.json` (a deleted one moves to
`.trash/`); generated output goes to `work/builder/out/<id>/`. Every character's plugin builds into
one shared cargo target, `work/builder/target/`, so the first build compiles the dependencies once
and every later character builds in seconds.
