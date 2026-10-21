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
//! WHO THE FIGHTER IS, AT SETUP. The first build asked the WorkModule (INT_COLOR) and utility's
//! get_kind, and both were still empty during setup: not one fighter was recognised (2026-10-21,
//! "jump height seems too low, air drift and initial dash seem too slow"). The colour is written
//! later, by Fighter vtable +0x528 (main 0x621fa0), from the fighter's FighterManager entry:
//! `*(u8 *)(*(entry + 0xf8) + 0x51)`, with `entry = *(*FighterManager + 0x20 + id * 8)` and the id at
//! fighter + 0x10. That entry is filled when the fight is set up, so setup reads it directly, and
//! the kind from fighter + 0xc, as setup itself does.
//!
//! SO THE SPLIT IS A WINDOW AND A WRITE, ALL IN THE GAME'S OWN STRUCTURES:
//!
//! 1. **Setup runs on a table of the row's own.** Built once per row from the shared table, with
//!    the row's values written in at the addresses the game's own lookup gives
//!    (get_entry_in_fighter_param_kind_struct, main 0x6f3b00). For the length of setup the shared
//!    table points at it, so setup's reads, and every pointer a module keeps from them, land in
//!    it. It lives for the life of the game, as the shared table does.
//! 2. **The instance's own copy gets the row's values** as soon as it exists: at setup if it is
//!    there, at +0x528 if not, and at the first script read as the last resort (`ensure`). Each
//!    write is checked against the copy's own value, so a copy re-made after a write is caught.
//!
//! The motion table (Rat of Doom's air dodges) has no per-instance copy, and only the status
//! scripts read those fields, so src/params answers them for a Rat of Doom (`motion`).
pub(crate) mod generated;

use generated::{V, GEORGE_FIELDS, RAT_FIELDS, RAT_MOTION};
use smash::app::{lua_bind::WorkModule, BattleObjectModuleAccessor};
use smash::lib::lua_const::*;

/// Fighter vtable +0x18 (vtable 0x4f80210): the fighter's setup.
const FIGHTER_SETUP: usize = 0x60b6b0;
/// Fighter vtable +0x528: the fighter's entry into the fight, where its WorkModule colour is set.
const FIGHTER_ENTRY: usize = 0x621fa0;
/// get_entry_in_fighter_param_kind_struct(row, hash) -> (accessor, field address).
const GET_ENTRY: usize = 0x6f3b00;
/// The WorkModule's derived jump speeds, (work module): jump_speed_y, mini_jump_speed_y,
/// jump_aerial_speed_y and cliff_jump_y_speed, each sqrt(2h/g) from the row's heights and
/// air_accel_y, cached in the record's table at +0x1b18. The game calls it at setup and when an
/// item is attached (HandleAttachItem, 0x6f1ee8).
const DERIVE_JUMP_SPEEDS: usize = 0x6f21d0;
/// lib::Singleton<app::FighterParamAccessor2>::instance_ and lib::Singleton<app::FighterManager>::instance_.
const FPA2_INSTANCE: usize = 0x52bc3b0;
const FIGHTER_MANAGER_INSTANCE: usize = 0x52b94f8;
const ROW_SIZE: usize = 0x628;
/// FighterParamAccessor2 + kind * 0xc + 0x14f0: the kind's row index.
const ROW_INDEX: usize = 0x14f0;
const SITES: [(usize, u32); 8] = [
    (0x60b6b0, 0xa9ba6ffc), (0x60b6b4, 0xa90167fa),
    (0x621fa0, 0xd10383ff), (0x621fa4, 0xfd0033ea),
    (0x6f3b00, 0xaa0103e9), (0x6f3b04, 0xd297200a),
    (0x6f21d0, 0xfc190fec), (0x6f21d4, 0x6d00abeb),
];

struct Split {
    name: &'static str,
    kind: i32,
    costumes: &'static [usize],
    fields: &'static [(u64, V, &'static str)],
    /// fighter_param_motion values (dodges, rolls), answered from src/params: `motion_for`.
    motion: &'static [(u64, V, &'static str)],
}

/// The splits, built once by `install`: the kinds are lazy statics, so this cannot be a const, and
/// it is read on the param-read hot path, where a fresh Vec per call was an allocation per read
/// (review, 2026-10-21). Empty until install, which is also when every hook goes in.
static mut SPLITS: Vec<Split> = Vec::new();

fn splits() -> &'static [Split] {
    unsafe { &*core::ptr::addr_of!(SPLITS) }
}

#[repr(C)]
struct Entry {
    accessor: u64,
    field: *mut u8,
}

/// A row's own table, for setup: (the shared table's begin it was built from, its length, the bytes).
struct OwnTable {
    from: usize,
    len: usize,
    bytes: Vec<u8>,
}

static mut ENABLED: bool = false;
/// Whether any fighter set up since boot is a split. Checked before anything else on the param-read
/// path, so a match with no Rat of Doom or George pays one load per read and nothing more.
static mut ANY_SPLIT: bool = false;
/// The boma whose setup is running, and (kind, colour) from its FighterManager entry, for
/// src/holdscale.rs: during setup the WorkModule and get_kind do not know either yet.
pub static mut SETTING_UP: *mut BattleObjectModuleAccessor = core::ptr::null_mut();
pub static mut SETTING_UP_WHO: (i32, i32) = (-1, -1);
static mut TABLES: [Option<OwnTable>; 16] = [None, None, None, None, None, None, None, None, None, None, None, None, None, None, None, None];
/// Per entry: the split this fighter is (index into splits()), set at setup, and whether its own
/// copy was found holding the row's values.
static mut SPLIT_OF: [Option<usize>; 8] = [None; 8];
static mut VERIFIED: [bool; 8] = [false; 8];
/// Per entry: script reads since the last check of its own copy, how many times the copy was found
/// to have lost its values, and which watched fields' first reads have been logged.
static mut READS: [u32; 8] = [0; 8];
static mut LOST: [u32; 8] = [0; 8];
static mut OBSERVED: [u8; 8] = [0; 8];
static mut UNRECOGNISED: [u32; 8] = [0; 8];
/// Re-check a split fighter's own copy every this many script reads.
const RECHECK: u32 = 32;
/// The fields the 2026-10-21 playtest said felt wrong (jump height, initial dash, air drift), and
/// weight: (hash40, name).
const WATCH: [(u64, &str); 5] = [
    (0x6a0d82dad, "jump_y"), (0xadec47ea3, "dash_speed"), (0x1220fc2660, "air_speed_x_stable"),
    (0xd5aaabf9b, "run_speed_max"), (0x607cd5541, "weight"),
];
static mut LOGGED: u32 = 0;

fn log(line: String) {
    unsafe {
        if LOGGED < 80 {
            LOGGED += 1;
            crate::telemetry::sink::diag(format!("[rat] STATS {line}"));
        }
    }
}

unsafe fn text() -> usize {
    skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize
}

/// (entry id, kind, colour) of a fighter object, from its FighterManager entry.
unsafe fn who(fighter: *const u8) -> Option<(usize, i32, i32)> {
    let id = *(fighter.add(0x10) as *const u32) as usize;
    let kind = *(fighter.add(0xc) as *const i32);
    if id > 7 {
        return None;
    }
    let manager = *((text() + FIGHTER_MANAGER_INSTANCE) as *const *const *const u8);
    if manager.is_null() || (*manager).is_null() {
        return None;
    }
    let entry = *((*manager).add(0x20 + id * 8) as *const *const u8);
    if entry.is_null() {
        return None;
    }
    let info = *(entry.add(0xf8) as *const *const u8);
    if info.is_null() {
        return None;
    }
    Some((id, kind, *info.add(0x51) as i32))
}

fn split_index(kind: i32, colour: i32) -> Option<usize> {
    splits().iter().position(|s| s.kind == kind && colour >= 0 && s.costumes.contains(&(colour as usize)))
}

/// This instance's param record, or null.
unsafe fn own_record(boma: *mut BattleObjectModuleAccessor) -> *const u8 {
    let work = *((boma as *const u8).add(0x50) as *const *const u8);
    if work.is_null() {
        return core::ptr::null();
    }
    let object = *(work.add(0x38) as *const *const u8);
    if object.is_null() {
        return core::ptr::null();
    }
    *(object.add(8) as *const *const u8)
}

/// (begin, end) of this instance's own table copy, if its param record exists yet.
unsafe fn own_copy(boma: *mut BattleObjectModuleAccessor) -> Option<(*mut u8, *mut u8)> {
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

/// The row accessor classes get_entry_in_fighter_param_kind_struct hands back, by the vtable it
/// returns (main offsets): what a field is stored as, and so how many bytes a write may touch.
const ACCESSOR_FLOAT: usize = 0x4f62460;
const ACCESSOR_INT: usize = 0x4f69490;
const ACCESSOR_BOOL: usize = 0x4f699e0;
const ACCESSOR_ENUM: usize = 0x4f8a8f0;

/// A field's address, and the accessor class the game's own lookup says it has.
unsafe fn field_entry(row: *mut u8, hash: u64) -> Option<(*mut u8, usize)> {
    let get_entry: extern "C" fn(*mut u8, u64) -> Entry = core::mem::transmute(text() + GET_ENTRY);
    let e = get_entry(row, hash);
    let at = e.field;
    if (at as usize) < row as usize || at as usize >= row as usize + ROW_SIZE {
        return None;
    }
    Some((at, (e.accessor as usize).wrapping_sub(text())))
}

unsafe fn field(row: *mut u8, hash: u64) -> Option<*mut u8> {
    field_entry(row, hash).map(|(at, _)| at)
}

/// The accessor class a value of this kind must be written through.
fn accessor_for(value: V) -> usize {
    match value {
        V::F(_) => ACCESSOR_FLOAT,
        V::I(_) => ACCESSOR_INT,
        V::B(_) => ACCESSOR_BOOL,
        V::E(_) => ACCESSOR_ENUM,
    }
}

/// Writes the split's values into one row, at the addresses the game's own lookup gives.
///
/// ALL OR NOTHING (review, 2026-10-21). Every field is looked up and checked first; only then is
/// anything written. Writing as it went left a half-written row in a live copy when a later field
/// failed, with no jump speeds derived again, and every recheck repeated the same partial write.
unsafe fn write_row(row: *mut u8, fields: &[(u64, V, &str)]) -> Result<usize, String> {
    let mut at_of = Vec::with_capacity(fields.len());
    for &(hash, value, name) in fields {
        let Some((at, accessor)) = field_entry(row, hash) else {
            return Err(format!("{name} is not in the row; nothing written"));
        };
        // A WRITE IS ONLY AS WIDE AS THE FIELD THE GAME SAYS IT IS. See tools/gen-stats.py's
        // enum_value: an 8-byte write into a 4-byte enum crashed the game on an aerial jump.
        if accessor != accessor_for(value) {
            return Err(format!("{name} is stored as accessor {accessor:#x}, not the {:#x} its value needs; nothing written",
                               accessor_for(value)));
        }
        at_of.push(at);
    }
    for (&at, &(_, value, _)) in at_of.iter().zip(fields) {
        match value {
            V::F(v) => *(at as *mut f32) = v,
            V::I(v) | V::E(v) => *(at as *mut i32) = v,
            V::B(v) => *at = v as u8,
        }
    }
    Ok(at_of.len())
}

/// Whether a row already holds the split's values.
unsafe fn holds(row: *mut u8, fields: &[(u64, V, &str)]) -> bool {
    fields.iter().all(|&(hash, value, _)| match field(row, hash) {
        Some(at) => match value {
            V::F(v) => *(at as *const f32) == v,
            V::I(v) => *(at as *const i32) == v,
            V::B(v) => (*at != 0) == v,
            V::E(v) => *(at as *const i32) == v,
        },
        None => false,
    })
}

/// The row's own table for setup, built from the shared table if it is new or the shared one moved.
unsafe fn own_table(split: usize, holder: *mut usize, row: usize) -> Option<(usize, usize)> {
    let from = *holder.add(1);
    let len = *holder.add(2) - from;
    if len == 0 || len % ROW_SIZE != 0 || (row + 1) * ROW_SIZE > len {
        return None;
    }
    let tables = &mut *core::ptr::addr_of_mut!(TABLES);
    if split >= tables.len() {
        log(format!("{}: past the {} own tables this plugin keeps; setup runs on the host's", splits()[split].name, tables.len()));
        return None;
    }
    let stale = match &tables[split] {
        Some(t) => t.from != from || t.len != len,
        None => true,
    };
    if stale {
        let mut bytes = std::slice::from_raw_parts(from as *const u8, len).to_vec();
        let s = &splits()[split];
        match write_row(bytes.as_mut_ptr().add(row * ROW_SIZE), s.fields) {
            Ok(n) => log(format!("{}: built its own table for setup ({len:#x} bytes, {n} field(s) in row {row})", s.name)),
            Err(e) => {
                log(format!("{}: could not build its own table ({e}); setup runs on the host's", s.name));
                return None;
            }
        }
        // A table modules kept pointers into is never freed, even when the shared one moves.
        if let Some(old) = tables[split].take() {
            core::mem::forget(old);
        }
        tables[split] = Some(OwnTable { from, len, bytes });
    }
    let t = tables[split].as_ref().unwrap();
    Some((t.bytes.as_ptr() as usize, t.bytes.as_ptr() as usize + t.len))
}

/// The instance's own copy, made to hold the split's values. Returns what happened, for the log.
///
/// NOTHING IS WRITTEN UNLESS THE COPY IS PROVABLY THIS FIGHTER'S (2026-10-21). The copy is reached
/// by a chain of pointers (WorkModule -> param object -> record -> table), and the first build that
/// rewrote it during play crashed on the next jump: the jump's energy setup read a kind whose
/// vl.prc has no fly_data. A rewrite through a chain that had landed somewhere else would do
/// exactly that. So the record must name this kind and this row -- record[0] and record[1], which
/// the init (main 0x77d100) writes -- and the table must be the shared table's exact length.
unsafe fn write_own(boma: *mut BattleObjectModuleAccessor, split: usize, entry: usize) -> &'static str {
    let s = &splits()[split];
    let (Some((begin, end)), Some((holder, row))) = (own_copy(boma), shared(s.kind)) else {
        return "no own copy yet";
    };
    let record = own_record(boma);
    let shared_len = *holder.add(2) - *holder.add(1);
    let ok = !record.is_null()
        && *(record as *const i32) == s.kind
        && *(record.add(4) as *const u32) as usize == row
        && end as usize - begin as usize == shared_len;
    if !ok {
        let (k, r) = if record.is_null() { (-1, 0) } else { (*(record as *const i32), *(record.add(4) as *const u32)) };
        if UNRECOGNISED[entry] < 3 {
            UNRECOGNISED[entry] += 1;
            log(format!("{} p{entry}: its param record does not look like its own (record {record:p}: kind {k}, row {r}; \
                         table {:#x} bytes, shared {shared_len:#x}; want kind {}, row {row}); nothing written",
                        s.name, end as usize - begin as usize, s.kind));
        }
        return "own copy not recognisable";
    }
    let at = begin.add(row * ROW_SIZE);
    if holds(at, s.fields) {
        VERIFIED[entry] = true;
        return "own copy already holds its values";
    }
    match write_row(at, s.fields) {
        Ok(_) => {
            VERIFIED[entry] = true;
            // THE DERIVED SPEEDS GO STALE WITH THE ROW (2026-10-21: "jump height is good, but
            // double-jump height seems much too short"). A re-made copy is re-derived from the
            // host's heights, and rewriting the row does not touch the cache, so the jump speeds
            // are derived again from the row as it now is -- by the game's own routine.
            let work = *((boma as *const u8).add(0x50) as *const *mut u8);
            if !work.is_null() {
                let derive: extern "C" fn(*mut u8) = core::mem::transmute(text() + DERIVE_JUMP_SPEEDS);
                derive(work);
            }
            "own copy written, jump speeds derived again"
        }
        Err(e) => {
            if UNRECOGNISED[entry] < 3 {
                UNRECOGNISED[entry] += 1;
                log(format!("{} p{entry}: own copy not written: {e}", s.name));
            }
            "own copy not writable"
        }
    }
}

#[skyline::hook(offset = FIGHTER_SETUP)]
unsafe fn fighter_setup(fighter: *mut u8, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    let me = if boma.is_null() { None } else { who(fighter) };
    let Some((entry, kind, colour)) = me else {
        // THE FIRST BUILD FAILED HERE SILENTLY. A host-kind fighter that cannot be read is said.
        let kind = *(fighter.add(0xc) as *const i32);
        if kind == *FIGHTER_KIND_PIKACHU || kind == *FIGHTER_KIND_DIDDY {
            log(format!("kind {kind} id {}: no FighterManager entry readable at setup; host's stats", *(fighter.add(0x10) as *const u32)));
        }
        return call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
    };
    SETTING_UP = boma;
    SETTING_UP_WHO = (kind, colour);
    SPLIT_OF[entry] = split_index(kind, colour);
    if SPLIT_OF[entry].is_some() {
        ANY_SPLIT = true;
    }
    VERIFIED[entry] = false;
    READS[entry] = 0;
    LOST[entry] = 0;
    OBSERVED[entry] = 0;
    UNRECOGNISED[entry] = 0;
    let Some(split) = SPLIT_OF[entry] else {
        if kind == *FIGHTER_KIND_PIKACHU || kind == *FIGHTER_KIND_DIDDY {
            log(format!("p{entry} kind {kind} colour {colour}: a vanilla host at setup"));
        }
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        return r;
    };
    let name = splits()[split].name;
    let Some((holder, row)) = shared(kind) else {
        log(format!("{name} p{entry} (colour {colour}): no shared table at setup; setup runs on the host's"));
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        return r;
    };
    let own = write_own(boma, split, entry);
    let Some((begin, end)) = own_table(split, holder, row) else {
        let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
        SETTING_UP = core::ptr::null_mut();
        return r;
    };
    let (was_begin, was_end) = (*holder.add(1), *holder.add(2));
    *holder.add(1) = begin;
    *holder.add(2) = end;
    let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
    *holder.add(1) = was_begin;
    *holder.add(2) = was_end;
    SETTING_UP = core::ptr::null_mut();
    let after = write_own(boma, split, entry);
    log(format!("{name} p{entry} (colour {colour}): setup ran on its own table; at setup: {own}; after it: {after}"));
    r
}

#[skyline::hook(offset = FIGHTER_ENTRY)]
unsafe fn fighter_entry(fighter: *mut u8, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let r = call_original!(fighter, a1, a2, a3, a4, a5, a6, a7);
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if let (false, Some((entry, _, colour))) = (boma.is_null(), who(fighter)) {
        // CHECKED EVERY TIME, NOT ONLY WHEN SETUP COULD NOT: the 2026-10-21 playtest found the stats
        // wrong although setup had written and verified them, so the copy may be re-made after.
        if let Some(split) = SPLIT_OF[entry] {
            let what = write_own(boma, split, entry);
            log(format!("{} p{entry} (colour {colour}) entering: {what}", splits()[split].name));
        }
    }
    r
}

/// The split this boma is, if any: (split, entry).
unsafe fn split_fighter(boma: *mut BattleObjectModuleAccessor) -> Option<(usize, usize)> {
    if !ANY_SPLIT || boma.is_null() || smash::app::utility::get_category(&mut *boma) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return None;
    }
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&entry) {
        return None;
    }
    let split = SPLIT_OF[entry as usize]?;
    if smash::app::utility::get_kind(&mut *boma) != splits()[split].kind {
        return None;
    }
    Some((split, entry as usize))
}

/// From src/params' script-param hooks, before a script read: a split fighter's own copy is
/// checked on its first read and every RECHECK reads after, and rewritten if it has lost its values.
/// The 2026-10-21 playtest found the stats wrong although setup had written and verified them, so
/// this does not trust an earlier check.
pub unsafe fn ensure(boma: *mut BattleObjectModuleAccessor) {
    let Some((split, entry)) = split_fighter(boma) else {
        return;
    };
    READS[entry] += 1;
    if READS[entry] != 1 && READS[entry] % RECHECK != 0 {
        return;
    }
    let what = write_own(boma, split, entry);
    if what.starts_with("own copy written") {
        LOST[entry] += 1;
        if LOST[entry] <= 4 {
            log(format!("{} p{entry}: its own copy had LOST its values by script read {} (time {}); rewritten",
                        splits()[split].name, READS[entry], LOST[entry]));
        }
    } else if READS[entry] == 1 {
        log(format!("{} p{entry} at its first script read: {what}", splits()[split].name));
    }
}

/// From src/params' float hook, after the game answered: the first read of each watched field by a
/// split fighter, with what its own copy holds and what the split wants, so a playtest shows which
/// value a script actually got.
pub unsafe fn observe(boma: *mut BattleObjectModuleAccessor, object: u64, key: u64, value: f32) {
    // A common param arrives as (its name, 0): the first hash is the param, the second the object.
    let (key, object) = (object, key);
    if object != 0 {
        return;
    }
    let Some(i) = WATCH.iter().position(|(h, _)| *h == key) else {
        return;
    };
    let Some((split, entry)) = split_fighter(boma) else {
        return;
    };
    if OBSERVED[entry] & (1 << i) != 0 {
        return;
    }
    OBSERVED[entry] |= 1 << i;
    let s = &splits()[split];
    let want = s.fields.iter().find(|(h, _, _)| *h == key).map(|(_, v, _)| match v {
        V::F(f) => format!("{f}"),
        other => format!("{other:?}"),
    });
    let held = match (own_copy(boma), shared(s.kind)) {
        (Some((begin, _)), Some((_, row))) => field(begin.add(row * ROW_SIZE), key).map(|at| *(at as *const f32)),
        _ => None,
    };
    log(format!("{} p{entry} read {}: got {value}; its own copy holds {:?}; the row wants {}",
                s.name, WATCH[i].1, held, want.unwrap_or_else(|| "(not a split field)".into())));
}

/// A split fighter's own fighter_param_motion value, for src/params' script-param hook: Rat of
/// Doom's air dodges, and each generated character's dodges and rolls (charaslot/roster.rs). None
/// for every other object, so the hook falls through to the game.
pub unsafe fn motion_for(boma: *mut BattleObjectModuleAccessor, key: u64) -> Option<f32> {
    // Rat of Doom answers by costume even if his setup was not recorded as a split, as this hook
    // did before the generated characters' rows existed: his air dodges never depend on setup.
    let table: &[(u64, V, &str)] = match split_fighter(boma) {
        Some((split, _)) => splits()[split].motion,
        None if crate::charaslot::is_rat_costume(boma) => RAT_MOTION,
        None => return None,
    };
    table.iter().find(|(k, _, _)| *k == key).map(|(_, v, _)| match v {
        V::F(f) => *f,
        V::I(i) => *i as f32,
        V::B(b) => *b as u8 as f32,
        V::E(e) => *e as f32,
    })
}

/// Whether the split is installed: src/holdscale.rs takes its fighter from this module's setup hook,
/// so without it the hold scale has nothing to apply to.
pub fn installed() -> bool {
    unsafe { ENABLED }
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
        SPLITS = vec![
            Split { name: "Rat of Doom", kind: *FIGHTER_KIND_PIKACHU, costumes: crate::charaslot::RAT_COSTUMES, fields: RAT_FIELDS, motion: RAT_MOTION },
            Split { name: "George", kind: *FIGHTER_KIND_DIDDY, costumes: crate::charaslot::GEORGE_COSTUMES, fields: GEORGE_FIELDS, motion: &[] },
        ];
        // The generated characters' rows (charaslot/roster.rs), each with the stats its file names.
        for l in crate::charaslot::roster::loaded() {
            SPLITS.push(Split { name: l.row.name, kind: l.kind, costumes: l.row.costumes, fields: l.fields, motion: l.motion });
        }
        ENABLED = true;
    }
    skyline::install_hooks!(fighter_setup, fighter_entry);
    let splits = splits();
    crate::telemetry::sink::diag(format!(
        "[rat] STATS in: {} ({} fields, {} air dodge), {} ({} fields){}",
        splits[0].name, RAT_FIELDS.len(), RAT_MOTION.len(), splits[1].name, GEORGE_FIELDS.len(),
        splits[2..].iter().map(|s| format!(", {} ({} fields)", s.name, s.fields.len())).collect::<String>()
    ));
}
