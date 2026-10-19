//! The game's `phx::Vector3f` IS FOUR LANES, and every out-parameter of that type goes through here.
//!
//! skyline_smash declares `Vector3f` as three `f32`s, 12 bytes. The game's is a SIMD vector: x, y, z
//! and a padding lane, 16 bytes, 16-aligned. Its own caller of `sv_battle_object::joint_global_position`
//! (main 0x1f9e190) reads the result back with `ldr q0, [sp, #0x20]`, a 16-byte load. So a native that
//! fills one writes all 16, and handing it a 12-byte Rust local lets the fourth lane -- a zero -- land
//! on whatever the compiler put next to it.
//!
//! THAT CRASHED THE GAME MID-WHIP ON 2026-10-19. `rope_joint`'s `Vector3f` sat under a saved return
//! address; the zero lane wiped its low 32 bits, and the function returned to 0x2300000000 (crash
//! 01792399761: an instruction abort on MainThread with PC = LR = 0x2300000000, the stack full of the
//! plugin's own 0x234c6xxxxx code pointers). Every other call site had the same overrun and was only
//! lucky in what sat beside it. `tools/check.sh` gate 4q keeps the raw call out of the rest of the tree.
use smash::app::lua_bind::ModelModule;
use smash::app::BattleObjectModuleAccessor;
use smash::phx::{Hash40, Vector3f};

/// `phx::Vector3f` as the game lays it out.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Lanes4 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

/// `ModelModule::joint_global_position`, with the game's 16-byte vector behind it. `out` keeps its
/// value when the native writes nothing, so callers' "unwritten" sentinels still work.
pub unsafe fn joint_global_position(boma: *mut BattleObjectModuleAccessor, joint: Hash40, out: &mut Vector3f, global: bool) {
    let mut v = Lanes4 { x: out.x, y: out.y, z: out.z, w: 0.0 };
    ModelModule::joint_global_position(boma, joint, &mut v as *mut Lanes4 as *mut Vector3f, global);
    out.x = v.x;
    out.y = v.y;
    out.z = v.z;
}

/// `ModelModule::joint_global_rotation`, the same way: it fills the same four-lane type.
pub unsafe fn joint_global_rotation(boma: *mut BattleObjectModuleAccessor, joint: Hash40, out: &mut Vector3f, global: bool) {
    let mut v = Lanes4 { x: out.x, y: out.y, z: out.z, w: 0.0 };
    ModelModule::joint_global_rotation(boma, joint, &mut v as *mut Lanes4 as *mut Vector3f, global);
    out.x = v.x;
    out.y = v.y;
    out.z = v.z;
}
