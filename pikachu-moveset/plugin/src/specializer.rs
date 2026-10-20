//! RAT OF DOOM'S SPECIALIZER SLOTS. Each fighter kind has a table of callbacks that the shared
//! Fighter methods call (pointer at fighter+0xf700, slot k at table + 8k), and Pikachu's are the
//! do-nothing defaults -- so the donors' own callbacks for the moves Rat of Doom borrows never run.
//! These are the call sites of the two that need more than one donor's branch, hooked inline at the
//! point the slot would run, with each donor's port called in turn:
//!
//!   slot 68, the damage handler 0x6310c0 at 0x633f3c (fighter x22, damage message x24):
//!       Little Mac's no-reaction flag (src/cues), Incineroar's counter, cancel total and throw
//!       loss (src/specials/speciallw), and Piranha Plant's ball drop (src/specials/ptooie).
//!   slot 43, the status-change handler 0x62e490 at 0x62f54c (fighter x19):
//!       Little Mac's flag cleared (src/cues), Incineroar's apply / spend / whiff
//!       (src/specials/speciallw), and Dr. Mario's attack multiplier for his d-throw (below).
//!
//!   slot 59, the motion-change handler 0x6407f0 at 0x640b08 (fighter x20, message x19):
//!       Mythra's and Pyra's sword-beam cleanup (below).
//!
//! Slot 36 (attack hit) is hooked whole in src/specials/whip/hit.rs and calls its branches the
//! same way.
//!
//! AND ONE OF PIKACHU'S OWN IS SWITCHED OFF. His table's slot 43 (main 0xf2afa0) is, in full: if
//! the status left is ATTACK_S4, `EffectModule::kill_all(0x8000, true, true)` -- it ends his
//! f-smash's lingering effects. Rat of Doom's f-smash is Little Mac's, whose code does no such
//! thing, so for a Rat of Doom costume the slot returns without running; every other Pikachu keeps
//! it.
use smash::app::{lua_bind::*, *};
use smash::lib::lua_const::*;
use skyline::hooks::InlineCtx;

const DAMAGE_SLOT: usize = 0x633f3c;
/// mov w8, #0xf700 / ldr x0, [x22, x8] / cbz x0, +0x18 / ldr x8, [x0] / ldr x8, [x8, #0x220]
const DAMAGE_SITE: [u32; 5] = [0x529ee008, 0xf8686ac0, 0xb40000c0, 0xf9400008, 0xf9411108];
const STATUS_SLOT: usize = 0x62f54c;
/// mov w8, #0xf700 / ldr x0, [x19, x8] / ldr x21, [sp, #0x18] / cbz x0, +0x14 / ldr x8, [x0] /
/// ldr x8, [x8, #0x158]
const STATUS_SITE: [u32; 6] = [0x529ee008, 0xf8686a60, 0xf9400ff5, 0xb40000a0, 0xf9400008, 0xf940ad08];

/// A Rat of Doom's accessor, from the fighter.
unsafe fn rat(fighter: *const u8) -> Option<*mut BattleObjectModuleAccessor> {
    if fighter.is_null() {
        return None;
    }
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if boma.is_null()
        || utility::get_kind(&mut *boma) != *FIGHTER_KIND_PIKACHU
        || !crate::charaslot::is_rat_costume(boma)
    {
        return None;
    }
    Some(boma)
}

#[skyline::hook(offset = DAMAGE_SLOT, inline)]
unsafe fn damage_slot(ctx: &mut InlineCtx) {
    let msg = ctx.registers[24].x() as *const u8;
    let Some(boma) = rat(ctx.registers[22].x() as *const u8) else {
        return;
    };
    if msg.is_null() {
        return;
    }
    crate::cues::on_damage(boma, msg);
    crate::specials::speciallw::on_damage(boma, msg);
    crate::specials::ptooie::on_damage(boma, msg);
}

#[skyline::hook(offset = STATUS_SLOT, inline)]
unsafe fn status_slot(ctx: &mut InlineCtx) {
    let Some(boma) = rat(ctx.registers[19].x() as *const u8) else {
        return;
    };
    crate::cues::on_status_change(boma);
    crate::specials::speciallw::on_status_change(boma);
    mariod_attack_mul(boma);
}

/// DR. MARIO'S d-throw is the only move of his here. His slot 7 (main 0xcc8f20) turns his vl.prc
/// `param_adjust.attack_point` 22 into a multiplier through the table at 0x453e4c8 (entry 22 =
/// 0.176), and his slot 43 (0xcc9770) applies `AttackModule::set_power_mul_3rd(1.176)` on every
/// status change bar RUN, the guards and the item swings -- THROW included, so his d-throw does
/// 1.176x (2026-10-20, throw-donor audit). The 3rd slot is his alone; Revenge uses the 5th. On Rat of
/// Doom it is 1.176 in THROW with `throw_lw` chosen and 1.0 everywhere else. His param object is
/// unreadable on Pikachu, so the number is carried here.
const MARIOD_ATTACK_MUL: f32 = 1.176;

unsafe fn mariod_attack_mul(boma: *mut BattleObjectModuleAccessor) {
    let d_throw = StatusModule::status_kind(boma) == *FIGHTER_STATUS_KIND_THROW
        && WorkModule::get_int64(boma, *FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND)
            == smash::hash40("throw_lw");
    AttackModule::set_power_mul_3rd(boma, if d_throw { MARIOD_ATTACK_MUL } else { 1.0 });
}

const MOTION_SLOT: usize = 0x640b08;
/// mov w8, #0xf700 / ldr x0, [x20, x8] / cbz x0, +0x18 / ldr x8, [x0] / ldr x8, [x8, #0x1d8]
const MOTION_SITE: [u32; 5] = [0x529ee008, 0xf8686a80, 0xb40000c0, 0xf9400008, 0xf940ed08];

/// THE SWORD BEAMS GO WHEN THE MOTION DOES. Mythra's slot 59 (main 0xa29d50 -> 0xa28bc0) and
/// Pyra's (0xa0cc20 -> 0xa0be00) run on every motion change, and unless the new motion is the one
/// already playing re-entered, they `EffectModule::kill_kind(.., false, true)` their beam kinds --
/// the only cleanup those effects get, since the common end scripts make no effect calls. Rat of
/// Doom has Mythra's dash attack and Pyra's d-air, and an interrupted one left its `_beam_m` alive
/// (2026-10-20, aerial-donor audit). The rest of those slots is their sword article's bookkeeping,
/// which Rat of Doom's merged blade does not have.
const SWORD_BEAMS: [u64; 7] = [
    0x13_2a45_f64d, // elight_sword_beam_s
    0x13_d04a_cb2e, // elight_sword_beam_m
    0x13_a74d_fbb8, // elight_sword_beam_l
    0x13_57c5_d53b, // eflame_sword_beam_s
    0x13_adca_e858, // eflame_sword_beam_m
    0x14_7fc8_ad23, // eflame_sword_beam_m2
    0x13_dacd_d8ce, // eflame_sword_beam_l
];

#[skyline::hook(offset = MOTION_SLOT, inline)]
unsafe fn motion_slot(ctx: &mut InlineCtx) {
    let msg = ctx.registers[19].x() as *const u8;
    let Some(boma) = rat(ctx.registers[20].x() as *const u8) else {
        return;
    };
    if msg.is_null() {
        return;
    }
    let motion = *(msg.add(0x10) as *const u64) & 0xff_ffff_ffff;
    let reentry = MotionModule::motion_kind(boma) & 0xff_ffff_ffff == motion && *msg.add(0x28) != 0;
    if reentry {
        return;
    }
    for beam in SWORD_BEAMS {
        EffectModule::kill_kind(boma, smash::phx::Hash40 { hash: beam }, false, true);
    }
}

const PIKACHU_STATUS: usize = 0xf2afa0;
const PIKACHU_STATUS_HEAD: [u32; 6] = [0xf81e0ff3, 0xa9017bfd, 0x910043fd, 0xf9401033, 0x2a1f03e1, 0xf9402260];

#[skyline::hook(offset = PIKACHU_STATUS)]
unsafe fn pikachu_status_slot(specializer: *mut u8, fighter: *mut u8) {
    if rat(fighter as *const u8).is_some() {
        return;
    }
    call_original!(specializer, fighter)
}

unsafe fn site_ok(name: &str, at: usize, words: &[u32]) -> bool {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let code = (text + at) as *const u32;
    let got: Vec<u32> = (0..words.len()).map(|i| *code.add(i)).collect();
    if got.as_slice() != words {
        crate::telemetry::sink::diag(format!(
            "[rat] SPECIALIZER {name} not armed: main+{at:#x} is {got:08x?}, 13.0.5 has {words:08x?}"
        ));
        return false;
    }
    true
}

pub fn install() {
    unsafe {
        if site_ok("slot 68", DAMAGE_SLOT, &DAMAGE_SITE) {
            skyline::install_hook!(damage_slot);
            crate::telemetry::sink::diag(format!("[rat] SPECIALIZER slot 68 (damage) armed at main+{DAMAGE_SLOT:#x}"));
        }
        if site_ok("slot 59", MOTION_SLOT, &MOTION_SITE) {
            skyline::install_hook!(motion_slot);
            crate::telemetry::sink::diag(format!("[rat] SPECIALIZER slot 59 (motion change) armed at main+{MOTION_SLOT:#x}"));
        }
        if site_ok("Pikachu's slot 43", PIKACHU_STATUS, &PIKACHU_STATUS_HEAD) {
            skyline::install_hook!(pikachu_status_slot);
            crate::telemetry::sink::diag(format!(
                "[rat] SPECIALIZER Pikachu's slot 43 (main+{PIKACHU_STATUS:#x}, f-smash effect kill) skipped for Rat of Doom"
            ));
        }
        if site_ok("slot 43", STATUS_SLOT, &STATUS_SITE) {
            skyline::install_hook!(status_slot);
            crate::telemetry::sink::diag(format!("[rat] SPECIALIZER slot 43 (status change) armed at main+{STATUS_SLOT:#x}"));
        }
    }
}
