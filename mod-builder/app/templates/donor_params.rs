//! THE DONOR'S PARAM OBJECT, MADE BY THE GAME'S OWN CODE (2026-10-21).
//!
//! A cloned weapon can read its donor fighter's `FighterParamAccessor2` entry, which exists only
//! while that fighter is in the match. Mii Gunner's forward-air bullet reads entry 74 in its spawn
//! callback (main 0xd75440: `param_attack_airf`, shoot_x/shoot_y/shoot_speed) and crashed Article
//! Test's first shot (crash report 01792617348). So this character makes the entry the way
//! `fighter_initialize_object_data` (main 0x6079d0) does for a fighter that loads:
//!
//! 1. take a reference on the donor's `fighter/<donor>/param/vl.prc` (main 0x353da30, which queues
//!    the load if it is not in memory, so the request goes in at the start of the match);
//! 2. lock the accessor's recursive mutex (+0x1988) and, if the entry's refcount (+0x60) is 0,
//!    call the per-kind creator (main 0x70c580), which parses the file into the object (0x3720ec0):
//!    every value is the donor's own;
//! 3. take a reference (refcount 1) and keep it. The accessor wipes its entries per battle scene
//!    (main 0x70c340), so this runs again each match. A real donor in the same match finds the
//!    entry made and only adds its own reference, exactly as a second fighter of a kind does.
//!
//! The creator fails (returns false) while the file is not resident yet. Then the half-made object
//! is released again (main 0x720e90) and the next call retries.
//!
//! AND A GUARD ON EACH SPAWN CALLBACK THAT READS THE ENTRY: if it is null it is made first, and if
//! it still cannot be, the spawn declines (the callback's `false` is the engine's own "not
//! created"). No projectile that once, instead of a crash. A real donor's own spawns pass straight
//! through, because their entry is never null.
//!
//! The addresses are 13.0.5's, as everything in this project is (research notes in
//! mod-builder/ANY-MOVE.md, "Articles").
use skyline::hooks::{getRegionAddress, Region};
use smash::lua2cpp::L2CFighterCommon;

pub struct Donor {
    pub kind: i32,
    pub name: &'static str,
    /// hash40("fighter/<name>/param/vl.prc")
    pub vl: u64,
    /// hash40("fighter/<name>/param/expression_vl.prc"), or 0. fighter_initialize_object_data makes
    /// both objects when the refcount is 0 and NEITHER when it is not, so a real donor that joins
    /// after this character made the entry relies on this one being made too.
    pub expr: u64,
    /// The character's own copies of those two (fighter/<host>/param/<id>_<donor>_*.prc), which load
    /// with every fighter of the host kind; 0 when the weapon needs no object before the match starts.
    pub copy_vl: u64,
    pub copy_expr: u64,
    /// Made at fighter setup: the weapon's class reads the entry, and pooled weapons get their kind
    /// while the match loads.
    pub setup: bool,
}

include!("donor_params_table.rs");

const LOOKUP: usize = 0x353da30;
const CREATE: usize = 0x70c580;
const CREATE_EXPRESSION: usize = 0x721ca0;
const RELEASE: usize = 0x720e90;
const LOCK: usize = 0x39c1a40;
const UNLOCK: usize = 0x39c1a50;
/// Entry K: refcount at +0x60, the vl.prc object at +0x70 (+ K * 0x38).
const REFCOUNT: usize = 0x60;
const OBJECT: usize = 0x70;
const STRIDE: usize = 0x38;
const MUTEX: usize = 0x1988;
const NO_FILE: u32 = 0xff_ffff;

static mut FILE_IDS: [u32; 16] = [NO_FILE; 16];
static mut EXPR_IDS: [u32; 16] = [NO_FILE; 16];
static mut COPY_IDS: [u32; 16] = [NO_FILE; 16];
static mut COPY_EXPR_IDS: [u32; 16] = [NO_FILE; 16];
static mut MADE: [bool; 16] = [false; 16];
static mut DECLINED: [bool; 16] = [false; 16];
/// What the creator answered for the donor's own file and for this character's copy, the last time
/// ensure() tried them: -1 not tried, 0 false, 1 true. For the probe.
static mut CREATED: [[i8; 2]; 16] = [[-1; 2]; 16];
static mut INSTANCE: usize = 0;

unsafe fn text() -> usize {
    getRegionAddress(Region::Text) as usize
}

/// FighterParamAccessor2's instance, or 0 before the game made it.
unsafe fn accessor() -> usize {
    if INSTANCE == 0 {
        let mut out: usize = 0;
        let name = "_ZN3lib9SingletonIN3app21FighterParamAccessor2EE9instance_E\0";
        if skyline::nn::ro::LookupSymbol(&mut out as *mut usize, name.as_ptr()) != 0 || out == 0 {
            return 0;
        }
        INSTANCE = out;
    }
    *(INSTANCE as *const usize)
}

/// The donor's param object, 0 while it does not exist.
pub unsafe fn object(i: usize) -> usize {
    let inst = accessor();
    if inst == 0 {
        return 0;
    }
    *((inst + OBJECT + DONORS[i].kind as usize * STRIDE) as *const usize)
}

/// Make donor `i`'s entry if it is missing. True when it exists afterwards.
/// TAKE THE FILES' REFERENCES (main 0x353da30 for each), which also queues their loads. While the
/// match loads, the loader serves that queue; once the match runs, it does not: references taken at
/// match start (on_start) left the files queued and the parse failing all match (Article Test, three
/// rounds on 10-22). So fb_fighter_init takes them as every fighter of the host kind initialises,
/// during the loading screen; ensure() takes them only if that did not run.
unsafe fn take_references(i: usize) {
    let d = &DONORS[i];
    let lookup: unsafe extern "C" fn(*mut u32, u64) = std::mem::transmute(text() + LOOKUP);
    lookup(&mut FILE_IDS[i], d.vl);
    if d.expr != 0 {
        lookup(&mut EXPR_IDS[i], d.expr);
    }
    if d.copy_vl != 0 {
        lookup(&mut COPY_IDS[i], d.copy_vl);
    }
    if d.copy_expr != 0 {
        lookup(&mut COPY_EXPR_IDS[i], d.copy_expr);
    }
    log(format!("{}'s vl.prc: file {:#x}, expression_vl.prc: file {:#x}; this character's copies: {:#x}, {:#x}",
                d.name, FILE_IDS[i], EXPR_IDS[i], COPY_IDS[i], COPY_EXPR_IDS[i]));
}

pub unsafe fn ensure(i: usize) -> bool {
    let d = &DONORS[i];
    let inst = accessor();
    if inst == 0 || d.kind < 0 {
        return false;
    }
    if FILE_IDS[i] == NO_FILE && COPY_IDS[i] == NO_FILE {
        take_references(i);
        if FILE_IDS[i] == NO_FILE && COPY_IDS[i] == NO_FILE {
            return false;
        }
    }
    let lock: unsafe extern "C" fn(usize) = std::mem::transmute(text() + LOCK);
    let unlock: unsafe extern "C" fn(usize) = std::mem::transmute(text() + UNLOCK);
    let create: unsafe extern "C" fn(usize, i32, *const u32) -> bool = std::mem::transmute(text() + CREATE);
    let release: unsafe extern "C" fn(usize, i32) = std::mem::transmute(text() + RELEASE);
    let create_expression: unsafe extern "C" fn(usize, i32, *const u32) -> bool = std::mem::transmute(text() + CREATE_EXPRESSION);
    lock(inst + MUTEX);
    let refcount = (inst + REFCOUNT + d.kind as usize * STRIDE) as *mut i32;
    if *refcount == 0 {
        // The donor's own file first, so a donor with modded params keeps them when it is loaded
        // anyway; then this character's copy, which is in memory whenever the host kind is.
        for (vl, ex, which) in [(FILE_IDS[i], EXPR_IDS[i], "its vl.prc"), (COPY_IDS[i], COPY_EXPR_IDS[i], "this character's copy")] {
            if vl == NO_FILE {
                continue;
            }
            let parsed = create(inst, d.kind, &vl);
            CREATED[i][if which == "its vl.prc" { 0 } else { 1 }] = parsed as i8;
            if ex != NO_FILE {
                create_expression(inst, d.kind, &ex);
            }
            *refcount = 1;
            if parsed {
                if !MADE[i] {
                    MADE[i] = true;
                    log(format!("{}'s param object made from {} (kind {})", d.name, which, d.kind));
                }
                break;
            }
            // Not resident: the object is empty, so it must not stay.
            release(inst, d.kind);
        }
    }
    let ok = *((inst + OBJECT + d.kind as usize * STRIDE) as *const usize) != 0 && *refcount > 0;
    unlock(inst + MUTEX);
    ok
}

/// Called by each generated guard before the donor's spawn callback runs.
pub unsafe fn ready(i: usize) -> bool {
    if object(i) != 0 || ensure(i) {
        return true;
    }
    if !DECLINED[i] {
        DECLINED[i] = true;
        log(format!("{}'s param object is not made yet (vl.prc not resident): a spawn declined", DONORS[i].name));
        probe(i);
    }
    false
}

/// The resource service (main 0x5332f20): per file id at +0x8, a u32 loaded index and a flag at +4
/// (count at +0x18); per loaded index at +0x10, 0x18 bytes: the data at +0, in use at +0xc, the
/// state at +0xd (count at +0x1c). The parse (main 0x3720c30) needs in use, state 3 and data.
const RESOURCE_SERVICE: usize = 0x5332f20;

unsafe fn residency(id: u32) -> String {
    if id == NO_FILE {
        return "no id".into();
    }
    let res = *((text() + RESOURCE_SERVICE) as *const usize);
    if res == 0 {
        return "no resource service".into();
    }
    if id >= *((res + 0x18) as *const u32) {
        return format!("id {:#x} past the table", id);
    }
    let e = *((res + 0x8) as *const usize) + id as usize * 8;
    let index = *(e as *const u32);
    let flag = *((e + 4) as *const u8);
    if flag == 0 || index == NO_FILE || index >= *((res + 0x1c) as *const u32) {
        return format!("id {:#x}: flag {}, loaded index {:#x} (none)", id, flag, index);
    }
    let l = *((res + 0x10) as *const usize) + index as usize * 0x18;
    format!("id {:#x}: loaded index {:#x}, in use {}, state {}, data {:#x}", id, index,
            *((l + 0xc) as *const u8), *((l + 0xd) as *const u8), *(l as *const usize))
}

/// THE PROBE (2026-10-22): the object could not be made through three fixes, each from a guess
/// about residency. This prints the real state at the first decline: which files ARCropolis says
/// are loaded (arcrop_is_file_loaded), including a file this character's own costume loads, as the
/// control, and what the creator answered for each file it was given.
unsafe fn probe(i: usize) {
    let d = &DONORS[i];
    let mut f: usize = 0;
    let name = "arcrop_is_file_loaded\0";
    if skyline::nn::ro::LookupSymbol(&mut f as *mut usize, name.as_ptr()) != 0 || f == 0 {
        log("probe: ARCropolis has no arcrop_is_file_loaded".into());
        return;
    }
    let loaded: extern "C" fn(u64) -> bool = std::mem::transmute(f);
    let q = |h: u64| if h == 0 { "-".to_string() } else { loaded(h).to_string() };
    log(format!(
        "probe: loaded: its vl.prc {}, its expression_vl.prc {}, the copy {}, the copy's expression {}, this costume's model (control) {}; \
         file ids: its {:#x}, the copy {:#x}; creator answered: its {}, the copy {}; refcount {}, object {:#x}",
        q(d.vl), q(d.expr), q(d.copy_vl), q(d.copy_expr), q(PROBE_FILE), FILE_IDS[i], COPY_IDS[i],
        CREATED[i][0], CREATED[i][1], refcount(i), object(i)));
    log(format!("probe: resource service: its vl.prc {}; the copy {}", residency(FILE_IDS[i]), residency(COPY_IDS[i])));
}

unsafe fn refcount(i: usize) -> i32 {
    let inst = accessor();
    if inst == 0 {
        return -1;
    }
    *((inst + REFCOUNT + DONORS[i].kind as usize * STRIDE) as *const i32)
}

unsafe extern "C" fn on_start(_fighter: &mut L2CFighterCommon) {
    for i in 0..DONORS.len() {
        ensure(i);
    }
}

/// A line from articles.rs (the clone and spawn probe), to the same log.
pub fn note(line: String) {
    log(line);
}

/// One line per event, to LOG_PATH on the card (donor_params_table.rs), as native.rs logs. Events
/// are rare -- a file reference taken, an object made, a first decline -- never per frame.
fn log(line: String) {
    let _ = std::fs::create_dir_all("sd:/ultimate/mod-builder");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(LOG_PATH) {
        use std::io::Write;
        let _ = writeln!(f, "donor params: {}", line);
    }
}

/// fighter_initialize_object_data (main 0x6079d0), in the shape smashline hooks it. This is where a
/// fighter's pooled weapons are given their class, and the class reads the donor's entry. Weapon
/// Test's PK Fire pillar read Ness's (FighterParamAccessor2 + 0x2a0 = entry 10's object) here, as
/// every Fox loaded into Training, which is before fighter setup (crash report 01792685848,
/// 2026-10-22). So any fighter of the host kind gets the setup-mode donors' objects before the
/// original runs.
#[skyline::hook(offset = 0x6079d0)]
unsafe fn fb_fighter_init(fighter: *mut u8, id: u32, kind: i32, entry_id: i32, hash: u64) {
    if kind == HOST_KIND {
        for i in 0..DONORS.len() {
            take_references(i);
            if DONORS[i].setup && !ensure(i) {
                log(format!("{}'s param object could not be made at fighter init (no file in memory)", DONORS[i].name));
            }
        }
    }
    call_original!(fighter, id, kind, entry_id, hash)
}

/// Fighter vtable +0x18 (main 0x60b6b0), as Rat of Doom's stats hook it: the fighter's setup. Kept
/// as a second chance after fb_fighter_init: ensure() only adds what is missing.
#[skyline::hook(offset = 0x60b6b0)]
unsafe fn fb_fighter_setup(fighter: *mut u8, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    if !fighter.is_null() && *(fighter.add(0xc) as *const i32) == HOST_KIND {
        for i in 0..DONORS.len() {
            if DONORS[i].setup && !ensure(i) {
                log(format!("{}'s param object could not be made at setup (no file in memory)", DONORS[i].name));
            }
        }
    }
    call_original!(fighter, a1, a2, a3, a4, a5, a6, a7)
}

pub fn install() {
    if DONORS.is_empty() {
        return;
    }
    install_guards();
    // Every donor's references are taken at fighter initialisation (take_references); setup-mode
    // donors' objects are made there too.
    skyline::install_hook!(fb_fighter_init);
    if DONORS.iter().any(|d| d.setup) {
        skyline::install_hook!(fb_fighter_setup);
    }
    smashline::Agent::new(crate::articles::HOST)
        .set_costume(crate::COSTUMES.to_vec())
        .on_start(on_start)
        .install();
}
