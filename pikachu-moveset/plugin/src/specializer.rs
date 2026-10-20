//! RAT OF DOOM'S SPECIALIZER SLOTS. Each fighter kind has a table of callbacks that the shared
//! Fighter methods call (pointer at fighter+0xf700, slot k at table + 8k), and Pikachu's are the
//! do-nothing defaults -- so the donors' own callbacks for the moves Rat of Doom borrows never run.
//! These are the call sites of the two that need more than one donor's branch, hooked inline at the
//! point the slot would run, with each donor's port called in turn:
//!
//!   slot 68, the damage handler 0x6310c0 at 0x633f3c (fighter x22, damage message x24):
//!       Little Mac's no-reaction flag (src/cues) and Incineroar's counter, cancel total and throw
//!       loss (src/specials/speciallw).
//!   slot 43, the status-change handler 0x62e490 at 0x62f54c (fighter x19):
//!       Little Mac's flag cleared (src/cues) and Incineroar's apply / spend / whiff
//!       (src/specials/speciallw).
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
}

#[skyline::hook(offset = STATUS_SLOT, inline)]
unsafe fn status_slot(ctx: &mut InlineCtx) {
    let Some(boma) = rat(ctx.registers[19].x() as *const u8) else {
        return;
    };
    crate::cues::on_status_change(boma);
    crate::specials::speciallw::on_status_change(boma);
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
