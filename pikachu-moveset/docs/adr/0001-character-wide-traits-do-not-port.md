# Character-wide traits do not port with a move

The parity contract says a ported move copies its source's frame data, damage, reach and
non-hitbox properties verbatim. But some of those properties belong to the source *fighter*
rather than to the move: K. Rool's belly armor appears across most of his moveset because he
has a belly, not because his down air is special. Porting it would smuggle a K. Rool passive
onto a character that has no belly, and the same logic would drag in Terry's special-cancel
system, Cloud's Limit gauge and Mythra's Foresight.

**Decision:** properties specific to a single move port; properties the source fighter carries
across their moveset do not.

## Consequences

- K. Rool's down air ships **without** belly armor.
- Little Mac's forward smash super armor is an **explicit exception** — it is arguably a Mac-wide
  trait (all his smashes have it), but the brief names it directly, so it ports.
- Terry's "special cancellable" property is a Terry system mechanic and is expected to be
  excluded, pending confirmation.
- Move-specific intangibility windows (Terry's f-tilt leg intangibility, Fox's u-smash) still
  port — these are per-move script data across the whole cast, not passives.

## Decisions recorded 2026-10-20 (the deep per-move audit's questions, answered by the user)

- **Bowser's Tough Guy** (his slot 7's no-reaction mode at reaction 19.0) is left out of the
  get-up and trip attacks. It is the K. Rool case: a passive of the fighter, not of the moves.
- **Every roll is Pikachu's own** -- spot dodge, forward roll and back roll: animation, scripts,
  motion entry and timing. The spot dodge and back roll went fully Fox's for one build first; after
  playing it the user chose Pikachu's for all three. Only the air dodges stay Fox's.
- **The smash-charge scale** (`attack_4_hold_scale`, Pikachu 0.8) is taken from the smashes'
  donors (all 1.0), so it is treated as a property of the moves. The game applies one value per
  fighter at match setup; `plugin/src/holdscale.rs` answers that read with the donors' value and
  refuses to install if the donors ever disagree.
- **A Revenge-boosted f-smash that lands through Little Mac's super armor** takes Little Mac's
  zoom, not Revenge's -- a combination neither donor can produce natively.
