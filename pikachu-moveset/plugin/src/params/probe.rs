//! A PROBE, NOT A FEATURE (2026-10-20): what a fighter's WorkModule param object is.
//!
//! Every native read of a common fighter param that has been traced goes the same way:
//! `work_module (boma + 0x50) -> vtable +0x270 -> *(work_module + 0x38) -> vtable +0x30
//! (object, hash, 0)`. Examples are the twenty `weight` reads in main. WorkModule's setup (main
//! 0x4e4210, vtable +0x28) stores that object at +0x38 and calls its +0x10 with an argument it
//! keeps at +0x40. Its teardown (0x4e4310) calls the object's +0x18.
//!
//! The per-costume stats split (vanilla Pikachu with Pikachu's stats, Rat of Doom with his; the
//! same for Diddy Kong and George) depends on what that object is. This logs, once per fighter
//! and object: kind, colour, the object, its vtable and first slots as main offsets, its +0x8
//! word, and WorkModule's +0x40. Two fighters of one kind in one match then show whether the
//! object is shared per kind or owned per instance. Remove once that is answered.
use smash::app::{lua_bind::WorkModule, BattleObjectModuleAccessor};
use smash::lib::lua_const::*;

static mut SEEN: [(u64, u64); 32] = [(0, 0); 32];
static mut NEXT: usize = 0;

pub unsafe fn param_object(boma: *mut BattleObjectModuleAccessor) {
    if smash::app::utility::get_category(&mut *boma) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return;
    }
    let work = *((boma as *const u8).add(0x50) as *const *const u8);
    if work.is_null() {
        return;
    }
    let object = *(work.add(0x38) as *const *const u8);
    let key = (boma as u64, object as u64);
    let seen = &mut *std::ptr::addr_of_mut!(SEEN);
    if seen.iter().any(|s| *s == key) {
        return;
    }
    seen[NEXT % seen.len()] = key;
    NEXT += 1;
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let rel = |p: usize| if p >= text { format!("{:#x}", p - text) } else { format!("abs {p:#x}") };
    let kind = smash::app::utility::get_kind(&mut *boma);
    let colour = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_COLOR);
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    let held = *(work.add(0x40) as *const u32);
    if object.is_null() {
        crate::telemetry::sink::diag(format!(
            "[rat] PARAMOBJ p{entry} kind {kind} colour {colour}: work {work:p} holds no param object (+0x40 {held:#x})"));
        return;
    }
    let vtable = *(object as *const usize);
    let slots: Vec<String> = (0..10).map(|i| rel(*((vtable + 8 * i) as *const usize))).collect();
    let word8 = *(object.add(8) as *const u64);
    crate::telemetry::sink::diag(format!(
        "[rat] PARAMOBJ p{entry} kind {kind} colour {colour}: work {work:p} +0x40 {held:#x}; object {object:p} \
         vtable {} slots [{}]; object+8 {word8:#x}",
        rel(vtable),
        slots.join(", ")
    ));
}
