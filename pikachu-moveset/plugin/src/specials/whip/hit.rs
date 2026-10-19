//! AFTER THE FOLLOW-UP CONNECTS: Incineroar's three callbacks, run for a Rat of Doom.
//!
//! The native recording (`work/pt18.log`) shows what a connecting lariat does to Mario, and the
//! port did none of it:
//!
//!     lariat f8   victim RETURN   off=-0.10           the hit
//!     lariat f9   victim 0x17a    off=+3.07 vy=+3.44  SWING_GAOGAEN_LARIAT: riding the arm
//!     lariat f13  victim 0x17a    off=+11.06 vy=+8.24 TRACE mario1 st=0x17a LinkModule::unlink
//!     lariat f14  victim 0x49     DAMAGE_FLY
//!
//! The port's victim went straight to DAMAGE_FLY on the frame of the hit, launched from where they
//! stood. Natively they are pinned to the captor's `throw` joint (their own 0x17a main calls
//! `set_model_constraint_pos_ort(LINK_NO_CAPTURE, "rot", "throw", ..)`) until frame 14, which is
//! the ACMD's DAMAGE_CUT.
//!
//! None of that is in the gaogaen NRO. It is three callbacks in his per-kind specializer table
//! (13.0.5 main, table at 0x4fbe300), each reached through a shared Fighter method that every
//! fighter runs, so the slot that Incineroar overrides is a no-op stub for Pikachu:
//!
//!   * slot 36, main 0xab9970, from the fighter's attack-hit handler 0x627880 (record [msg+0x10],
//!     target id +0x24). In SHOULDER / LARIAT / FAILURE, when the hit is on SWING_THROWN_FIGHTER:
//!     raise FLAG_HIT, and for the lariat, `CameraModule::req_quake(CAMERA_QUAKE_KIND_L)`.
//!   * slot 41, main 0xab9c50, from the dispatcher 0x627e10. In the same three statuses, once
//!     (SEND_HIT_EVENT): relink link 0 to the victim and `send_event_parents(0, ..)` the
//!     follow-up's event -- 0x1d7c6a7139 shoulder, 0x1b7d868a75 lariat, 0x1c0623dca6 failure --
//!     which the victim's own link handler (main 0x635390 -> 0x637e74 for the lariat) turns into
//!     their SWING_GAOGAEN_* status; then raise SEND_HIT_EVENT and set status ints 0x1100000a
//!     (the victim), 0x1100000b and 0x1100000c (0).
//!   * slot 19, main 0xab8f30, the last call of the per-frame method 0x61a0a0. In the same three,
//!     with FLAG_HIT up, once DAMAGE_CUT is raised and `SlowModule::frame(1)` has run out: if we
//!     still hold the victim's link 0, `AttackModule::set_absolute_lr(0)`,
//!     `send_event_parents(0, 0x18483a0624)` and unlink; then lower FLAG_HIT and DAMAGE_CUT.
//!
//! Each hook lets the original run unchanged and then makes his test, in the same place in the
//! frame that his slot runs. Everything after the events is the VICTIM's native code; nothing here
//! moves or launches anybody.
//!
//! AND SLOT 36'S REVENGE BRANCH, the critical-hit zoom. Last thing in 0xab9970: with Revenge's
//! boost stored (his instance flag 0x200000E8), a hit from a smash attack (ATTACK_S4, _LW4, _HI4)
//! or the lariat calls main 0x696720(boma, record, FIGHTER_KIND_GAOGAEN, param object, 1, 0, 0, 0,
//! 0), with `param_special_lw` for the smashes and `param_special_s` for the lariat (and
//! `param_special_hi` for Cross Chop's bound, which Rat of Doom does not have). That helper decides
//! from the record whether the hit earns the zoom (0x695f20) and reads critical_frame and the other
//! six out of FighterParamAccessor2's table FOR THE KIND IT IS GIVEN -- a direct table read, which
//! src/params cannot answer, and Incineroar's table is not even loaded in a match he is not in. So
//! the call here passes PIKACHU's kind, and tools/gen-vlprc.sh adds Incineroar's seven keys to
//! Pikachu's own two objects. The boost test is the port's (`speciallw::boost_active`), since the
//! port keeps the boost in its own state rather than on his instance flag.
use smash::app::{lua_bind::*, *};
use smash::lib::lua_const::*;
use smash::phx::Hash40;

use super::super::status::*;
use super::state;

const ATTACK_HIT: usize = 0x627880;
const ATTACK_HIT_HEAD: [u32; 6] = [0xd10243ff, 0xfd0013e8, 0xa9036ffc, 0xa90467fa, 0xa9055ff8, 0xa90657f6];
const HIT_EVENT: usize = 0x627e10;
const HIT_EVENT_HEAD: [u32; 6] = [0x529ee008, 0xaa0103e2, 0xaa0003e1, 0xf8686800, 0xb4000080, 0xf9400008];
const FRAME: usize = 0x61a0a0;
const FRAME_HEAD: [u32; 6] = [0xd10143ff, 0xf9000bf7, 0xa90257f6, 0xa9034ff4, 0xa9047bfd, 0x910103fd];
/// The critical-hit helper slot 36 calls, and its first six words.
const CRITICAL: usize = 0x696720;
const CRITICAL_HEAD: [u32; 6] = [0xd101c3ff, 0xa9016ffc, 0xa90267fa, 0xa9035ff8, 0xa90457f6, 0xa9054ff4];
static mut CRITICAL_OK: bool = false;

/// The release event slot 19 sends, main 0xab90a0.
const RELEASE_EVENT: u64 = 0x18_483a_0624;
/// Status ints slot 41 writes. Unnamed for these statuses in the constant table.
const INT_HIT_OBJECT: i32 = 0x1100_000a;
const INT_HIT_B: i32 = 0x1100_000b;
const INT_HIT_C: i32 = 0x1100_000c;

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize
}

/// A Rat of Doom's accessor.
unsafe fn rat(fighter: *mut u8) -> Option<*mut BattleObjectModuleAccessor> {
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

/// A Rat of Doom in one of the three follow-ups, and that follow-up's hit event.
unsafe fn followup(fighter: *mut u8) -> Option<(*mut BattleObjectModuleAccessor, i32, u64)> {
    let boma = rat(fighter)?;
    let status = StatusModule::status_kind(boma);
    let event = if status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER {
        0x1d_7c6a_7139
    } else if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        0x1b_7d86_8a75
    } else if status == RAT_STATUS_KIND_SPECIAL_S_FAILURE {
        0x1c_0623_dca6
    } else {
        return None;
    };
    Some((boma, status, event))
}

/// The victim we hold, if they are still a live fighter -- his `get_battle_object_from_id` plus the
/// object's own validity and category tests, through the port's one sanctioned accessor.
unsafe fn held_victim(boma: *mut BattleObjectModuleAccessor) -> Option<(u32, *mut BattleObjectModuleAccessor)> {
    let id = state::swing_thrown_fighter(entry_of(boma));
    if id == *BATTLE_OBJECT_ID_INVALID as u32
        || !sv_battle_object::is_active(id)
        || sv_battle_object::category(id) != *BATTLE_OBJECT_CATEGORY_FIGHTER
    {
        return None;
    }
    crate::victim::boma(id).map(|vb| (id, vb))
}

unsafe fn victim_off(boma: *mut BattleObjectModuleAccessor, vb: *mut BattleObjectModuleAccessor) -> f32 {
    (PostureModule::pos_x(vb) - PostureModule::pos_x(boma)) * PostureModule::lr(boma)
}

/// Slot 36: the follow-up branch, then the Revenge branch, in his order.
#[skyline::hook(offset = ATTACK_HIT)]
unsafe fn fighter_attack_hit(fighter: *mut u8, msg: *mut u8, a2: u64, a3: u64) -> u64 {
    let ret = call_original!(fighter, msg, a2, a3);
    if msg.is_null() {
        return ret;
    }
    let rec = *(msg.add(0x10) as *const *const u8);
    if rec.is_null() {
        return ret;
    }
    followup_hit(fighter, rec);
    if let Some(boma) = rat(fighter) {
        revenge_critical(boma, rec);
    }
    ret
}

unsafe fn followup_hit(fighter: *mut u8, rec: *const u8) {
    let Some((boma, status, _)) = followup(fighter) else {
        return;
    };
    let target = *(rec.add(0x24) as *const u32);
    let held = state::swing_thrown_fighter(entry_of(boma));
    if held == *BATTLE_OBJECT_ID_INVALID as u32 || held != target {
        return;
    }
    WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_HIT);
    if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        CameraModule::req_quake(boma, *CAMERA_QUAKE_KIND_L);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP-HIT p{} attack hit the held victim {target:#x} in {status:#x} on motion frame {:.1} -- FLAG_HIT{}",
        entry_of(boma),
        MotionModule::frame(boma),
        if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT { ", quake L" } else { "" }
    ));
}

/// Slot 36's tail: a Revenge-boosted smash attack or lariat asks for the critical-hit zoom.
unsafe fn revenge_critical(boma: *mut BattleObjectModuleAccessor, rec: *const u8) {
    if !CRITICAL_OK || !crate::specials::speciallw::boost_active(entry_of(boma)) {
        return;
    }
    let status = StatusModule::status_kind(boma);
    let object = if status == *FIGHTER_STATUS_KIND_ATTACK_S4
        || status == *FIGHTER_STATUS_KIND_ATTACK_LW4
        || status == *FIGHTER_STATUS_KIND_ATTACK_HI4
    {
        smash::hash40("param_special_lw")
    } else if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        smash::hash40("param_special_s")
    } else {
        return;
    };
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let critical: extern "C" fn(*mut BattleObjectModuleAccessor, *const u8, i32, u64, u64, i64, u64, u64, u8) -> u32 =
        std::mem::transmute(text + CRITICAL);
    let zoomed = critical(boma, rec, *FIGHTER_KIND_PIKACHU, object, 1, 0, 0, 0, 0) & 1 != 0;
    crate::telemetry::sink::diag(format!(
        "[rat] REVENGE-CRITICAL p{} boosted hit on {:#x} from {status:#x} ({}) -- {}",
        entry_of(boma),
        *(rec.add(0x24) as *const u32),
        if object == smash::hash40("param_special_s") { "param_special_s" } else { "param_special_lw" },
        if zoomed { "critical zoom" } else { "no zoom (the helper's own test said no)" }
    ));
}

/// Slot 41's body, after the base it calls first.
#[skyline::hook(offset = HIT_EVENT)]
unsafe fn fighter_hit_event(fighter: *mut u8, arg: *mut u8, a2: u64, a3: u64) -> u64 {
    let ret = call_original!(fighter, arg, a2, a3);
    let Some((boma, status, event)) = followup(fighter) else {
        return ret;
    };
    if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SEND_HIT_EVENT) {
        return ret;
    }
    let Some((them, vb)) = held_victim(boma) else {
        return ret;
    };
    let link = *LINK_NO_CAPTURE;
    if LinkModule::is_link(boma, link) {
        LinkModule::unlink(boma, link);
    }
    if LinkModule::link(boma, link, them) == 0 {
        return ret;
    }
    LinkModule::send_event_parents(boma, link, Hash40 { hash: event });
    WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SEND_HIT_EVENT);
    WorkModule::set_int(boma, them as i32, INT_HIT_OBJECT);
    WorkModule::set_int(boma, 0, INT_HIT_B);
    WorkModule::set_int(boma, 0, INT_HIT_C);
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP-HIT p{} sent {event:#x} to {them:#x} from {status:#x} on motion frame {:.1}; victim now {:#x} at off={:.2}",
        entry_of(boma),
        MotionModule::frame(boma),
        StatusModule::status_kind(vb),
        victim_off(boma, vb)
    ));
    ret
}

/// Slot 19's follow-up branch, after the per-frame method it ends.
#[skyline::hook(offset = FRAME)]
unsafe fn fighter_frame(fighter: *mut u8, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret = call_original!(fighter, a1, a2, a3);
    let Some((boma, status, _)) = followup(fighter) else {
        return ret;
    };
    if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_HIT) {
        return ret;
    }
    let Some((them, vb)) = held_victim(boma) else {
        return ret;
    };
    if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_DAMAGE_CUT)
        || SlowModule::frame(boma, 1) as i32 > 0
    {
        return ret;
    }
    let link = *LINK_NO_CAPTURE;
    let me = (*boma).battle_object_id;
    let released = LinkModule::is_link(boma, link)
        && LinkModule::get_parent_id(vb, link, true) as u32 == me;
    if released {
        AttackModule::set_absolute_lr(boma, 0);
        LinkModule::send_event_parents(boma, link, Hash40 { hash: RELEASE_EVENT });
        LinkModule::unlink(boma, link);
    }
    WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_HIT);
    WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_DAMAGE_CUT);
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP-HIT p{} DAMAGE_CUT in {status:#x} on motion frame {:.1}: {} {them:#x} (victim {:#x} at off={:.2})",
        entry_of(boma),
        MotionModule::frame(boma),
        if released { "released" } else { "no longer held by us, flags lowered for" },
        StatusModule::status_kind(vb),
        victim_off(boma, vb)
    ));
    ret
}

unsafe fn verified(at: usize, head: &[u32; 6]) -> bool {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let code = (text + at) as *const u32;
    let got: Vec<u32> = (0..head.len()).map(|i| *code.add(i)).collect();
    if got.as_slice() != head {
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP-HIT not installed: main+{at:#x} is {got:08x?}, 13.0.5 has {head:08x?}"
        ));
        return false;
    }
    true
}

/// All three or none: a pin with no release would leave the victim on the arm.
pub(super) fn install() {
    unsafe {
        if !(verified(ATTACK_HIT, &ATTACK_HIT_HEAD) && verified(HIT_EVENT, &HIT_EVENT_HEAD) && verified(FRAME, &FRAME_HEAD)) {
            return;
        }
        skyline::install_hooks!(fighter_attack_hit, fighter_hit_event, fighter_frame);
        CRITICAL_OK = verified(CRITICAL, &CRITICAL_HEAD);
        crate::telemetry::sink::diag(
            "[rat] WHIP-HIT armed: the follow-ups' hit, hit event and DAMAGE_CUT release are Incineroar's".into(),
        );
    }
}
