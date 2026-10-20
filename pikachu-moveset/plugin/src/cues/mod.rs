// THE ARMORED SMASH: Little Mac's critical-hit zoom when a smash attack lands after its armor took
// a hit, for the smash attacks Rat of Doom has from him.
//
// The asks: "the screen effects for a little mac fsmash landing when super armor triggered", "a
// zoomed in blue screen, like the red kill screen but blue", and (10-19) "this same zoom effect
// occurs when little mac lands a smash attack through super armor activation". An earlier round
// took it for the finish camera and left only a detector here. It is the critical-hit cut-in,
// FighterCutInManager's type 3 -- the same request a Revenge-boosted lariat makes (src/critical.rs).
//
// None of it is in the littlemac NRO or his scripts (his f-smash script only switches
// DAMAGE_NO_REACTION_MODE on and off). It is three callbacks in his per-kind specializer table
// (13.0.5 main, table at 0x4fda190), each reached through a shared Fighter method:
//
//   * slot 68, main 0xc45d70, from the damage handler 0x6310c0 at 0x633f3c, with the damage
//     message (DamageInfo at [msg+0x10], its damage at +4). A hit that does damage while his
//     no-reaction mode is perfect, or that `DamageModule::check_no_reaction` passes, raises
//     FLAG_NO_REACTION_HIT (his instance flag 0x200000EC). In a smash attack it also runs his
//     sound script 0x1aceca0059: PLAY_SE(vc_littlemac_damage02), SET_PLAY_INHIVIT(.., 5). Rat of
//     Doom keeps Pikachu's voice (tools/sound-map.tsv), so the grunt is Pikachu's own
//     vc_pikachu_damage02 -- the same number of the same set; Pikachu has damage01 and 02.
//   * slot 43, main 0xc45f80, from 0x62e490 on a status change: lowers the flag.
//   * slot 36, main 0xc456a0, from the attack-hit handler 0x627880: a smash attack (ATTACK_S4,
//     _LW4, _HI4) that connects for damage on a fighter (record +0x2f == 1) with the flag up calls
//     main 0x696720(boma, record, FIGHTER_KIND_LITTLEMAC, param_attack4, 1, 0, 0, 0, 0).
//
// HIS SMASH ATTACKS ARE ALL THREE, RAT OF DOOM'S F-SMASH ONLY. The up and down smashes here are
// Fox's and Game & Watch's, whose own code has none of this, so the smash-attack test is
// ATTACK_S4 alone.
//
// The flag lives here, per entry, not on Pikachu's instance work (0x200000EC is in his own id
// space). Slots 68 and 43 run from src/specializer.rs's hooks at their call sites, as his do; the
// flag also holds the status it was raised in, so a hit can never read one raised elsewhere.
use smash::{
    app::{lua_bind::*, *},
    lib::lua_const::*,
};

const DOWN: i32 = -1;
/// FLAG_NO_REACTION_HIT: the status it was raised in, or DOWN.
static mut NO_REACTION_HIT: [i32; 8] = [DOWN; 8];

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    let e = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize;
    if e >= 8 { 0 } else { e }
}

/// His smash attack on Rat of Doom: the f-smash.
unsafe fn is_smash_attack(status: i32) -> bool {
    status == *FIGHTER_STATUS_KIND_ATTACK_S4
}

/// vc_pikachu_damage02, for his vc_littlemac_damage02.
const ARMOR_VOICE: u64 = 0x13_db1c_ec3b;

/// Slot 68 (0xc45d70), for a damage message.
pub unsafe fn on_damage(boma: *mut BattleObjectModuleAccessor, msg: *const u8) {
    let info = *(msg.add(0x10) as *const *const u8);
    if info.is_null() {
        return;
    }
    let damage = *(info.add(4) as *const f32);
    if !(damage > 0.0) {
        return;
    }
    if !DamageModule::is_no_reaction_mode_perfect(boma)
        && DamageModule::check_no_reaction(boma, info as *const smash::app::DamageInfo) & 1 == 0
    {
        return;
    }
    let entry = entry_of(boma);
    let status = StatusModule::status_kind(boma);
    NO_REACTION_HIT[entry] = status;
    if is_smash_attack(status) {
        // His sound script, as sv_animcmd::PLAY_SE and SET_PLAY_INHIVIT make the calls
        // (SoundModule vtable +0xa8 with 1, 0, 0, 0, 0; +0x258 with 5).
        let voice = smash::phx::Hash40 { hash: ARMOR_VOICE };
        SoundModule::play_se(boma, voice, true, false, false, false, smash::app::enSEType(0));
        SoundModule::set_play_inhivit(boma, voice, 5);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] CUE p{entry} took {damage:.1}% with no reaction in {status:#x} -- FLAG_NO_REACTION_HIT{}",
        if is_smash_attack(status) { ", in a smash attack" } else { "" }
    ));
}

/// Slot 43 (0xc45f80): the flag is lowered on every status change.
pub unsafe fn on_status_change(boma: *mut BattleObjectModuleAccessor) {
    NO_REACTION_HIT[entry_of(boma)] = DOWN;
}

/// Slot 36's smash-attack branch. `damage` is the message's own (+0xc); his slot is handed it after
/// the attacker's and victim's multipliers (0x406e20), which changes its size, not its sign, unless
/// a multiplier is 0.
/// True when it asked for the zoom, so the caller can let it take precedence.
pub unsafe fn armored_smash_hit(boma: *mut BattleObjectModuleAccessor, msg: *const u8, rec: *const u8) -> bool {
    let entry = entry_of(boma);
    let status = StatusModule::status_kind(boma);
    if !is_smash_attack(status) || NO_REACTION_HIT[entry] != status {
        return false;
    }
    let damage = *(msg.add(0xc) as *const f32);
    if !(damage > 0.0) || *rec.add(0x2f) != 1 {
        return false;
    }
    crate::critical::request(boma, rec, &crate::critical::LITTLEMAC_ATTACK4, "armored smash attack");
    true
}
