//! PER-COSTUME STATS (the user's call, 2026-10-20): "pikachu should have normal pikachu stats, rat
//! of doom should have all the other ones", and the same for Diddy Kong and George.
//!
//! WHERE A FIGHTER'S STATS COME FROM, read out of 13.0.5 `main`:
//!
//! - **Each fighter instance holds its own copy of the whole fighter_param table.** WorkModule's
//!   param object (WorkModule + 0x38; set up by 0x4e4210, vtable 0x4f8eee8) points at a
//!   per-instance record (object + 8). The object's init, main 0x77d100, copies the shared table
//!   into that record as a vector at record + 0x38 (sub_7096e0, an assign of 0x628-byte rows).
//! - **Every read by name goes to that copy.** WorkModule's get_param (vtable +0x250/+0x260/+0x270:
//!   weight's twenty native readers, and every lua2cpp script through the lua_bind) reaches the
//!   object's getters (0x77d5b0 / 0x77d8c0 / 0x77dbc0). With no object hash, they read
//!   `record[+0x38] + record[1] * 0x628`: the instance's own row.
//! - **Fighter setup reads the SHARED table by kind**, Fighter vtable +0x18 (main 0x60b6b0). It
//!   uses `*(*FighterParamAccessor2 + 8) + row(kind) * 0x628`, and hands modules pointers into that
//!   row (row + 0x504, + 0x518 ...), which they keep. Other readers of the shared table by kind
//!   (0x116b880, 0x1315e20, 0xe61dc0 beside Final Smash code; 0xbe7e80 beside Kirby's copy data;
//!   0x33df3e0) read none of these fields in a fighter's own play.
//!
//! SO THE SPLIT IS TWO WRITES AND A WINDOW, ALL IN THE GAME'S OWN STRUCTURES:
//!
//! 1. Write the row's values into THAT INSTANCE'S copy, at the addresses the game's own lookup
//!    gives (get_entry_in_fighter_param_kind_struct, main 0x6f3b00). Vanilla fighters of the same
//!    kind have copies of their own and never see it.
//! 2. For the length of that instance's setup, point the shared table at the instance's copy,
//!    and back afterwards. So setup's own reads, and every pointer a module keeps from them, land
//!    in the copy.
//!
//! The motion table (Rat of Doom's air dodges) has no per-instance copy, and only the status
//! scripts read those fields, so src/params answers them for a Rat of Doom (`motion`).
//!
//! It all depends on setup running after the instance's param object exists and its colour is
//! set, which the 2026-10-20 probe could not show either way. So every case is logged.
mod generated;

use generated::{V, GEORGE_FIELDS, RAT_FIELDS, RAT_MOTION};
use smash::app::{lua_bind::WorkModule, BattleObjectModuleAccessor};
use smash::lib::lua_const::*;

/// Fighter vtable +0x18 (vtable 0x4f80210): the fighter's setup.
const FIGHTER_SETUP: usize = 0x60b6b0;
/// get_entry_in_fighter_param_kind_struct(row, hash) -> (accessor, field address).
const GET_ENTRY: usize = 0x6f3b00;
/// lib::Singleton<app::FighterParamAccessor2>::instance_.
const FPA2_INSTANCE: usize = 0x52bc3b0;
const ROW_SIZE: usize = 0x628;
/// FighterParamAccessor2 + kind * 0xc + 0x14f0: the kind's row index.
const ROW_INDEX: usize = 0x14f0;
const SITES: [(usize, u32); 4] = [(0x60b6b0, 0xa9ba6ffc), (0x60b6b4, 0xa90167fa), (0x6f3b00, 0xaa0103e9), (0x6f3b04, 0xd297200a)];

struct Split {
    name: &'static str,
    kind: i32,
    costumes: &'static [usize],
    fields: &'static [(u64, V, &'static str)],
}

fn splits() -> Vec<Split> {
    vec![
        Split { name: "Rat of Doom", kind: *FIGHTER_KIND_PIKACHU, costumes: crate::charaslot::RAT_COSTUMES, fields: RAT_FIELDS },
        Split { name: "George", kind: *FIGHTER_KIND_DIDDY, costumes: crate::charaslot::GEORGE_COSTUMES, fields: GEORGE_FIELDS },
    ]
}

#[repr(C)]
struct Entry {
    accessor: u64,
    field: *mut u8,
}

static mut ENABLED: bool = false;
/// The boma whose setup is running, for src/holdscale.rs. Null outside a setup.
pub static mut SETTING_UP: *mut BattleObjectModuleAccessor = core::ptr::null_mut();
static mut LOGGED: u32 = 0;

fn log(line: String) {
    unsafe {
        if LOGGED < 24 {
            LOGGED += 1;
            crate::telemetry::sink::diag(format!("[rat] STATS {line}"));
        }
    }
}

unsafe fn text() -> usize {
    skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize
}

/// The added row this fighter is: its kind and costume against each split.
unsafe fn split_of(boma: *mut BattleObjectModuleAccessor) -> Option<(Split, i32)> {
    let kind = smash::app::utility::get_kind(&mut *boma);
    let colour = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_COLOR);
    splits().into_iter().find(|s| s.kind == kind && s.costumes.contains(&(colour as usize))).map(|s| (s, colour))
}

/// (begin, end) of this instance's own table copy, if its param record exists yet.
unsafe fn own_table(boma: *mut BattleObjectModuleAccessor) -> Option<(*mut u8, *mut u8)> {
    let work = *((boma as *const u8).add(0x50) as *const *const u8);
    if work.is_null() {
        return None;
    }
    let object = *(work.add(0x38) as *const *const u8);
    if object.is_null() {
        return None;
    }
    let record = *(object.add(8) as *const *const u8);
    if record.is_null() {
        return None;
    }
    let begin = *(record.add(0x38) as *const *mut u8);
    let end = *(record.add(0x40) as *const *mut u8);
    if begin.is_null() || end <= begin || (end as usize - begin as usize) % ROW_SIZE != 0 {
        return None;
    }
    Some((begin, end))
}

/// The shared table's holder (its begin is at +8, its end at +0x10), and the kind's row index.
unsafe fn shared(kind: i32) -> Option<(*mut usize, usize)> {
    let fpa2 = *((text() + FPA2_INSTANCE) as *const *const u8);
    if fpa2.is_null() || !(0..0x5e).contains(&kind) {
        return None;
    }
    let holder = *(fpa2 as *const *mut usize);
    let row = *(fpa2.add(kind as usize * 0xc + ROW_INDEX) as *const i32);
    if holder.is_null() || row < 0 {
        return None;
    }
    Some((holder, row as usize))
}

/// Writes the split's values into one row, at the addresses the game's own lookup gives.
unsafe fn write_row(row: *mut u8, fields: &[(u64, V, &str)]) -> Result<usize, String> {
    let get_entry: extern "C" fn(*mut u8, u64) -> Entry = core::mem::transmute(text() + GET_ENTRY);
    let mut n = 0;
    for &(hash, value, name) in fields {
        let e = get_entry(row, hash);
        let at = e.field as usize;
        if at < row as usize || at >= row as usize + ROW_SIZE {
            return Err(format!("{name} is not in the row (lookup gave {at:#x})"));
        }
        match value {
            V::F(v) => *(e.field as *mut f32) = v,
            V::I(v) => *(e.field as *mut i32) = v,
            V::B(v) => *e.field = v as u8,
            V::H(v) => *(e.field as *mut u64) = v,
        }
        n += 1;
    }
    Ok(n)
}

#[skyline::hook(offset = FIGHTER_SETUP)]
unsafe fn fighter_setup(fighter: *mut u8, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if !ENABLED || boma.is_null() || smash::app::utility::get_category(&mut *boma) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
    }
    SETTING_UP = boma;
    let Some((split, colour)) = split_of(boma) else {
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        // A fighter only becomes a split after its setup if the colour is set during it: say so.
        if let Some((split, colour)) = split_of(boma) {
            log(format!("{} (colour {colour}) only showed its colour AFTER setup; its own row is written now, setup read the host's", split.name));
            if let Some((begin, _)) = own_table(boma) {
                if let Some((_, row)) = shared(split.kind) {
                    let _ = write_row(begin.add(row * ROW_SIZE), split.fields);
                }
            }
        }
        return r;
    };
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    let (Some((begin, end)), Some((holder, row))) = (own_table(boma), shared(split.kind)) else {
        log(format!("{} p{entry} (colour {colour}): no own table copy or no shared table at setup; stats left as the host's", split.name));
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        return r;
    };
    let shared_begin = *holder.add(1);
    let shared_end = *holder.add(2);
    if (end as usize - begin as usize) != shared_end - shared_begin || row * ROW_SIZE >= end as usize - begin as usize {
        log(format!("{} p{entry}: own copy {:#x} bytes, shared {:#x}, row {row}; stats left as the host's",
                    split.name, end as usize - begin as usize, shared_end - shared_begin));
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        return r;
    }
    let written = write_row(begin.add(row * ROW_SIZE), split.fields);
    *holder.add(1) = begin as usize;
    *holder.add(2) = end as usize;
    let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
    *holder.add(1) = shared_begin;
    *holder.add(2) = shared_end;
    SETTING_UP = core::ptr::null_mut();
    match written {
        Ok(n) => log(format!("{} p{entry} (colour {colour}): {n} field(s) written into its own row {row}; setup ran on its own table", split.name)),
        Err(e) => log(format!("{} p{entry}: {e}; setup ran on its own table, part-written", split.name)),
    }
    r
}

/// Rat of Doom's own air-dodge values, for src/params' script-param hook: (key) -> value, for a
/// Rat of Doom asking the motion table.
pub fn motion(key: u64) -> Option<f32> {
    RAT_MOTION.iter().find(|(k, _, _)| *k == key).map(|(_, v, _)| match v {
        V::F(f) => *f,
        V::I(i) => *i as f32,
        V::B(b) => *b as u8 as f32,
        V::H(_) => 0.0,
    })
}

pub fn install() {
    unsafe {
        let base = text();
        let differs: Vec<String> = SITES
            .iter()
            .filter_map(|&(at, want)| {
                let got = *((base + at) as *const u32);
                if got == want { None } else { Some(format!("main+{at:#x} is {got:08x}, 13.0.5 has {want:08x}")) }
            })
            .collect();
        if !differs.is_empty() {
            crate::telemetry::sink::diag(format!("[rat] STATS NOT INSTALLED -- {}; every fighter keeps its host's stats", differs.join("; ")));
            return;
        }
        ENABLED = true;
    }
    skyline::install_hook!(fighter_setup);
    let splits = splits();
    crate::telemetry::sink::diag(format!(
        "[rat] STATS in: {} ({} fields, {} air dodge), {} ({} fields)",
        splits[0].name, RAT_FIELDS.len(), RAT_MOTION.len(), splits[1].name, GEORGE_FIELDS.len()
    ));
}
