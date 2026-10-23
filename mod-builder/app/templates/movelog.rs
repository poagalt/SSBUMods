//! THE MOVE LOG: what the character does, from the game, frame by frame, in
//! sd:/ultimate/mod-builder/<crate>-moves.log (through cardlog.rs's writer thread).
//!
//! A test's account of what it looked like is half the evidence; this is the other half, as Rat of
//! Doom's telemetry is for it (pikachu-moveset/plugin/src/telemetry). Per player of this character:
//! every status change, with its name and, for a ported special, the source's own number; every
//! motion and situation change; position and speed at each; a line a frame for the first 20 frames
//! of a ported status and every fifth after; the first frame a hitbox of its connects; and, from
//! native.rs, every status the source's code asks for and what it became here.
//!
//! The names (movelog_names.rs, generated) are the constants of the host and of each source, at the
//! numbers they have here, and the motion list's own names.
use smash::app::{lua_bind::*, *};
use smash::lib::lua_const::*;
use smash::lua2cpp::L2CFighterCommon;

include!("movelog_names.rs");

#[derive(Clone, Copy)]
struct Seen {
    status: i32,
    motion: u64,
    situation: i32,
    in_status: u32,
    hit: bool,
}

const NONE: Seen = Seen { status: -1, motion: 0, situation: -1, in_status: 0, hit: false };
static mut SEEN: [Seen; 8] = [NONE; 8];
static mut FRAME: [u32; 8] = [0; 8];

fn status_name(k: i32) -> &'static str {
    STATUS_NAMES.iter().find(|(v, _)| *v == k).map(|(_, n)| *n).unwrap_or("?")
}

fn motion_name(h: u64) -> String {
    MOTION_NAMES.iter().find(|(v, _)| *v == h).map(|(_, n)| n.to_string()).unwrap_or_else(|| format!("{:#x}", h))
}

fn situation_name(s: i32) -> &'static str {
    match s {
        0 => "ground",
        1 => "cliff",
        2 => "air",
        _ => "?",
    }
}

/// One line, to the move log.
pub fn note(line: String) {
    if ON {
        crate::cardlog::line(LOG_PATH, line);
    }
}

unsafe fn state(boma: *mut BattleObjectModuleAccessor) -> String {
    format!("pos ({:.1}, {:.1}) speed ({:.2}, {:.2}) motion {} f{:.1}",
            PostureModule::pos_x(boma), PostureModule::pos_y(boma),
            KineticModule::get_sum_speed_x(boma, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN),
            KineticModule::get_sum_speed_y(boma, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN),
            motion_name(MotionModule::motion_kind(boma)), MotionModule::frame(boma))
}

/// Every frame, for this character's costumes (moves.rs registers it on the host's agent).
pub unsafe extern "C" fn frame(fighter: &mut L2CFighterCommon) {
    if !ON {
        return;
    }
    let boma = fighter.module_accessor;
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&entry) {
        return;
    }
    let e = entry as usize;
    FRAME[e] += 1;
    let n = FRAME[e];
    // Read from here, not from the source's code: native.rs answers the real numbers.
    let status = StatusModule::status_kind(boma);
    let motion = MotionModule::motion_kind(boma);
    let situation = StatusModule::situation_kind(boma);
    let s = SEEN[e];
    if status != s.status {
        note(format!("p{} #{} status {:#x} {} -> {:#x} {}{} ({}); {}", e, n, s.status, status_name(s.status), status,
                     status_name(status), source_of(status), situation_name(situation), state(boma)));
        SEEN[e] = Seen { status, motion, situation, in_status: 0, hit: false };
        return;
    }
    let mut now = Seen { in_status: s.in_status + 1, ..s };
    if motion != s.motion {
        note(format!("p{} #{} motion -> {} ({}); {}", e, n, motion_name(motion), situation_name(situation), state(boma)));
        now.motion = motion;
    } else if situation != s.situation {
        note(format!("p{} #{} situation {} -> {}; {}", e, n, situation_name(s.situation), situation_name(situation), state(boma)));
    }
    now.situation = situation;
    let hit = AttackModule::is_infliction_status(boma, *COLLISION_KIND_MASK_HIT);
    if hit && !s.hit {
        note(format!("p{} #{} hit connects in {}; {}", e, n, status_name(status), state(boma)));
    }
    now.hit = hit;
    // A ported status, closely: its first 20 frames, then every fifth.
    if PORTED.contains(&status) && (now.in_status < 20 || now.in_status % 5 == 0) {
        note(format!("p{} #{} . {} +{}: {}", e, n, status_name(status), now.in_status, state(boma)));
    }
    SEEN[e] = now;
}

/// For a status that runs a source's code: " = <source>'s 0x<its number>".
fn source_of(status: i32) -> String {
    match SOURCE_NUMBERS.iter().find(|(here, _, _)| *here == status) {
        Some((_, src, theirs)) => format!(" = {}'s {:#x}", src, theirs),
        None => String::new(),
    }
}

/// At each of this character's starts: a fresh frame count, and a line saying which build it is.
pub unsafe extern "C" fn on_start(fighter: &mut L2CFighterCommon) {
    if !ON {
        return;
    }
    let entry = WorkModule::get_int(fighter.module_accessor, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if (0..8).contains(&entry) {
        FRAME[entry as usize] = 0;
        SEEN[entry as usize] = NONE;
        note(format!("p{} start: {} (generated {})", entry, NAME, BUILT));
        if !PROBED {
            PROBED = true;
            probe_kinetics(fighter.module_accessor);
        }
    }
}

static mut PROBED: bool = false;

/// THE PROBE, once a boot: where a fighter's kinetic module sets up a kinetic type. A fighter's own
/// types (99 and up: Rush Coil's jump, Dimensional Cape's steering) are set up there per fighter,
/// and finding the function in main statically did not converge; the live object names it. The
/// module is at the accessor's +0x68 and change_kinetic is its vtable's +0x118 (the lua_bind
/// wrapper, main 0x2043ab0); addresses are given from main's text start.
unsafe fn probe_kinetics(boma: *mut BattleObjectModuleAccessor) {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let module = *((boma as *const u8).add(0x68) as *const *const *const usize);
    if module.is_null() || (*module).is_null() {
        return;
    }
    let vtable = *module;
    let at = |slot: usize| (*vtable.add(slot / 8)).wrapping_sub(text);
    note(format!("probe: kinetic module vtable main+{:#x}; change_kinetic main+{:#x}, get_kinetic_type main+{:#x}, \
                  enable_energy main+{:#x}, get_energy main+{:#x}",
                 (vtable as usize).wrapping_sub(text), at(0x118), at(0x120), at(0x128), at(0x60)));
}
