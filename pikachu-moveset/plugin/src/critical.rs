//! THE CRITICAL-HIT ZOOM: the slow motion and zoom when a Revenge-boosted smash attack or lariat
//! connects, and when a smash attack connects after its armor took a hit (Little Mac's). Asked for
//! the way the game asks, with the donor's own numbers.
//!
//! Both donors make the same call from their attack-hit callback (specializer slot 36): main
//! 0x696720(boma, record, kind, param object, 1, 0, 0, 0, 0). It tests the record -- a hit on a
//! fighter, on a hurtbox whose hit status is normal -- and its body (0x695f20) reads eight numbers,
//! critical_frame, _slow_rate, _zoom_rate, _zoom_in_frame, _camera_offset_x, _camera_offset_y,
//! _1_on_1 and _bg_only_frame, builds the request (0x6ad9b0) and hands it to the
//! FighterCutInManager as cut-in type 3 (0x6a7100).
//!
//! WHY NOT WITH PIKACHU'S KIND, which the first build passed (10-19, no zoom on hardware although
//! the helper returned 1). With a fighter kind the body reads the numbers from that kind's
//! FighterParamAccessor2 param object, and those objects are COMPILED against the fighter's own
//! schema: each key lookup is a generated `if (key == hash)` switch (Little Mac's param_attack4
//! struct: main 0x869ed0), and a key outside the schema returns the null handle 0x523cba0, whose
//! int and float getters return 0. Pikachu's schema has no critical_* keys, so all eight read 0,
//! and the manager drops a request whose zoom-in frame is below 1 (0x6a7148) -- after 0x695f20 has
//! already returned 1. Keys added to his vl.prc cannot reach a compiled schema, and the donors'
//! own objects exist only in a match they are in.
//!
//! SO THE CALL GOES THROUGH THE HELPER'S OTHER BRANCH. With kind -1 the body reads the same eight
//! numbers from fixed slots of the common block, `*(FighterParamAccessor2 + 0x50) + 0xe30` (the
//! slots main 0x627d84's generic call uses), and from the read on it is the same code: the same
//! request builder, the same manager call. This puts the donor's numbers in those slots for the
//! length of the call and puts the originals back. The numbers are the donors' own, from
//! extracted/fighter/<donor>/param/vl.prc at list index 0, the index the call reads.
use smash::app::{lua_bind::*, *};
use smash::lib::lua_const::*;

/// The critical-hit helper both donors call, and its first six words.
const HELPER: usize = 0x696720;
const HELPER_HEAD: [u32; 6] = [0xd101c3ff, 0xa9016ffc, 0xa90267fa, 0xa9035ff8, 0xa90457f6, 0xa9054ff4];
/// The common block's pointer in FighterParamAccessor2, and the eight slots in it (0x695f20 at
/// 0x6961ec..0x6965bc: frame +0xe30, slow rate +0xe34 (an int), zoom rate +0xe38, zoom-in frame
/// +0xe3c, camera offset +0xe40/+0xe44, 1-on-1 +0xe48, bg-only frame +0xe4c).
const COMMON: usize = 0x50;
const SLOTS: usize = 0xe30;
/// FighterCutInManager's current cut-in type, which a taken request sets (0x6a7100, `+0xbc`).
const CUT_IN_TYPE: usize = 0xbc;
const CUT_IN_CRITICAL: i32 = 3;

/// The eight numbers, in the common block's order.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Numbers {
    pub frame: i32,
    pub slow_rate: i32,
    pub zoom_rate: f32,
    pub zoom_in_frame: i32,
    pub camera_offset_x: f32,
    pub camera_offset_y: f32,
    pub one_on_one: i32,
    pub bg_only_frame: i32,
}

/// Incineroar's `param_special_s`, the lariat's. He has no critical_bg_only_frame key, so his own
/// read of it is the null handle's 0.
pub const GAOGAEN_SPECIAL_S: Numbers = Numbers {
    frame: 46,
    slow_rate: 4,
    zoom_rate: 4.0,
    zoom_in_frame: 2,
    camera_offset_x: 0.8,
    camera_offset_y: 0.0,
    one_on_one: 1,
    bg_only_frame: 0,
};
/// Incineroar's `param_special_lw`, the smash attacks'.
pub const GAOGAEN_SPECIAL_LW: Numbers = Numbers {
    frame: 46,
    slow_rate: 4,
    zoom_rate: 4.0,
    zoom_in_frame: 2,
    camera_offset_x: 12.0,
    camera_offset_y: 0.0,
    one_on_one: 1,
    bg_only_frame: 0,
};
/// Little Mac's `param_attack4`, his smash attacks'.
pub const LITTLEMAC_ATTACK4: Numbers = Numbers {
    frame: 25,
    slow_rate: 4,
    zoom_rate: 4.0,
    zoom_in_frame: 3,
    camera_offset_x: 0.0,
    camera_offset_y: 0.0,
    one_on_one: 1,
    bg_only_frame: 30,
};

static mut OK: bool = false;
/// The addresses of the two singletons' `instance_`.
static mut PARAMS: usize = 0;
static mut CUT_IN: usize = 0;
static mut SLOW: usize = 0;
static mut ORIGINALS_LOGGED: bool = false;

/// Is a global slow running -- the critical zoom's own slow motion among them? Incineroar's frame
/// slot (0xab8a20) stops Revenge's timer for it: `BattleObjectSlow::instance_` byte +8 set and
/// word +0 non-zero.
pub unsafe fn global_slow() -> bool {
    if SLOW == 0 {
        return false;
    }
    let slow = *(SLOW as *const usize);
    slow != 0 && *((slow + 8) as *const u8) != 0 && *(slow as *const u32) != 0
}

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize
}

/// TWO loads, as 0x695f20 makes them (`ldr x8, [x28, #0x850]; ldr x8, [x8]`): `instance_` (in
/// .bss) holds a wrapper whose first word is the manager. One load read the wrapper's +0xbc, a
/// constant 1.15f, and the 10-19 build reported every request as not taken.
unsafe fn cut_in_type() -> i32 {
    let wrapper = *(CUT_IN as *const usize);
    if wrapper == 0 {
        return -1;
    }
    let manager = *(wrapper as *const usize);
    if manager == 0 {
        return -1;
    }
    *((manager + CUT_IN_TYPE) as *const i32)
}

/// The donor's slot-36 call, for the hit in `rec` (the attack-hit record, [msg+0x10]).
pub unsafe fn request(boma: *mut BattleObjectModuleAccessor, rec: *const u8, numbers: &Numbers, what: &str) {
    if !OK || rec.is_null() {
        return;
    }
    let accessor = *(PARAMS as *const usize);
    if accessor == 0 {
        return;
    }
    let block = *((accessor + COMMON) as *const usize);
    if block == 0 {
        return;
    }
    let slots = (block + SLOTS) as *mut Numbers;
    let original = core::ptr::read_unaligned(slots);
    if !ORIGINALS_LOGGED {
        ORIGINALS_LOGGED = true;
        crate::telemetry::sink::diag(format!(
            "[rat] CRITICAL common slots hold frame={} slow={} zoom={:.2} zoom_in={} offset=({:.2}, {:.2}) 1on1={} bg_only={}",
            original.frame,
            original.slow_rate,
            original.zoom_rate,
            original.zoom_in_frame,
            original.camera_offset_x,
            original.camera_offset_y,
            original.one_on_one,
            original.bg_only_frame
        ));
    }
    let before = cut_in_type();
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let helper: extern "C" fn(*mut BattleObjectModuleAccessor, *const u8, i32, u64, u64, i64, u64, u64, u8) -> u32 =
        std::mem::transmute(text + HELPER);
    core::ptr::write_unaligned(slots, *numbers);
    // The param object is not read on the kind -1 branch.
    let submitted = helper(boma, rec, -1, 0, 1, 0, 0, 0, 0) & 1 != 0;
    core::ptr::write_unaligned(slots, original);
    let after = cut_in_type();
    crate::telemetry::sink::diag(format!(
        "[rat] CRITICAL p{} {what} on {:#x} -- {}",
        entry_of(boma),
        *(rec.add(0x24) as *const u32),
        if !submitted {
            "no zoom: the helper's own test said no".to_string()
        } else if before == 0 && after == CUT_IN_CRITICAL {
            "zoom taken by the cut-in manager".to_string()
        } else {
            format!("submitted but not taken (cut-in type {before} -> {after})")
        }
    ));
}

unsafe fn symbol(name: &str) -> usize {
    let mut out: usize = 0;
    if skyline::nn::ro::LookupSymbol(&mut out as *mut usize, name.as_ptr()) != 0 {
        return 0;
    }
    out
}

pub fn install() {
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let code = (text + HELPER) as *const u32;
        let got: Vec<u32> = (0..HELPER_HEAD.len()).map(|i| *code.add(i)).collect();
        if got.as_slice() != HELPER_HEAD {
            crate::telemetry::sink::diag(format!(
                "[rat] CRITICAL not armed: main+{HELPER:#x} is {got:08x?}, 13.0.5 has {HELPER_HEAD:08x?}"
            ));
            return;
        }
        PARAMS = symbol("_ZN3lib9SingletonIN3app21FighterParamAccessor2EE9instance_E\0");
        CUT_IN = symbol("_ZN3lib9SingletonIN3app19FighterCutInManagerEE9instance_E\0");
        SLOW = symbol("_ZN3lib9SingletonIN3app16BattleObjectSlowEE9instance_E\0");
        if PARAMS == 0 || CUT_IN == 0 {
            crate::telemetry::sink::diag(format!(
                "[rat] CRITICAL not armed: FighterParamAccessor2 at {PARAMS:#x}, FighterCutInManager at {CUT_IN:#x}"
            ));
            return;
        }
        OK = true;
        crate::telemetry::sink::diag(format!(
            "[rat] CRITICAL armed: main+{HELPER:#x} through its common slots, with the donors' numbers"
        ));
    }
}
