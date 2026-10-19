//! THE LARIAT WINDOW, PUT WHERE INCINEROAR PUTS IT AND DETECTED THE WAY HE DETECTS IT.
//!
//! This replaces a point test. `whip_update_areas` used to raise the three area flags when the
//! victim's ORIGIN crossed x = -24, -10 and -6 behind the captor, on the reasoning that the y span
//! and the radius of the three `param_special_s` capsules "cannot change the answer". They do, and
//! the native recording (`work/pt18.log`, Incineroar vs Mario) measures by how much:
//!
//!     f68  victim RETURN  off=-30.50  area L=1      the window opens (ground)
//!     f69  victim RETURN  off=-27.70  -> SPECIAL_S_LARIAT, rate 1.2
//!     lariat f8           off= -0.10  -> the hit lands, victim to SWING_GAOGAEN_LARIAT
//!     (air whip: L=1 at -27.02, the hit at +3.38)
//!
//! The port opened the same window at -24, six units later on the ground and three in the air,
//! so a press at the same point of the window met the victim that much further through Pikachu:
//! every logged hit landed at off +5 to +11 against a 7.29 hitbox, and every miss was that race
//! lost. Natively the hit lands dead centre.
//!
//! WHY THE NUMBERS DIFFER: the areas are SEARCH shapes that test the victim's HURTBOXES, not his
//! position. Natively, 13.0.5:
//!
//!   * PLACEMENT. The rope's `bend` sends 0x25c84e475a to its owner at `bend_time`, the frame it
//!     rebounds the victim. Incineroar's link-event callback (main 0xaba3e0, slot 46 of his
//!     specializer table at 0x4fbe300) answers it in the whip's statuses by opening SearchModule
//!     shapes 0, 1 and 2 from `special_s_lariat`, `_lariat_end` and `_failure`: radius `size` on
//!     the node, which is `top` for all three (special_s_lariat_node, special_s_lariat_end_node and
//!     special_s_failure_node in his vl.prc), from (0, y1 + dy, x1) to (0, y2 + dy, x2). x goes in
//!     the bone's z, i.e. behind him, and in SPECIAL_S_THROW dy lifts the line toward the rope:
//!     dy = (rope_y - pos.y) * |x1| / |rope_x - pos.x|.
//!   * DETECTION. His search-hit callback (main 0xabdfd0, slot 48), reached for every fighter
//!     through the fighter's message-0xe handler (main 0x63f540 -> specializer vtable +0x180). In
//!     SPECIAL_S_THROW, a hit by shape 0 on SWING_THROWN_FIGHTER raises LARIAT_AREA and
//!     LARIAT_AREA_FIRST and stores |lariat x1 - lariat_end x1| as the area length; shape 1 raises
//!     LARIAT_END_AREA; shape 2 FAILURE_AREA. Each shape clears itself when it fires.
//!
//! The shape's first mask byte is 2, a search for HIT collisions, which is the victim's body. So the
//! window opens when the near edge of the body comes within 2 of the line, not when the origin
//! reaches it, and that is a different distance for every fighter and every pose. Which is why it
//! is the engine's to measure and not ours.
//!
//! A Pikachu's search hits go to Pikachu's callback, so this hooks the shared handler and makes
//! Incineroar's test, on Incineroar's shapes, for a Rat of Doom in its THROW. The flags it raises
//! are status flags, read by the THROW loop exactly as before.
use smash::app::{lua_bind::*, *};
use smash::hash40;
use smash::lib::lua_const::*;

use super::super::status::*;
use super::state;

/// The fighter's search-hit message handler, and its first six words in 13.0.5.
const SEARCH_HIT: usize = 0x63f540;
const SEARCH_HIT_HEAD: [u32; 6] = [0xfc1d0fe8, 0xf90007f5, 0xa9014ff4, 0xa9027bfd, 0x910083fd, 0x529ee008];

/// `BattleObjectModuleAccessor` +0xe0 is the SearchModule, and its vtable +0x60 opens a shape. It has
/// no lua_bind; `is_search` (+0x80) and `clear` (+0x58) do, and are used through those.
const SEARCH_MODULE: usize = 0xe0;
const SEARCH_SET: usize = 0x60;

/// Incineroar's scale over Pikachu's, from tools/scales.tsv (gaogaen 1.00, pikachu 0.96).
/// SearchModule multiplies every offset and the radius by its own scale (main 0x4bfd40 reads
/// module+0x334), which on Pikachu is Pikachu's. This is the same ratio tools/reach topscale puts
/// on every generated `top` anchor, so the shapes come out Incineroar's size in the world.
const AREA_SCALE: f32 = 1.00 / 0.96;

/// The shape exactly as main 0xaba804..0xaba87c lays it out on the stack before the +0x60 call.
#[repr(C, align(16))]
struct SearchShape {
    /// (0, y1 + dy, x1, 0): the capsule's first end, x1 in the bone's z.
    p1: [f32; 4],
    /// (0, y2 + dy, x2, 0).
    p2: [f32; 4],
    size: f32,
    pad0: u32,
    node: u64,
    /// 2: search HIT collisions.
    kind: u8,
    pad1: u8,
    /// 7.
    situation: u16,
    /// The one `stur x23` writes: 0x0201000100071f07, little-endian.
    masks: [u8; 8],
    last: u8,
    pad2: [u8; 3],
}

const _: () = assert!(std::mem::size_of::<SearchShape>() == 0x40);

/// The fifteen params, by name, with Incineroar's values (gaogaen/param/vl.prc, param_special_s):
///
///     special_s_lariat_size 2          special_s_lariat_end_size 2       special_s_failure_size 2
///     special_s_lariat_offset_x1 -24   special_s_lariat_end_offset_x1 -10 special_s_failure_offset_x1 -6
///     special_s_lariat_offset_y1 12    special_s_lariat_end_offset_y1 12  special_s_failure_offset_y1 12
///     special_s_lariat_offset_x2 -24   special_s_lariat_end_offset_x2 -10 special_s_failure_offset_x2 -6
///     special_s_lariat_offset_y2 2     special_s_lariat_end_offset_y2 2   special_s_failure_offset_y2 2
///
/// Shape id, name for the log, the flag a hit raises, and [size, x1, y1, x2, y2].
fn areas() -> [(i32, &'static str, i32, [&'static str; 5]); 3] {
    [
        (0, "lariat", *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA, [
            "special_s_lariat_size", "special_s_lariat_offset_x1", "special_s_lariat_offset_y1",
            "special_s_lariat_offset_x2", "special_s_lariat_offset_y2",
        ]),
        (1, "lariat_end", *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_END_AREA, [
            "special_s_lariat_end_size", "special_s_lariat_end_offset_x1", "special_s_lariat_end_offset_y1",
            "special_s_lariat_end_offset_x2", "special_s_lariat_end_offset_y2",
        ]),
        (2, "failure", *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_FAILURE_AREA, [
            "special_s_failure_size", "special_s_failure_offset_x1", "special_s_failure_offset_y1",
            "special_s_failure_offset_x2", "special_s_failure_offset_y2",
        ]),
    ]
}

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize
}

unsafe fn param(boma: *mut BattleObjectModuleAccessor, name: &str) -> f32 {
    WorkModule::get_param_float(boma, hash40("param_special_s"), hash40(name))
}

/// The victim's x in the captor's facing frame, for the log.
unsafe fn victim_off(boma: *mut BattleObjectModuleAccessor, entry: usize) -> Option<f32> {
    let vb = crate::victim::boma(state::swing_thrown_fighter(entry))?;
    Some((PostureModule::pos_x(vb) - PostureModule::pos_x(boma)) * PostureModule::lr(boma))
}

/// What the rope's 0x25c84e475a makes Incineroar do: open the three shapes. Called on the frame
/// the port rebounds the victim off the ropes, which is the frame the rope sends it.
pub(super) unsafe fn place(boma: *mut BattleObjectModuleAccessor) {
    let entry = entry_of(boma);
    let status = StatusModule::status_kind(boma);
    // His gate: the whip's own statuses (0x1dd, 0x1e1..0x1e5).
    let whip = status == *FIGHTER_STATUS_KIND_SPECIAL_S
        || status == RAT_STATUS_KIND_SPECIAL_S_THROW
        || status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || status == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || status == RAT_STATUS_KIND_SPECIAL_S_FAILURE
        || status == RAT_STATUS_KIND_SPECIAL_S_END;
    if !whip {
        return;
    }
    let module = *((boma as *const u8).add(SEARCH_MODULE) as *const *mut u64);
    if module.is_null() {
        return;
    }
    let set: extern "C" fn(*mut u64, i32, i32, *const SearchShape) =
        std::mem::transmute(*((*module) as *const usize).add(SEARCH_SET / 8));
    // The rope's position, which natively is status floats 0x1000007 / 0x1000008 and here is the
    // port's latch of the same two numbers (`update_rope_x`).
    let (rope_x, rope_y) = (state::rope_x(entry), state::rope_y(entry));
    let (pos_x, pos_y) = (PostureModule::pos_x(boma), PostureModule::pos_y(boma));
    let mut placed = String::new();
    for (id, _, _, names) in areas() {
        let size = param(boma, names[0]);
        let x1 = param(boma, names[1]);
        let y1 = param(boma, names[2]);
        let x2 = param(boma, names[3]);
        let y2 = param(boma, names[4]);
        let dy = if status == RAT_STATUS_KIND_SPECIAL_S_THROW {
            let d = rope_x - pos_x;
            let ratio = if d != 0.0 && !d.is_nan() { x1.abs() / d.abs() } else { 0.0 };
            (rope_y - pos_y) * ratio
        } else {
            0.0
        };
        if SearchModule::is_search(boma, id) {
            placed.push_str(&format!(" {id}:already-open"));
            continue;
        }
        let k = AREA_SCALE;
        let shape = SearchShape {
            p1: [0.0, (y1 + dy) * k, x1 * k, 0.0],
            p2: [0.0, (y2 + dy) * k, x2 * k, 0.0],
            size: size * k,
            pad0: 0,
            node: hash40("top"),
            kind: 2,
            pad1: 0,
            situation: 7,
            masks: [0x07, 0x1f, 0x07, 0x00, 0x01, 0x00, 0x01, 0x02],
            last: 0,
            pad2: [0; 3],
        };
        set(module, id, 0, &shape);
        placed.push_str(&format!(" {id}:x{x1:.0} y{y1:.0}..{y2:.0} r{size:.0} dy{dy:+.2}"));
    }
    crate::telemetry::sink::diag(format!(
        "[rat] LARIAT-AREA p{entry} rope rebound: opened Incineroar's search shapes on top,{placed} \
         (x{AREA_SCALE:.4}); victim at off={}",
        victim_off(boma, entry).map_or("-".to_string(), |o| format!("{o:.2}"))
    ));
}

/// Shuts any of the three that never fired, as THROW ends. His callback only acts on them in
/// THROW, so a shape left open past it can change nothing he does; this only makes sure none is
/// still searching when Pikachu is doing something else.
pub(super) unsafe fn close(boma: *mut BattleObjectModuleAccessor) {
    for (id, _, _, _) in areas() {
        if SearchModule::is_search(boma, id) {
            SearchModule::clear(boma, id);
        }
    }
}

/// His search-hit callback's THROW branch (main 0xabdfd0), for a Rat of Doom.
unsafe fn on_search_hit(fighter: *mut u8, msg: *mut u8) {
    if fighter.is_null() || msg.is_null() {
        return;
    }
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if boma.is_null() || utility::get_kind(&mut *boma) != *FIGHTER_KIND_PIKACHU {
        return;
    }
    if StatusModule::status_kind(boma) != RAT_STATUS_KIND_SPECIAL_S_THROW {
        return;
    }
    // The hit record: target battle object id at +0x24, shape id at +0x33 (main 0xabe018, 0xabe024).
    let rec = *(msg.add(0x10) as *const *const u8);
    if rec.is_null() {
        return;
    }
    let target = *(rec.add(0x24) as *const u32);
    let shape = *rec.add(0x33) as i32;
    let entry = entry_of(boma);
    if target != state::swing_thrown_fighter(entry) {
        return;
    }
    let Some((id, name, flag, _)) = areas().iter().copied().find(|(id, _, _, _)| *id == shape) else {
        return;
    };
    WorkModule::on_flag(boma, flag);
    SearchModule::clear(boma, id);
    if id == 0 {
        WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA_FIRST);
        // Instance float 0x52 for him, out of Pikachu's instance range (state.rs), so the latch.
        let len = (param(boma, "special_s_lariat_offset_x1")
            - param(boma, "special_s_lariat_end_offset_x1"))
        .abs();
        state::set_lariat_area_length(entry, len);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] LARIAT-AREA p{entry} search hit: {name} (shape {id}) touched the victim at off={} \
         on THROW frame {:.0} (native Mario: lariat at -30.50 ground, -27.02 air)",
        victim_off(boma, entry).map_or("-".to_string(), |o| format!("{o:.2}")),
        MotionModule::frame(boma)
    ));
}

#[skyline::hook(offset = SEARCH_HIT)]
unsafe fn fighter_search_hit(fighter: *mut u8, msg: *mut u8) -> u64 {
    let ret = call_original!(fighter, msg);
    on_search_hit(fighter, msg);
    ret
}

pub(super) fn install() {
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let code = (text + SEARCH_HIT) as *const u32;
        let got: Vec<u32> = (0..SEARCH_HIT_HEAD.len()).map(|i| *code.add(i)).collect();
        if got.as_slice() != SEARCH_HIT_HEAD {
            crate::telemetry::sink::diag(format!(
                "[rat] LARIAT-AREA not installed: main+{SEARCH_HIT:#x} is {got:08x?}, 13.0.5 has {SEARCH_HIT_HEAD:08x?}"
            ));
            return;
        }
        skyline::install_hook!(fighter_search_hit);
        crate::telemetry::sink::diag(format!(
            "[rat] LARIAT-AREA armed at main+{SEARCH_HIT:#x}: the whip's areas are Incineroar's search shapes"
        ));
    }
}
