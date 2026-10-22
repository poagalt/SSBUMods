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

## Using it (2026-10-21 redesign)

The app is written for someone who has never modded. It says what each move will do in words: it
works, it works using parts not yet tested on a console, it only partly comes over (and what
doesn't), or it can't come over yet and the body's own move plays. No classes, tiers or status
names on the main screens; those live under **Technical details** and **Advanced**.

* **Look**: name, colour, how many colours, and the body. The internal name and costume slots are
  under Advanced.
* **Moves**: a card per slot. Each move's verdict comes from the server (`/api/fits` for specials,
  cached under `work/builder/fits/`; `trouble.py`'s scan for moves that lose hitboxes). The move
  options are under Advanced move options. New fighters start with every option on.
* **Stats**: each trait (weight, size, running, jumps, air speed, falling, landing lag, shield, jab,
  smash charge, dodges) works like a fighter you pick, or one fighter for everything. Each bar runs
  from the lowest fighter to the highest, both named. Size is a slider over the body's own size,
  because the game's size value is each model's own multiplier. Every field is under Advanced stats.
* **Make mod** (also the top bar, or M): pick fighters, get one folder laid out like the SD card
  (`export.py`), plus a zip of it. The step-by-step build, the console over Wi-Fi, and the generated
  files are under Advanced.

```
python -I mod-builder/app/export.py <id>... [--name "Mod name"]   # the same from the command line
python -I mod-builder/app/trouble.py scan                           # re-measure moves that lose hitboxes
```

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

- **Specials that can't run on the body** keep the host's. A special runs its own fighter's compiled
  code when it qualifies (`mod-builder/ANY-MOVE.md`); the ones that don't (grabs, fighter systems,
  items beyond the Links' bombs, projectiles that make projectiles, form switches) say why in the
  move browser. For each the builder still writes a **transcription scaffold**,
  `out/<id>/scaffold/<slot>_<source>/`, one `.rs` per status with the decompiled code inline.
- **Moves that depend on their own fighter** (Steve's tool material, Min Min's ARMS, Robin's Levin
  Sword, Inkling's ink...) lose the hitboxes that sit inside those branches: `trouble.py` measures
  it, the GUI marks them "partly", and `mod-builder/TROUBLE-MOVES.md` is the report.
- **Projectiles** come along when they can be cloned (`generate.article_plan`); their files come from
  the game (Make mod, Projectile and effect files).
- **Fighter effects** come along with "each move's own effects" for every fighter whose effect
  archive is on this machine (`work/effects/arc`), merged into one transplant archive by
  `tools/build-effects.py`; the rest use the game's shared sparks.
- **Fighter sounds** of the source are dropped: their banks are not resident on the host.
- **Animations** keep the host's own meshes and helper bones in their bind pose, which can look
  stiff (ears, tails); the hitboxes are where the source's are.
- **One game version.** Everything is built for Smash 13.0.5. Support for other versions is a to-do
  (`mod-builder/ANY-MOVE.md`, "Version").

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
