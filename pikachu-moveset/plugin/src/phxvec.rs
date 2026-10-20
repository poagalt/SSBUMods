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

/// `ModelModule::set_joint_translate`, its vector passed as the game's four lanes.
pub unsafe fn set_joint_translate(boma: *mut BattleObjectModuleAccessor, joint: Hash40, x: f32, y: f32, z: f32, a: bool, b: bool) {
    let v = Lanes4 { x, y, z, w: 0.0 };
    ModelModule::set_joint_translate(boma, joint, &v as *const Lanes4 as *const Vector3f, a, b);
}

/// `EffectModule::req_follow`, its position and rotation passed as the game's four lanes.
#[allow(clippy::too_many_arguments)]
pub unsafe fn req_follow(
    boma: *mut BattleObjectModuleAccessor,
    effect: Hash40,
    joint: Hash40,
    pos: (f32, f32, f32),
    rot: (f32, f32, f32),
    size: f32,
    a7: bool,
    a8: u32,
    a9: i32,
    a10: i32,
    a11: i32,
    a12: i32,
    a13: bool,
    a14: bool,
) -> u64 {
    let p = Lanes4 { x: pos.0, y: pos.1, z: pos.2, w: 0.0 };
    let r = Lanes4 { x: rot.0, y: rot.1, z: rot.2, w: 0.0 };
    smash::app::lua_bind::EffectModule::req_follow(
        boma,
        effect,
        joint,
        &p as *const Lanes4 as *const Vector3f,
        &r as *const Lanes4 as *const Vector3f,
        size,
        a7,
        a8,
        a9,
        a10,
        a11,
        a12,
        a13,
        a14,
    )
}
