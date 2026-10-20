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
//     sound script 0x1aceca0059, which plays vc_littlemac_damage02 -- NOT PORTED: Rat of Doom
//     keeps Pikachu's voice (tools/sound-map.tsv), and which label of his is the equivalent grunt
//     has not been checked.
//   * slot 43, main 0xc45f80, from 0x62e490 on a status change: lowers the flag.
//   * slot 36, main 0xc456a0, from the attack-hit handler 0x627880: a smash attack (ATTACK_S4,
//     _LW4, _HI4) that connects for damage on a fighter (record +0x2f == 1) with the flag up calls
//     main 0x696720(boma, record, FIGHTER_KIND_LITTLEMAC, param_attack4, 1, 0, 0, 0, 0).
//
// The flag lives here, per entry, not on Pikachu's instance work (0x200000EC is in his own id
// space), and holds the status it was raised in: a status change lowers it by no longer matching,
// and the frame line lowers it outright so a later return to the same status finds it down.
use {
    smash::{
        lua2cpp::*,
        app::{lua_bind::*, *},
        lib::lua_const::*,
    },
    smashline::{*, Priority::*},
    skyline::hooks::InlineCtx,
};

/// Slot 68's call site in the damage handler, where the fighter is in x22 and the message in x24.
const DAMAGE_SLOT: usize = 0x633f3c;
/// 13.0.5's words there: mov w8, #0xf700 / ldr x0, [x22, x8] / cbz x0, +0x18 / ldr x8, [x0] /
/// ldr x8, [x8, #0x220].
const SITE: [u32; 5] = [0x529ee008, 0xf8686ac0, 0xb40000c0, 0xf9400008, 0xf9411108];

const DOWN: i32 = -1;
/// FLAG_NO_REACTION_HIT: the status it was raised in, or DOWN.
static mut NO_REACTION_HIT: [i32; 8] = [DOWN; 8];

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    let e = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize;
    if e >= 8 { 0 } else { e }
}

unsafe fn is_smash_attack(status: i32) -> bool {
    status == *FIGHTER_STATUS_KIND_ATTACK_S4
        || status == *FIGHTER_STATUS_KIND_ATTACK_LW4
        || status == *FIGHTER_STATUS_KIND_ATTACK_HI4
}

/// Slot 68's flag, at the point in the damage handler his slot runs.
#[skyline::hook(offset = DAMAGE_SLOT, inline)]
unsafe fn damage_slot(ctx: &mut InlineCtx) {
    let fighter = ctx.registers[22].x() as *const u8;
    let msg = ctx.registers[24].x() as *const u8;
    if fighter.is_null() || msg.is_null() {
        return;
    }
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if boma.is_null()
        || utility::get_kind(&mut *boma) != *FIGHTER_KIND_PIKACHU
        || !crate::charaslot::is_rat_costume(boma)
    {
        return;
    }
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
    crate::telemetry::sink::diag(format!(
        "[rat] CUE p{entry} took {damage:.1}% with no reaction in {status:#x} -- FLAG_NO_REACTION_HIT{}",
        if is_smash_attack(status) { ", in a smash attack" } else { "" }
    ));
}

/// Slot 36's smash-attack branch. `damage` is the message's own (+0xc); his slot is handed it after
/// the attacker's and victim's multipliers (0x406e20), which changes its size, not its sign, unless
/// a multiplier is 0.
pub unsafe fn armored_smash_hit(boma: *mut BattleObjectModuleAccessor, msg: *const u8, rec: *const u8) {
    let entry = entry_of(boma);
    let status = StatusModule::status_kind(boma);
    if !is_smash_attack(status) || NO_REACTION_HIT[entry] != status {
        return;
    }
    let damage = *(msg.add(0xc) as *const f32);
    if !(damage > 0.0) || *rec.add(0x2f) != 1 {
        return;
    }
    crate::critical::request(boma, rec, &crate::critical::LITTLEMAC_ATTACK4, "armored smash attack");
}

/// Slot 43's half: down once the status it was raised in is over.
unsafe extern "C" fn pikachu_cue_frame(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    if NO_REACTION_HIT[entry] != DOWN && NO_REACTION_HIT[entry] != StatusModule::status_kind(boma) {
        NO_REACTION_HIT[entry] = DOWN;
    }
}

pub fn install() {
    crate::charaslot::agent("pikachu")
        .on_line(Main, pikachu_cue_frame)
        .install();
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let code = (text + DAMAGE_SLOT) as *const u32;
        let got: Vec<u32> = (0..SITE.len()).map(|i| *code.add(i)).collect();
        if got.as_slice() != SITE {
            crate::telemetry::sink::diag(format!(
                "[rat] CUE armor flag not armed: main+{DAMAGE_SLOT:#x} is {got:08x?}, 13.0.5 has {SITE:08x?}"
            ));
            return;
        }
        skyline::install_hook!(damage_slot);
        crate::telemetry::sink::diag(format!(
            "[rat] CUE armor flag armed at main+{DAMAGE_SLOT:#x}: Little Mac's slot-68 test"
        ));
    }
}
