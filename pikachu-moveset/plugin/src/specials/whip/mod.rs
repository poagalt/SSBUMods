// Alolan Whip, transcribed from Incineroar's own status functions.
//
// THIS IS A REWRITE, AND ADR 0006 SAYS WHY. The module this replaces was reimplemented from a
// description of what the move does and then patched across seven playtest rounds, each of which
// fixed something real and left the move broken a new way. Nothing here is written from a
// description. Every function below is a transcription of a specific decompiled function at a
// named address, and the source is quoted above each one so the two can be read side by side.
//
// WHERE THE SOURCE COMES FROM, so it can be regenerated rather than trusted:
//
//     bash tools/disasm/target/release/disasm.exe \
//       vendor/nro/prebuilt/nro/release/lua2cpp_gaogaen.nro --statusmap 0x7100000480
//
// recovers all 98 of Incineroar's status functions with their status kind and line, because the
// NRO exports exactly one symbol for its status scripts and every function is an unnamed static.
// Then `bash tools/decomp.sh gaogaen <addr>` decompiles one to annotated C.
//
//     status                         line   address
//     FIGHTER_STATUS_KIND_SPECIAL_S  PRE    0x7100003c90
//     FIGHTER_STATUS_KIND_SPECIAL_S  MAIN   0x7100004070
//     ..._SPECIAL_S_THROW            PRE    0x71000044e0
//     ..._SPECIAL_S_THROW            MAIN   0x71000048c0
//     ..._SPECIAL_S_THROW            END    0x7100004ba0
//     ..._SPECIAL_S_SHOULDER         PRE    0x7100005170
//     ..._SPECIAL_S_LARIAT           PRE    0x7100005870
//     ..._SPECIAL_S_FAILURE          PRE    0x7100006310
//     ..._SPECIAL_S_END              PRE    0x7100006b70
//
// NOT REGISTERED YET. A half-transcribed move sharing its statuses with a half-patched one is
// worse than either, so `install` is not called from `specials::install` until every status here
// is transcribed. The old `specials/specials/mod.rs` still owns the move in the shipped build.
pub mod state;
// The catch, which is the one thing Incineroar's own code does not do. See catch.rs.
mod catch;
// The lariat window, on Incineroar's own search shapes. See areas.rs.
mod areas;
// What a connecting follow-up does to the victim: Incineroar's hit, hit event and release. See hit.rs.
mod hit;

// ==== WHAT OF `gaogaen/param_special_s` THIS MODULE DOES NOT USE, AND WHY ====
//
// `tools/check-srcparams.sh` requires every param in the source object to be either read or
// declined here with a reason. These are the declines, grouped by why.
//
// READ BY THE VICTIM'S STATUS, NOT BY OURS. `docs/the-recording.md` catches these arriving on the
// victim: `mario1 ControlModule::start_clatter(85, 0, 5, ...)`, where 85/0/5 are exactly these
// three off the CAPTOR's param object. Our side never reads them; `src/params` answers them when
// the victim's status asks, which is the whole point of that module.
//   NOT MODELLED: special_s_catch_clatter_damage_mul_frame_add
//   NOT MODELLED: special_s_catch_clatter_dec_frame
//
// READ BY THE SOURCE'S PROLOGUE AND USED BY NO BRANCH OF IT. `0x710001d4b0` hoists twelve param
// reads before its dispatch -- generated code evaluates all its locals up front -- and these two
// are then never referenced by any of the six branches. Reading a param has no side effect, so
// omitting them changes nothing.
//   NOT MODELLED: special_air_s_catch_accel_y
//   NOT MODELLED: special_air_s_catch_speed_y_max
//
// ==== AND THE THREE `check-callparity.sh` ENTRIES FOR THIS MODULE, EACH READ ====
//
// That report says "read, do not gate", so these are read. All three are the same two mechanisms
// as the declines above, seen from the other side -- the tool matches on a CALL appearing
// anywhere in the module, so a value we obtain differently counts as missing.
//
//   KineticModule::get_sum_speed_y   `0x710001d4b0`'s hoisted prologue reads sum_x AND sum_y; the
//                                    only branch that could use sum_y is the air catch, through
//                                    `special_air_s_catch_accel_y` and `_catch_speed_y_max`,
//                                    which are declined right above on the same evidence. We read
//                                    sum_x, which `special_s_catch_speed_x_mul` does use.
//
//   WorkModule::get_param_int        the same prologue's three `special_s_catch_clatter_*` reads.
//                                    Those are the VICTIM's to ask for, and `src/params` answers
//                                    them when the victim's status does -- so nothing on our side
//                                    calls `get_param_int` at all.
//
//   WorkModule::set_float            `SpecialSThrow/main_loop.c:319` and `:386` store the victim's
//                                    `PostureModule::pos_x` into
//                                    FIGHTER_GAOGAEN_INSTANCE_WORK_ID_FLOAT_SPECIAL_S_LARIAT_
//                                    AREA_HIT_POS_X. That id is Incineroar's namespace and means
//                                    something else on Pikachu, which `tools/check-status.sh`
//                                    refuses -- so the same value lives in
//                                    `whip::state::LARIAT_AREA_HIT_POS_X` instead. The behaviour
//                                    is present; the call cannot be.
//
// THE CAPSULE DIMENSIONS BEYOND x1 ARE READ NOW, in areas.rs, which opens the three areas as the
// SearchModule shapes they are. This block used to decline them on the grounds that the y span
// and the radius "cannot change the answer"; the native recording says they change it by six
// units (see areas.rs), and that was the lariat whiff.
//
// THE ROPE FLIGHT, AND THIS GROUP IS A LEAD RATHER THAN A DEAD END. These govern how the victim
// travels to the ropes and back, and the names are worth reading closely:
//
//     special_s_through_target_speed              11.2
//     special_s_through_target_return_speed        2.8
//     special_s_through_target_cancel_frame        30
//     special_s_through_target_speed_no_rope       1.6
//     special_s_through_target_cancel_frame_no_rope 30
//     special_s_through_target_speed_over_rope     1.6
//     special_s_through_target_motion_frame_fix    8
//     special_s_through_target_return_motion_frame_fix 8
//
// THE GAME HAS A DEFINED NO-ROPE CASE, which is exactly the case ADR 0004 puts this port in
// permanently. `_no_rope` and `_over_rope` mean Incineroar's own move already has to cope with
// there being no ropes to throw into, and the numbers for it are right here. Nothing reads them in
// the gaogaen NRO, so the code that applies them is the native rope/throw handler -- but the
// VALUES are the game's answer to the port's own situation, and driving the throw from them is the
// obvious next step for this move. Declined now because how they are applied is not yet known, and
// a speed applied the wrong way is worse than a speed not applied.
//   NOT MODELLED: special_s_through_target_speed special_s_through_target_return_speed
//   NOT MODELLED: special_s_through_target_cancel_frame special_s_through_target_speed_no_rope
//   NOT MODELLED: special_s_through_target_cancel_frame_no_rope
//   NOT MODELLED: special_s_through_target_speed_over_rope
//   NOT MODELLED: special_s_through_target_motion_frame_fix
//   NOT MODELLED: special_s_through_target_return_motion_frame_fix
//
// THE ONCE-PER-AIRTIME LOCKOUT. `state::invalid_special_air_s` is the flag this frame count feeds,
// and nothing in the NRO reads the param -- the engine enforces it, in a per-kind case Pikachu
// never reaches. `special_s_main` and `air_whip_refresh` are the port's version of the rule.
//   NOT MODELLED: special_s_invalid_capture_frame
//
// REVENGE'S CRITICAL-HIT ZOOM, not the Final Smash camera as this line used to say. A Revenge-boosted
// lariat asks main 0x696720 for the zoom (Incineroar's slot 36, ported in hit.rs), and that helper
// reads these seven straight out of the fighter's param TABLE, never through get_param -- so this
// module does not read them; tools/gen-vlprc.sh adds Incineroar's values to Pikachu's own vl.prc.
//   NOT MODELLED: critical_frame critical_slow_rate critical_zoom_rate critical_zoom_in_frame
//   NOT MODELLED: critical_camera_offset_x critical_camera_offset_y critical_1_on_1

use super::status::*;
use {
    smash::{
        lua2cpp::*,
        phx::*,
        app::{lua_bind::*, sv_kinetic_energy, KineticUtility, *},
        lib::{lua_const::*, L2CValue},
        hash40,
    },
    smashline::{*, Priority::*},
};

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize
}

/// The `pre` line every one of the six whip statuses shares, argument for argument.
///
/// SOURCE, `FIGHTER_STATUS_KIND_SPECIAL_S` PRE at gaogaen 0x7100003c90:
///
///     StatusModule::init_settings(boma, SITUATION_KIND_NONE, FIGHTER_KINETIC_TYPE_UNIQ,
///         GROUND_CORRECT_KIND_KEEP, GROUND_CLIFF_CHECK_KIND_NONE, true,
///         FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_FLAG, ..._NONE_INT, ..._NONE_FLOAT, 0)
///     FighterStatusModuleImpl::set_fighter_status_data(boma, false,
///         FIGHTER_TREADED_KIND_NO_REAC, false, false, false,
///         FIGHTER_LOG_MASK_FLAG_ACTION_CATEGORY_ATTACK
///             | FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_SPECIAL_S
///             | FIGHTER_LOG_MASK_FLAG_ACTION_TRIGGER_ON,
///         <status attr>, FIGHTER_POWER_UP_ATTACK_BIT_SPECIAL_S, 0)
///
/// THE KINETIC TYPE HERE IS UNIQ, AND IT DOES NOT SURVIVE THE FRAME. `init_settings` declares
/// FIGHTER_KINETIC_TYPE_UNIQ for all six of these statuses, and then `whip_kinetics_enter`
/// immediately overrides it with GROUND_STOP on the ground or FALL in the air -- which is not
/// visible in this function at all, and was only established by recording Incineroar playing the
/// move. Transcribing this `pre` faithfully and stopping there would have produced a move on the
/// wrong kinetic type, which is worth remembering the next time a status looks fully understood.
///
/// Only the status attribute differs between the six, so it is the one parameter: the catch passes
/// FIGHTER_STATUS_ATTR_START_TURN and the throw passes FIGHTER_STATUS_ATTR_DISABLE_TURN_DAMAGE.
unsafe fn whip_pre(fighter: &mut L2CFighterCommon, status_attr: i32) -> L2CValue {
    let boma = fighter.module_accessor;
    // A whip status is starting, so the previous transition's two end lines are both behind us
    // and the next one may run its body again. See `end_line_first`.
    let entry = entry_of(boma);
    if entry < 8 {
        END_BODY_DONE[entry] = false;
    }
    StatusModule::init_settings(
        boma,
        SituationKind(*SITUATION_KIND_NONE),
        *FIGHTER_KINETIC_TYPE_UNIQ,
        *GROUND_CORRECT_KIND_KEEP as u32,
        GroundCliffCheckKind(*GROUND_CLIFF_CHECK_KIND_NONE),
        true,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_FLAG,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_INT,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_FLOAT,
        0,
    );
    FighterStatusModuleImpl::set_fighter_status_data(
        boma,
        false,
        *FIGHTER_TREADED_KIND_NO_REAC,
        false,
        false,
        false,
        (*FIGHTER_LOG_MASK_FLAG_ACTION_CATEGORY_ATTACK
            | *FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_SPECIAL_S
            | *FIGHTER_LOG_MASK_FLAG_ACTION_TRIGGER_ON) as u64,
        status_attr as u32,
        *FIGHTER_POWER_UP_ATTACK_BIT_SPECIAL_S as u32,
        0,
    );
    0.into()
}

/// The whip's kinetic setup, transcribed from the RECORDED sequence rather than the source tree.
///
/// WHY A RECORDING AND NOT THE SOURCE, since ADR 0006 says transcribe. The source exists: every
/// one of Incineroar's six side-B statuses calls `FUN_710001d4b0` at gaogaen 0x710001d4b0, which
/// is 62 kinetic calls over 748 lines of decompiled C. But it dispatches on the current status
/// through a six-deep nest of inverted conditions and then on the situation and on a bool
/// argument, and it contains TWO `change_kinetic(GROUND_STOP)` sites in different branches that
/// produce an identical observable. Reading which one runs out of that is not transcription, it is
/// reconstruction, and a reconstruction is what the module this replaces was made of.
///
/// So the branch was measured instead. `src/telemetry/enginetrace.rs` hooks change_kinetic,
/// enable_energy and clear_unable_energy and tags each call with the status and motion it came
/// from; `KineticUtility::clear_unable_energy` is the decisive one because it passes its argument
/// directly rather than through the lua stack. Incineroar's own side-B, on the ground and in the
/// air, then prints its kinetic setup in execution order:
///
///   GROUND, mot=special_s_start                 AIR, mot=special_air_s_start
///   ----------------------------------          ----------------------------------
///   change_kinetic(GROUND_STOP)                 change_kinetic(FALL)
///                                               enable_energy(STOP)
///   clear_unable_energy(MOTION)                 clear_unable_energy(MOTION)
///   clear_unable_energy(CONTROL)                clear_unable_energy(CONTROL)
///   enable_energy(MOTION)                       enable_energy(MOTION)
///   clear_unable_energy(GRAVITY)                clear_unable_energy(GRAVITY)
///   clear_unable_energy(CONTROL)                clear_unable_energy(CONTROL)
///   clear_unable_energy(STOP)                   clear_unable_energy(STOP)
///
/// identical across every repetition, and the air path is the ground path with two calls swapped
/// in at the front. This function IS that table.
///
/// AND IT CORRECTS SOMETHING THE OLD MODULE HAD WRONG IN EVERY STATUS. `init_settings` declares
/// FIGHTER_KINETIC_TYPE_UNIQ for all six of these statuses -- that much was transcribed from the
/// source correctly -- and then this setup immediately overrides it with GROUND_STOP on the ground
/// and FALL in the air. The old module passed MOTION for some statuses and GROUND_STOP for others,
/// reasoning about which one "should" carry him, and never enabled the STOP energy at all. That is
/// most of what "the timing is messed up" was.
///
/// `reset_energy` pushed the way the source pushes it: SEVEN arguments, always.
///
/// `sv_kinetic_energy::*` take nothing but `lua_state_agent`; the arguments go through the lua
/// stack, which is why a function hook sees none of them and the recording never contained a
/// single one of these calls.
unsafe fn reset_energy(fighter: &mut L2CFighterCommon, id: i32, kind: i32, third: f32) {
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(id as u64));
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(kind as u64));
    // Zero in every call but one: the SPECIAL_S air branch passes `get_sum_speed_x` here.
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(third));
    for _ in 0..4 {
        fighter.agent.push_lua_stack(&mut L2CValue::new_num(0.0));
    }
    sv_kinetic_energy::reset_energy(fighter.lua_state_agent);
}

/// `set_speed(id, v, 0)` -- three arguments, the third always zero.
unsafe fn set_speed(fighter: &mut L2CFighterCommon, id: i32, v: f32) {
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(id as u64));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(v));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(0.0));
    sv_kinetic_energy::set_speed(fighter.lua_state_agent);
}

/// `set_brake(id, v, 0)` -- three arguments, the third always zero.
unsafe fn set_brake(fighter: &mut L2CFighterCommon, id: i32, v: f32) {
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(id as u64));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(v));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(0.0));
    sv_kinetic_energy::set_brake(fighter.lua_state_agent);
}

/// `set_speed_mul(id, v)` -- two arguments.
unsafe fn set_speed_mul(fighter: &mut L2CFighterCommon, id: i32, v: f32) {
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(id as u64));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(v));
    sv_kinetic_energy::set_speed_mul(fighter.lua_state_agent);
}

/// THE WHOLE KINETIC BEHAVIOUR OF ALL SIX WHIP STATUSES, WHICH IS ONE FUNCTION AND NOT THREE.
///
/// This replaces `whip_kinetics_enter`, `_throw` and `_followup`, which were reconstructed from
/// `docs/the-recording.md`. They are gone because the game does not have three functions. It has
/// one, at gaogaen `0x710001d4b0`, and every whip status main calls it:
///
///     SPECIAL_S          main  0x71000042f4  ->  0x710001d4b0
///     SPECIAL_S_THROW    main  0x7100004ad8  ->  0x710001d4b0
///     SPECIAL_S_SHOULDER main  0x7100005750  ->  0x710001d4b0
///     SPECIAL_S_LARIAT   main  0x7100006080  ->  0x710001d4b0
///     SPECIAL_S_FAILURE  main  0x71000068f0  ->  0x710001d4b0
///     SPECIAL_S_END      main  0x7100007150  ->  0x710001d4b0
///
/// It reads the current status out of the agent's global table and branches on it, so the faithful
/// port is ONE transcription with the same branch -- not three summaries of what a trace happened
/// to show. The difference is not cosmetic. The old `_enter` was the `!MOVE` branch with its air
/// `reset_energy(STOP, .., sum_speed_x, ..)` missing AND the `MOVE` branch's extra `clear(GRAVITY)`
/// and `clear(STOP)` mixed in: two mutually exclusive paths merged into one. That is precisely the
/// failure mode ADR 0006 exists to stop, and it is why the port's kinetics never matched.
///
/// WHY THE RECORDING COULD NOT HAVE GOT THIS RIGHT, and this is the general lesson: every
/// `sv_kinetic_energy` call here is a lua-stack call, so it carries no arguments a hook can read
/// and `enginetrace` never logged one. The recording remains ground truth for WHICH branch runs.
/// It was never capable of being ground truth for what is INSIDE a branch.
///
/// `flag` is the source's second parameter. ALL SIX CALL SITES PASS TRUE -- each is a literal
/// `mov w1, #0x1` into an `L2CValue` ctor immediately before the `bl` -- so the `!flag`
/// sub-branches are unreachable in practice. Kept as a parameter because that is the source's
/// shape and because `whip_move_flags` passes it too.
///
/// NOT EVERY PARAM THE SOURCE READS IS READ HERE. The prologue of `0x710001d4b0` fetches twelve
/// values up front -- generated code hoists all its locals -- but `special_air_s_catch_accel_y`,
/// `special_air_s_catch_speed_y_max` and the three `special_s_catch_clatter_*` are never used by
/// any branch. Reading a param has no side effect, so omitting them changes nothing; the clatter
/// three are read by the VICTIM's status, not by this one (see `docs/the-recording.md`, where
/// `start_clatter(85, 0, 5, ..)` arrives on `mario1`).
unsafe fn whip_kinetics(fighter: &mut L2CFighterCommon, flag: bool) {
    let boma = fighter.module_accessor;
    // The source reads `agent->global_table[9]`; this is the engine's own cache of that value.
    let status = StatusModule::status_kind(boma);
    let ground = fighter.global_table[0x16] == *SITUATION_KIND_GROUND;

    let motion = *FIGHTER_KINETIC_ENERGY_ID_MOTION;
    let gravity = *FIGHTER_KINETIC_ENERGY_ID_GRAVITY;
    let control = *FIGHTER_KINETIC_ENERGY_ID_CONTROL;
    let stop = *FIGHTER_KINETIC_ENERGY_ID_STOP;

    if status == *FIGHTER_STATUS_KIND_SPECIAL_S {
        // The catch itself. Two paths, chosen by the MOVE flag that `whip_move_flags` toggles:
        // before the slide starts (and after it ends) the body is held still; during the slide the
        // motion energy drives it at `special_s_start_speed_mul`.
        if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE) {
            if !flag {
                if ground {
                    KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_GROUND_STOP);
                } else {
                    KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_FALL);
                }
            } else if ground {
                KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_GROUND_STOP);
            } else {
                KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_FALL);
                // THE CALL THE RECORDING COULD NOT SEE, and the one that carries a real value:
                // the third argument is the airborne carry-over speed.
                let sum_x =
                    KineticModule::get_sum_speed_x(boma, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN);
                reset_energy(fighter, stop, *ENERGY_STOP_RESET_TYPE_AIR, sum_x);
                KineticModule::enable_energy(boma, stop);
            }
            KineticUtility::clear_unable_energy(motion, boma);
            KineticUtility::clear_unable_energy(control, boma);
        } else {
            if !flag {
                return;
            }
            if ground {
                reset_energy(fighter, motion, *ENERGY_MOTION_RESET_TYPE_GROUND_TRANS, 0.0);
                set_speed_mul(fighter, motion, WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_s_start_speed_mul")));
            } else {
                reset_energy(fighter, motion, *ENERGY_MOTION_RESET_TYPE_AIR_TRANS, 0.0);
                set_speed_mul(fighter, motion, WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_air_s_start_speed_mul")));
            }
            KineticModule::enable_energy(boma, motion);
            KineticUtility::clear_unable_energy(gravity, boma);
            KineticUtility::clear_unable_energy(control, boma);
            KineticUtility::clear_unable_energy(stop, boma);
        }
    } else if status == RAT_STATUS_KIND_SPECIAL_S_THROW {
        // The throw keeps whatever the catch left moving and brakes it -- no `change_kinetic` at
        // all, which is why the throw's `init_settings` passes GROUND_CORRECT_KIND_KEEP.
        KineticUtility::clear_unable_energy(motion, boma);
        KineticUtility::clear_unable_energy(gravity, boma);
        KineticUtility::clear_unable_energy(control, boma);
        if !flag {
            return;
        }
        let sum_x = KineticModule::get_sum_speed_x(boma, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN);
        if ground {
            reset_energy(fighter, stop, *ENERGY_STOP_RESET_TYPE_GROUND, 0.0);
            set_speed(fighter, stop, sum_x * WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_s_catch_speed_x_mul")));
            set_brake(fighter, stop, WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_s_catch_brake_x")));
        } else {
            reset_energy(fighter, stop, *ENERGY_STOP_RESET_TYPE_AIR, 0.0);
            set_speed(fighter, stop, sum_x * WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_air_s_catch_speed_x_mul")));
            set_brake(fighter, stop, WorkModule::get_param_float(boma, hash40("param_special_s"), hash40("special_air_s_catch_brake_x")));
        }
        KineticModule::enable_energy(boma, stop);
    } else if status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || status == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || status == RAT_STATUS_KIND_SPECIAL_S_FAILURE
    {
        // THE THREE FOLLOW-UPS ARE BYTE-FOR-BYTE THE SAME BRANCH in the source -- three separate
        // `else` blocks with identical bodies -- except that FAILURE gates the reset on `flag`
        // while SHOULDER and LARIAT do not. Since every caller passes true, the gate never differs;
        // it is written out anyway so the diff against the source is checkable.
        let gated = status != RAT_STATUS_KIND_SPECIAL_S_FAILURE || flag;
        if gated {
            if ground {
                reset_energy(fighter, motion, *ENERGY_MOTION_RESET_TYPE_GROUND_TRANS, 0.0);
            } else {
                reset_energy(fighter, motion, *ENERGY_MOTION_RESET_TYPE_AIR_TRANS, 0.0);
            }
            KineticModule::enable_energy(boma, motion);
        }
        KineticUtility::clear_unable_energy(gravity, boma);
        KineticUtility::clear_unable_energy(control, boma);
        KineticUtility::clear_unable_energy(stop, boma);
    } else if status == RAT_STATUS_KIND_SPECIAL_S_END {
        // Four clears and nothing else: hand every energy back to the common movement code.
        KineticUtility::clear_unable_energy(motion, boma);
        KineticUtility::clear_unable_energy(gravity, boma);
        KineticUtility::clear_unable_energy(control, boma);
        KineticUtility::clear_unable_energy(stop, boma);
    }
    // Any other status falls through to the source's `LAB_710001ef68`, which is the bare return.
}

/// `FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_START` / `_MOVE_END` -> `_MOVE`, gaogaen
/// `0x7100023730`, called from SPECIAL_S main when `StopModule::is_stop` is true.
///
/// The ACMD script raises MOVE_START and MOVE_END at the frames the slide should begin and end;
/// this converts either edge into the steady MOVE flag and RE-RUNS THE KINETICS IMMEDIATELY, which
/// is how the whip changes from held-still to sliding mid-status without a status change. Both
/// re-runs pass `true`.
///
/// These three are STATUS work, not instance work, so they go through `WorkModule` directly -- see
/// the note in `state.rs` about which of gaogaen's work ids are safe to reuse and why.
unsafe fn whip_move_flags(fighter: &mut L2CFighterCommon, skip: bool) {
    if skip {
        return;
    }
    let boma = fighter.module_accessor;
    if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_START) {
        WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_START);
        WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE);
        whip_kinetics(fighter, true);
    }
    if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_END) {
        WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_END);
        WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE);
        whip_kinetics(fighter, true);
    }
}

/// RELEASING THE VICTIM, gaogaen `0x71000206c0`, called from SHOULDER, LARIAT and FAILURE
/// `status_end`, and inlined verbatim at the end of SPECIAL_S_THROW.
///
/// THIS IS THE FUNCTION THE PORT HAS BEEN GUESSING AT FOR SEVEN ROUNDS. `docs/the-recording.md`
/// records that the port's first two attempts -- `CatchModule::set_catch(boma, victim_id)` to claim
/// and `CaptureModule::capture_cut(..)` to release -- are both calls the real fighters never make,
/// and that Donkey Kong ends a carry with `CatchModule::catch_cut`. Incineroar does something
/// different again, and this is it: he does not cut the catch at all. He tears down the LINK.
///
/// The events are two hash40s that resolve to nothing. `tools/hash40.sh` reports them as 24 and 20
/// characters with every source searched, which means the L2C compiler baked them from strings that
/// are in neither the executable nor the archive. They are passed as literals, the same way
/// `docs/the-recording.md` carries `0x2a5eaa0cb9` unresolved. A hash is all the engine wants.
/// RETURNS WHETHER IT ACTUALLY RELEASED. The source returns 0 from the path that tore the link
/// down and 1 from both early bail-outs, and `whip_followup_loop` reads that value -- it clears the
/// stored victim id only when the teardown really happened. Inverted to a plain `bool` here, since
/// `true` meaning "released" reads the way the call site uses it.
unsafe fn whip_release(fighter: &mut L2CFighterCommon) -> bool {
    // THE GUARD IS THE NEXT STATUS, AND THE ONE THAT WAS HERE INSTEAD IS THE WHOLE REGRAB BUG.
    //
    // `if CaptureModule::is_capture(boma) { return false }` stood at the top of this function and
    // is nowhere in the source. It was justified as "a Pikachu who got grabbed mid-whip must not
    // tear down the grab holding him", which is a real concern and the wrong predicate:
    //
    //     CATCH p0 starting: mine is_catch=false ignore_catching=false is_capture=TRUE
    //       | 0x10000 st=WAIT(0x0) is_capture=true ignore_catching=false captured_by=0x0
    //
    // `is_capture` is TRUE ON THE CAPTOR TOO. Ten of the twelve grab attempts in pt23 read it
    // that way on Pikachu himself. So the guard fired on every single whip -- precisely when the
    // release was needed -- and returned before `drop_capture` could clear the engine's record
    // off the victim. Mario is sitting in WAIT in that line with `captured_by=0x0`, which is
    // Pikachu, and a fighter the engine believes is captured cannot be caught by anybody.
    //
    // That is "grab after whip and cargo throw is still broken", and it survived the previous
    // round because the previous round blamed the `End` line. `End` fires fine -- 129 times in
    // pt23, and the up-B now costs its double jump, which is the same mechanism proving itself.
    //
    // WHAT THE SOURCE ACTUALLY GUARDS ON, `SpecialSThrow_end` `0x7100004ba0`, first statement:
    //
    //     next = globalTable[0xb]
    //     if next != SPECIAL_S_SHOULDER && next != SPECIAL_S_LARIAT
    //     && next != SPECIAL_S_FAILURE  && next != SPECIAL_S_END { <the whole teardown> }
    //
    // The same shape as DK's shoulder `exit.c`: do not let go of the victim when the status you
    // are leaving for is another part of the same move. Nothing about being captured.
    let next = &fighter.global_table[0xb];
    if *next == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || *next == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || *next == RAT_STATUS_KIND_SPECIAL_S_FAILURE
        || *next == RAT_STATUS_KIND_SPECIAL_S_END
    {
        return false;
    }
    whip_release_teardown(fighter);
    true
}

/// The body of the release, with the next-status guard already decided.
///
/// Split out because `whip_followup_loop`'s watchdog calls the release from inside a main loop,
/// where `globalTable[0xb]` holds whatever the last transition left there and answering the
/// guard with it would be reading a stale value as if it were a decision.
unsafe fn whip_release_teardown(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let link = *LINK_NO_CAPTURE;

    // The rope article is retired here in the source, under `if !is_flag(THROW_ROPE_END)`.
    if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE_END) {
        rope_end(boma);
    }

    if LinkModule::is_link(boma, link) {
        // `link` splices the slot into both the parent and the child list, so the fighter being
        // thrown is reachable as this object's PARENT here and as its NODE below. Both directions
        // are torn down, in this order.
        //
        // `get_parent_id(.., TRUE)` -- the source passes true and this passed false.
        let parent = LinkModule::get_parent_id(boma, link, true);
        let thrown = state::swing_thrown_fighter(entry_of(boma));
        if parent as u32 == thrown {
            // `!is_flag(THROW_ROPE_END)`, and the event hash is the same one the node event uses.
            // This read `is_flag(FLAG_HIT)` -- the wrong flag, un-negated -- and sent
            // `0x18f836a168`, a hash that appears nowhere in the decomp, nowhere in
            // `docs/the-recording.md` and nowhere else in this repository. Both come straight out
            // of `SpecialSThrow_end` now.
            if !WorkModule::is_flag(
                boma,
                *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE_END,
            ) {
                LinkModule::send_event_parents(boma, link, Hash40 { hash: 0x1465ed7a5c });
            }
            LinkModule::unlink(boma, link);
        }
    }
    // A SIBLING OF THE BLOCK ABOVE, NOT NESTED INSIDE IT. The port had it nested, so the node
    // direction was only ever torn down when the parent direction still existed -- and a victim
    // who had already unlinked themselves left our side of the link standing.
    if LinkModule::is_linked(boma, link) {
        LinkModule::send_event_nodes(boma, link, Hash40 { hash: 0x1465ed7a5c }, 0);
        if LinkModule::is_link(boma, link) {
            LinkModule::unlink(boma, link);
        }
    }
    // ---- BELOW HERE IS NOT PART OF THE TRANSCRIPTION ----
    //
    // A RELEASE SAFETY NET, AND IT EXISTS BECAUSE ADR 0004 REMOVES THE NORMAL WAY OUT.
    //
    // For Incineroar the victim leaves on their own: CATCHED -> THROWN when the throw event
    // arrives, and THROWN ends by flinging them away. Their `CATCHED` main loop
    // (common 0x710028bb60) is three lines and the ONLY escape it offers is
    // `change_status(FIGHTER_STATUS_KIND_CAPTURE_CUT)` when their clatter runs out.
    //
    // So a victim who is still in a SWING_GAOGAEN_* status when the whip ends, with the link torn
    // down above, has no parent and a clatter that may still be running -- and their model
    // constraint is still bound to our "throw" bone, because `set_model_constraint_pos_ort` is
    // undone by `CAPTURE_CUT` and by nothing else. That is exactly the failure this project has
    // already seen once and recorded: "the victim's model stayed constrained to the captor's
    // `throw` bone -- Pikachu and Mario welded together".
    //
    // `CAPTURE_CUT` is not an invention: it is the status the victim's own loop escapes to, and
    // the engine's standard end-of-capture. Forcing it only when they are still in a whip status
    // means a victim who already left by the native path is untouched.
    let entry = entry_of(boma);
    let id = state::swing_thrown_fighter(entry);
    if let Some(vboma) = crate::victim::boma(id) {
        let st = StatusModule::status_kind(vboma);
        // ALL SEVEN, 0x176..0x17c, which is the range his victim's handler for 0x1465ed7a5c tests
        // (rope audit, section 1d). ATTACH_ROPE and RETURN were missing, so a Pikachu knocked out
        // of THROW while the victim was on the ropes left them there: ATTACH_ROPE (common
        // 0x710028e970) has no exit of its own (2026-10-20, deep whip audit, D14).
        if st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_ATTACH_ROPE
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_RETURN
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_LARIAT
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_SHOULDER
            || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_FAILURE
        {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{entry} victim {id:#x} still in {st:#x} after release -- forcing \
                 CAPTURE_CUT so the model constraint is undone"
            ));
            crate::victim::request_status(vboma, *FIGHTER_STATUS_KIND_CAPTURE_CUT, "whip release");
        }
    }

    // AN ENGINE-MADE CAPTURE GETS NO SURGERY. `catch::accept_capture` accepts the CATCH box's
    // capture as Incineroar does, and his release is the link teardown above and the victim's own
    // statuses -- nothing of `drop_capture`'s. Only the hand-made fallback capture is ours to undo.
    //
    // AND THE CAPTURE THIS MODULE MADE BY HAND IS DROPPED BY HAND, on every exit.
    //
    // `whip::catch::take_captive` calls `CaptureModule::capture` and links BOTH ends, and this
    // function unlinks the two link numbers the source uses -- but the engine's own record of the
    // catch, and `ignore_catching`, and any pending `catch_cut` request, were nobody's job. The
    // playtest: "not after a lariat still". `drop_capture` is the same call the carry's exits make,
    // for the same reason: Incineroar reaches his follow-ups out of a catch the engine established,
    // so his teardown is the engine's. Ours is not.
    // `true`: `whip::catch::take_captive` calls `CaptureModule::capture` by hand, so this port
    // owns the record and has to undo it.
    if state::capture_by_engine(entry) {
        // What is left on OUR side, since nothing here touches it: a leaked catch or
        // ignore_catching would show up as the next grab failing, and this line names it first.
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} released an engine-made capture: link teardown only, as Incineroar's (ours: is_catch={} ignore_catching={} is_link={} is_linked={})",
            CatchModule::is_catch(boma),
            CaptureModule::is_ignore_catching(boma),
            LinkModule::is_link(boma, *LINK_NO_CAPTURE),
            LinkModule::is_linked(boma, *LINK_NO_CAPTURE)
        ));
    } else {
        crate::victim::drop_capture(entry, "whip over");
    }
    state::set_capture_by_engine(entry, false);
    // Stop tracing and forget the victim, so a stale id cannot make the next whip's
    // `whip_victim_held` watchdog answer about the previous one's victim.
    crate::victim::untrace(entry);
    crate::victim::forget(entry, "whip over");
    state::set_swing_thrown_fighter(entry, *BATTLE_OBJECT_ID_INVALID as u32);
}

/// THE `End` LINE NEVER REACHES THIS PORT'S OWN STATUSES, AND THAT IS THE WHOLE REGRAB LOCKOUT.
///
/// Every one of the six whip statuses puts its teardown in `status_end`, because that is where
/// Incineroar puts his -- `vendor/ssbu-status/.../gaogaen/status/SpecialSThrow/` holds `end.c`
/// and no `exit.c`, and under ADR 0006 the line the source has is the line this port registers.
/// `whip_release` is the body of it: the two unlinks, the CAPTURE_CUT safety net, and
/// `victim::drop_capture`, which is what clears the engine's record of the catch off the victim.
///
/// IT HAS NEVER RUN. Not once, across every recorded playtest:
///
///     whip catches logged, pt19 + pt21 + pt22            ~100
///     `dropped the capture (whip over)`                     0
///     `dropped the capture (throw over|carry released)`     15   <- the carry, which uses `Exit`
///
/// `drop_capture`'s closing diag is unconditional, so zero lines means zero calls. The two
/// `TRACE pika0 st=0x1f5 LinkModule::unlink(link=0)` lines in pt22 are not evidence against it:
/// they are `end_main`'s own unlink at the bottom of this file, running in 0x1f5 because that is
/// the status whose Main they are.
///
/// So the victim keeps `is_capture` forever, and a fighter the engine believes is captured cannot
/// be caught. That is the reported bug exactly -- and the CATCH digests say the same thing from
/// the other side, because a BLOCKED GRAB IS NOT A WHIFF:
///
///     CATCH 7f  -> CATCH_PULL   a catch that CONNECTED (Pikachu's catch frames are 6-7)
///     CATCH 51f -> WAIT         a real whiff: the whole fifty-frame animation
///     CATCH 8f  -> WAIT         connected, then died instead of converting   <- the lockout
///
/// WHY `Exit` AND NOT SOMETHING ELSE. Both lines are dispatched from the same engine function,
/// one after the other: smashline hooks the End line at `+0x689c` and the Exit line at `+0x6950`,
/// and `vendor/main/common-nro-symbols.txt` puts both offsets inside
/// `L2CFighterBase::sub_end_status_msc` (0x7100006730 -> 0x71000069f0). `Exit` therefore runs at
/// the same moment of the same transition, and the carry proves it reaches a custom status. This
/// is not a different behaviour; it is the source's `end` body on the only line that arrives.
///
/// `End` STAYS REGISTERED. It costs nothing, it is the line the source has, and registering both
/// is what makes the next log state which one the engine actually called.
static mut END_BODY_DONE: [bool; 8] = [false; 8];

/// Is this the first of the transition's two end lines to arrive?
///
/// Latched, because `End` and `Exit` both fire from `sub_end_status_msc` and `failure_end`'s
/// `reverse_lr` is NOT idempotent -- running it twice would turn Pikachu back around and look
/// exactly like nothing had happened.
///
/// Cleared in `whip_pre`, which is safe because the next status's Pre always runs after both end
/// lines of the status it replaced.
unsafe fn end_line_first(fighter: &mut L2CFighterCommon, line: &str) -> bool {
    let entry = entry_of(fighter.module_accessor);
    if entry >= 8 {
        return true;
    }
    if END_BODY_DONE[entry] {
        return false;
    }
    END_BODY_DONE[entry] = true;
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} status_end body reached via the {line} line, leaving {:#x}",
        StatusModule::status_kind(fighter.module_accessor)
    ));
    true
}

unsafe extern "C" fn special_s_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, *FIGHTER_STATUS_ATTR_START_TURN)
}

/// SOURCE, `FIGHTER_STATUS_KIND_SPECIAL_S` MAIN at gaogaen 0x7100004070:
///
///     WorkModule::set_int(boma, BATTLE_OBJECT_ID_INVALID,
///         FIGHTER_GAOGAEN_INSTANCE_WORK_ID_INT_BATTLE_OBJECT_ID_SWING_THROWN_FIGHTER)
///     WorkModule::on_flag(boma, FIGHTER_GAOGAEN_INSTANCE_WORK_ID_FLAG_INVALID_SPECIAL_AIR_S)
///     if globalTable[0x16] == SITUATION_KIND_GROUND:
///         GroundModule::correct(GROUND_CORRECT_KIND_GROUND_CLIFF_STOP)
///         MotionModule::change_motion(hash40("special_s_start"), 0.0, 1.0, false, 0.0, false, false)
///     else:
///         GroundModule::correct(GROUND_CORRECT_KIND_AIR)
///         MotionModule::change_motion(hash40("special_air_s_start"), 0.0, 1.0, false, 0.0, false, false)
///     FUN_710001d4b0(this, ...)
///     if !StopModule::is_stop(boma):
///         FUN_7100023730(this)
///     GroundModule::select_cliff_hangdata(boma, FIGHTER_GAOGAEN_CLIFF_HANG_DATA_SPECIAL_S)
///     sub_shift_status_main(0x7100023970)
///
/// THE TWO WORK WRITES GO THROUGH `state`, NOT `WorkModule`, and that is the one deliberate
/// deviation in this function. `FLAG_INVALID_SPECIAL_AIR_S` is 0x200000E7 and
/// `FIGHTER_PIKACHU_INSTANCE_WORK_ID_FLAG_PAUSE` is 0x200000E7 -- the same slot, because every
/// fighter numbers its own instance work from the end of the common block. Writing Incineroar's
/// flag on a Pikachu silently sets FLAG_PAUSE. See state.rs and ADR 0006.
///
/// `select_cliff_hangdata` takes a GAOGAEN cliff-hang-data id, which is the same class of
/// per-fighter constant, so it is not called: Pikachu keeps whatever ledge data his own status
/// left, and the observable is how the whip behaves at a ledge.
/// PIKACHU'S OWN INIT LINE, SILENCED. SPECIAL_S is one of his vanilla status kinds, so a line the
/// port does not register is not absent -- it is HIS, and it runs: Skull Bash's init (lua2cpp_pikachu 0x7100009d20) resets and disables kinetic energies on every whip entry. Incineroar's
/// SpecialS has no init line at all, so the line that matches the source is one that does nothing
/// (2026-10-20, deep audit; enforced by tools/check-statuslines.sh).
unsafe extern "C" fn special_s_init(_fighter: &mut L2CFighterCommon) -> L2CValue {
    0.into()
}

unsafe extern "C" fn special_s_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);

    state::reset(entry);
    state::set_swing_thrown_fighter(entry, *BATTLE_OBJECT_ID_INVALID as u32);
    state::set_invalid_special_air_s(entry, true);
    // AND THE FLAG NOW LIMITS SOMETHING. His is read by the engine's per-kind switch (main
    // 0x351630, the same function that reads Steve's up-B flag), whose Incineroar case Pikachu
    // never reaches -- so until 2026-10-20 the air whip could be used again and again before
    // landing (deep whip audit). The lock is the engine's kind-independent one, as for the up-B:
    // the side-special input term goes into the forbid set, which status changes do not reset,
    // and `air_whip_refresh` lifts it when his slot 10 would clear the flag.
    WorkModule::enable_transition_term_forbid(boma, *FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_S);
    // THE ROPE HAS TO EXIST BEFORE THE CATCH, NOT BEFORE THE THROW.
    //
    // `whip_update_areas` sets this too, but it only runs from the THROW status's loop -- and the
    // victim has already read `is_flag(GENERATED_ROPE)` by then. `status_SwingGaogaenCatched`
    // stores its throw speed off that flag while the captor is still in SPECIAL_S, which is why
    // the first attempt at the rope branch changed nothing measurable: the flag was still false at
    // the only moment it was asked. The flight was identical to the no-rope one, frame for frame:
    // +14.74 at f30, -10.29 at f40, -18.29 at f50.
    update_rope_x(fighter);

    // ONE LINE PER WHIP, so a playtest that reports nothing can be told apart from a playtest
    // where the status never ran. The first test of this rewrite produced no WHIP lines at all and
    // that was indistinguishable from the module not being installed.
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} SPECIAL_S main: ground={} move_start={}",
        fighter.global_table[0x16] == *SITUATION_KIND_GROUND,
        WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_MOVE_START)
    ));

    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_start"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_start"), 0.0, 1.0, false, 0.0, false, false,
        );
    }

    whip_kinetics(fighter, true);

    // SOURCE: `StopModule::is_stop` -> `0x7100023730`. `is_stop` is true while hitlag holds the
    // fighter, which is when the slide's start and end edges have to be consumed -- otherwise the
    // MOVE flag would be read a frame late.
    if StopModule::is_stop(boma) {
        whip_move_flags(fighter, false);
    }

    // SOURCE: `GroundModule::select_cliff_hangdata` at 0x71000043c4, GATED (WHIP_CLIFF_HANGDATA).
    //
    // Its argument is `lua_const[0xb610]` = FIGHTER_GAOGAEN_CLIFF_HANG_DATA_SPECIAL_S = 1
    // (vendor/main/lua-const-table.tsv): an INDEX into the fighter's own `cliff_hang_data` list in
    // vl.prc, which native GroundModule code reads. Incineroar's list has four boxes; Pikachu's has
    // one, so passing 1 on its own would index past the end of his -- which is why this was omitted
    // until the box could be put there. `tools/gen-vlprc.sh` now does that when this flag is on:
    // Incineroar's [1] becomes Pikachu's [1], scaled 1.00/0.96, beside his own [0].
    //
    // NO RESET IS ADDED, because the source has none: neither this status, nor any other in
    // lua2cpp_gaogaen, nor anything in lua2cpp_common outside the air-lasso statuses calls it again
    // (tools/code-index.py callers ... GroundModule__select_cliff_hangdata_impl). Whatever the
    // engine does with the selection afterwards, it then does for Pikachu exactly what it does for
    // Incineroar -- ADR 0006: transcribe the call, not its consequences.
    if WHIP_CLIFF_HANGDATA {
        GroundModule::select_cliff_hangdata(boma, WHIP_CLIFF_HANGDATA_INDEX);
    }
    fighter.sub_shift_status_main(L2CValue::Ptr(special_s_main_loop as *const () as _))
}

/// SPECIAL_S's own per-frame loop, gaogaen `0x71000239d0`.
///
/// I OVERWROTE A CORRECT COMMENT HERE WITH A WRONG ONE. The note that used to be at this spot read
/// `0x7100023970 -> FUN_7100023730` and I replaced it with a claim that this was a misreading of
/// the loop address. It was not. BOTH functions are real and both matter:
///
///   `0x71000239d0`  the main_loop, handed to `sub_shift_status_main` by the adrp+add at
///                   `0x71000043d0` -- the generic skeleton, same as the four follow-ups
///   `0x7100023970`  a wrapper that calls the MOVE-flag toggler, INSTALLED AS A CALLBACK by
///                   `table[0x15] = <ptr>` at `0x7100004380`-`0x7100004384`
///
/// So the old note had hold of the callback and I had hold of the loop, and I called its address a
/// mistake instead of checking. `--dataxref 0x7100023970` prints the assignment site in one line
/// and would have settled it before I wrote anything.
///
/// THE CALLBACK IS WHY THE FIRST PLAYTEST OF THIS REWRITE DID NOT MOVE AT ALL. `whip_move_flags`
/// is the only thing that turns the ACMD's frame-1 `FLAG_MOVE_START` into the steady `FLAG_MOVE`,
/// and `whip_kinetics` reads `FLAG_MOVE` to decide between holding still and sliding at
/// `special_s_start_speed_mul`. I transcribed the toggler but only from `main`'s one-shot
/// `StopModule::is_stop` branch, so on a whip with no hitlag it never ran, `FLAG_MOVE` was never
/// set, and every frame took the stand-still branch.
///
/// CALLED FROM HERE INSTEAD OF FROM A CALLBACK SLOT, and the equivalence is arguable rather than
/// assumed: `whip_move_flags` acts only when MOVE_START or MOVE_END is set and CLEARS the flag it
/// acted on, so it is edge-triggered and idempotent. Running it once per frame from the loop is
/// therefore indistinguishable from the engine running it once per frame from `table[0x15]`, up to
/// ordering within the frame. Reproducing the callback registration would mean reverse-engineering
/// what slot 0x15 is and when L2C fires it, which is a deeper hole than the behaviour justifies --
/// and unlike a guess, this one is checkable: if the slide starts on the right frame, the ordering
/// did not matter.
unsafe extern "C" fn special_s_main_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    // The per-frame edge conversion the source installs as a callback. Must run before
    // `whip_followup_loop`, which is where `whip_kinetics` reads FLAG_MOVE.
    whip_move_flags(fighter, false);
    // THE ONE NON-TRANSCRIBED LINE IN THE WHOLE MOVE, and it is here rather than inside
    // `whip_followup_loop` so that the transcription stays a transcription. Incineroar's status
    // scripts never detect the catch -- the engine does it in native code keyed on fighter kind,
    // which does not run for a Pikachu. See `catch.rs` for the evidence and the substitution.
    if catch::try_catch(fighter) {
        fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_THROW.into(), true.into());
        return 0.into();
    }
    whip_followup_loop(fighter)
}

unsafe extern "C" fn special_s_throw_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, *FIGHTER_STATUS_ATTR_DISABLE_TURN_DAMAGE)
}

/// SOURCE, `FIGHTER_GAOGAEN_STATUS_KIND_SPECIAL_S_THROW` MAIN at gaogaen 0x71000048c0:
///
///     FighterSpecializer_Gaogaen::generate_rope(boma)
///     if globalTable[0x16] == SITUATION_KIND_GROUND:
///         GroundModule::correct(GROUND_CORRECT_KIND_GROUND_CLIFF_STOP)
///         MotionModule::change_motion(hash40("special_s_throw"), 0.0, 1.0, false, 0.0, false, false)
///     else:
///         GroundModule::correct(GROUND_CORRECT_KIND_AIR)
///         MotionModule::change_motion(hash40("special_air_s_throw"), 0.0, 1.0, false, 0.0, false, false)
///     FUN_710001d4b0(this, true)
///     sub_shift_status_main(<the throw's loop>)
///
/// `generate_rope` IS NOT CALLED, AND CALLING IT SPAWNED A THUNDER JOLT.
///
/// The note that used to be here said it WAS called "because whether it produces a rope for a
/// Pikachu is a measurement rather than an assumption". That reasoning admitted two outcomes -- a
/// rope, or nothing -- and the real one was a third: IT PRODUCES A DIFFERENT ARTICLE. An article id
/// is a per-fighter enumeration, so Incineroar's rope index names whatever Pikachu keeps at that
/// index, and `deforeign`'s own header spells out what lives at the bottom of his list:
///
///     FIGHTER_ELIGHT_GENERATE_ARTICLE_ESWORD  = 0x0  = Pikachu's DENGEKIDAMA
///
/// DENGEKIDAMA is the Thunder Jolt ball. The playtest reported the victim taking "7.5% of electric
/// damage" that "lines up exactly with thunder jolt's damage and visuals, and stales at the same
/// rate" -- because it WAS a Thunder Jolt, spawned by Incineroar's own rope generator running on a
/// Pikachu. The measurement the old note leaned on was also never actually written: there is no
/// `ArticleModule::is_exist` call before or after it anywhere.
///
/// THIS IS THE POINT OF ADR 0006's RULE, ARRIVING FROM A DIRECTION THE RULE DID NOT COVER. The call
/// is word-for-word correct -- it is Incineroar's own exported native function, by name, with his
/// own argument. A verbatim port of a call whose ARGUMENT SPACE is per-fighter is still wrong on a
/// different fighter, and `deforeign` exists precisely to strip that class out of generated ACMD --
/// but it never processes hand-written status code, so nothing caught it here.
///
/// SINCE 2026-10-18 THE LINE IS FAITHFUL IN THE ONLY WAY IT CAN BE: `rope_spawn` spawns Rat of Doom's
/// OWN rope article -- id `crate::articles::article_id("rope")`, not "article 0" -- at the place
/// `update_rope_x` computes. The note below is kept for why the call itself must never come back.
///
/// Omitting it is not a behaviour change of mine; it is the consequence of ADR 0004, which already
/// decided this port ships no rope. Every CONSUMER of the rope is already omitted for that reason
/// (the two `ArticleModule::change_status_exist` calls and the rope's `send_event_nodes`). Keeping
/// the generator while removing everything that reads it was the inconsistency. The only way to
/// make this line faithful rather than absent is to ship the rope article, which is ADR 0004's
/// open question and not one to reopen silently.
unsafe extern "C" fn special_s_throw_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;

    // WHERE generate_rope STOOD, now spawning Rat of Doom's OWN rope (see `rope_spawn`). The
    // placement it computed is `update_rope_x`'s, refreshed here so the rope and the line the
    // victim stops at are the same number.
    update_rope_x(fighter);
    rope_spawn(fighter);

    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_throw"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_throw"), 0.0, 1.0, false, 0.0, false, false,
        );
    }

    whip_kinetics(fighter, true);

    fighter.sub_shift_status_main(L2CValue::Ptr(special_s_throw_main_loop as *const () as _))
}

/// THE ROPE FLIGHT AND THE FOLLOW-UP DECISION -- gaogaen `0x71000223b0`.
///
/// THIS FUNCTION IS THE ANSWER TO THE EARLY-PRESS BEHAVIOUR, which the port had been approximating
/// with frame windows for seven rounds. The real rule has nothing to do with frames:
///
///   * Attack or special pressed OUTSIDE the lariat area does NOT change status. It only raises
///     `FLAG_SHOULDER` and the whip carries on.
///   * When the whip later enters the lariat area, `FLAG_SHOULDER` already being up sends it to
///     SPECIAL_S_SHOULDER -- the body slam, "thrown into the air".
///   * A press made INSIDE the lariat area goes to SPECIAL_S_LARIAT instead -- the spin into the
///     ropes.
///   * `FLAG_FAILURE_AREA` sends it to SPECIAL_S_END.
///
/// So "early press" and "late press" are not two timings of one check; they are two different
/// checks, and which one fires depends on flags the ACMD script raises as the run progresses.
///
/// IT ALSO RECORDS WHERE. On entering the lariat area it stores the VICTIM's `pos_x` into
/// `LARIAT_AREA_HIT_POS_X`, and on the button press it stores it again into
/// `LARIAT_BUTTON_PUSH_POS_X`. Those are exactly the two floats `lariat_main`'s motion-rate formula
/// divides -- so the lariat's animation speed is set by how far along the run the button came, and
/// the two halves of that mechanism are in different functions.
///
/// THE FIRST THING IT DOES IS THE WATCHDOG. If the victim has stopped being a validly held victim,
/// the rope is retired and the status goes straight to SPECIAL_S_END, whatever else was pending.
/// THE AREA FLAGS, WHICH ARE THE ONE THING ADR 0004 COSTS THIS MOVE.
///
/// `FLAG_LARIAT_AREA`, `_LARIAT_END_AREA`, `_LARIAT_AREA_FIRST` and `_FAILURE_AREA` are read by the
/// THROW loop and written by NOBODY this port can reach. They are not in any gaogaen ACMD script
/// (the seven that are: DAMAGE_CUT, ENABLE_GRAVITY, MOVE_END, MOVE_START, THROW_ROPE,
/// LARIAT_HIT_FRAME, AIR_CONTROL), not in the gaogaen NRO, and not in a rope NRO -- there isn't
/// one. `prebuilt:/nro/release/lua2cpp_gaogaen_rope.nro` is Missing in data.arc, no fighter NRO
/// carries a `create_agent_weapon_*`, and main exports only three gaogaen symbols. The rope's code
/// is an unnamed static in main's `.text`, belonging to an article this port does not ship.
///
/// SO THE GEOMETRY IS TAKEN FROM THE PARAMS, WHICH ARE THE SAME NUMBERS THAT CODE USES. Three
/// capsules, out of `gaogaen/param_special_s` and answered for Pikachu by `crate::params`:
///
///     special_s_lariat       size 2  x1 -24  y1 12  x2 -24  y2 2
///     special_s_lariat_end   size 2  x1 -10  y1 12  x2 -10  y2 2
///     special_s_failure      size 2  x1  -6  y1 12  x2  -6  y2 2
///
/// Vertical segments at three captor-relative x offsets, all behind him -- which is where the whip
/// throws. Two independent corroborations that this reading is right:
///
///   1. A previous round derived LARIAT_X = 24.0, LARIAT_END_X = 10.0 and FAILURE_X = 6.0 by hand
///      and got the same three magnitudes.
///   2. `lariat_main`'s rate formula is `|button_push_x - area_hit_x| / area_length`, which is only
///      a 0..1 ratio if the area SPANS -24 to -10 -- and |-24 - -10| is 14, which is then exactly
///      what `area_length` has to be. The formula and the two params agree, and neither was chosen
///      to fit the other.
///
/// So the area is the interval the victim travels on the way back from the ropes, the press
/// position inside it sets the animation speed, and passing -6 is the whiff. What is inferred here
/// is the ANCHOR (captor-relative) and nothing else.
/// WHERE THE ROPES ARE, IN WORLD COORDINATES, SO THE VICTIM'S OWN CODE CAN FLY THEM THERE.
///
/// `off` in `whip_update_areas` is `(victim_x - my_x) * lr`, so the rope line -- `off ==
/// lariat_offset_x1` -- is at `my_x + lariat_offset_x1 * lr`. That is the same number the port was
/// already watching for as its rebound trigger; the change is that it is handed to the engine as
/// `FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLOAT_ROPE_X` (through `src/params`) instead of watched.
///
/// LATCHED THE MOMENT THE VICTIM LEAVES HIS HANDS, NOT REFRESHED FOR THE WHOLE MOVE.
///
/// It used to refresh every frame, justified as "a real rope article would move with him". That
/// was a guess and it is the reported "mario seems to travel a variable distance for the alolan
/// whip throw-out": the victim's own status reads this float to decide where to stop, and the
/// captor is still sliding on `special_s_catch_brake_x` while they fly -- so the finish line moved
/// under them by however much he happened to have left to slide. A rope is a thing in the world.
/// It is placed once.
///
/// Still refreshed while they are HELD, because until the throw fires the rope has not been placed
/// yet and the captor's lunge is what decides where it goes.
unsafe fn update_rope_x(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    if let Some(vboma) = crate::victim::boma(state::swing_thrown_fighter(entry)) {
        let vst = StatusModule::status_kind(vboma);
        let flying = vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN
            || vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_ATTACH_ROPE
            || vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_RETURN;
        if flying && state::rope_x_set(entry) {
            return;
        }
    }
    // `ROPE_OFFSET_X`, NOT `special_s_lariat_offset_x1`. The lariat offsets describe the WINDOW
    // the follow-up connects in, which is a different thing that happens to be on the same axis;
    // the docs already recorded that -24 is not the rope and this is the read that was still
    // using it.
    state::set_rope_x(
        entry,
        PostureModule::pos_x(boma) + ROPE_OFFSET_X * PostureModule::lr(boma),
    );
    // And the posts' height, latched with it: native generate_rope's no-wall branch writes the
    // captor's `pos.y` to float 0x1000008, and `rope_spawn` writes it there before it spawns.
    state::set_rope_y(entry, PostureModule::pos_y(boma));
    state::set_rope_x_set(entry, true);
}

// ---- THE ROPE ARTICLE, VISUAL ONLY -----------------------------------------------------------------
//
// ADR 0004 STILL HOLDS: no victim is ever linked to this rope, and nothing of the rope's own code
// touches one. The port already flies the victim through the native victim statuses at native
// timing and position (`whip_flight`); this only puts Incineroar's rope where his code puts it and
// plays its animations at the same moments his code makes it play them:
//
//   spawn   SpecialSThrow main calls generate_rope, whose spawn callback (main FUN_00abede0) builds
//           the rope at ROPE_X/ROPE_Y with the owner's facing NEGATED. Its own Appear status then
//           plays `appear` and moves to Wait -- unaltered.
//   bend    the victim entering SWING_GAOGAEN_ATTACH_ROPE is what puts a real rope into its own
//           BEND status, and the port does exactly that (`rope_bend`). Read out of lua2cpp_gaogaen
//           (13.0.5, main FUN_7100027560, loop FUN_7100027f50, script game_bend):
//             - Bend plays `bend` from frame 0; its game_bend sets REBOUND_FRAME to 36.
//             - Each frame, once the motion frame reaches param_rope.bend_time (12): it sends
//               0x226f4131dd to whoever is attached through ROPE_LINK_NO_ATTACH (the victim, whose
//               generic handler turns it into the rebound), unlinks them, sends 0x25c84e475a to
//               its owner through LINK_NO_CONSTRAINT (Incineroar places his lariat search areas
//               on it), and jumps `bend` to REBOUND_FRAME -- the stretch is frames 0-12 and the
//               snap back 36-60.
//             - When `bend` ends, END.
//           ADR 0004 still holds, and is why the STATUS is now safe: no victim is linked, so the
//           unlink has nothing to undo and the attach event reaches nobody, and a Pikachu's
//           generic event handler has no case for 0x25c84e475a. The port releases the victim on the
//           measured native hold, logged beside the rope's own frame (`rope_cue`), and the lariat
//           areas are its own.
//   close   END plays `appear` reversed and removes itself with its own notify_event_msc_cmd --
//           after a bend the rope does that BY ITSELF. SpecialSEnd_end and SpecialSThrow_end also
//           call change_status_exist(ROPE, END) for a rope that is still up.
//
// Every spawn goes through `crate::articles::rope_ready()`: the rope's class has two slots that
// read Incineroar's params, and it is only safe once src/articles/neutralize.rs has verified its
// hook on this game version.
unsafe fn rope_spawn(fighter: &mut L2CFighterCommon) {
    if !crate::articles::rope_ready() {
        return;
    }
    let Some(id) = crate::articles::article_id("rope") else {
        return;
    };
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    let lr = PostureModule::lr(boma);
    if ArticleModule::is_exist(boma, id) {
        ArticleModule::remove_exist(boma, id, ArticleOperationTarget(*ARTICLE_OPE_TARGET_ALL));
    }
    // WHERE THE ROPE IS BUILT IS WHAT THE SPAWN CALLBACK READS, AND IT READS IT NATIVELY.
    //
    // generate_article reaches FUN_00abede0 through the global weapon-kind table, and that builds
    // the rope from the owner's status floats 0x1000007 (ROPE_X) and 0x1000008 (the posts' height)
    // through the work module's own vtable -- C++, not lua_bind, so src/params' get_float hook never
    // sees the read (the 10-18 log has the victim's rope_x read and no rope_y read at all). Pikachu's
    // floats were never written, the height read 0, and the ropes stood on the main floor however
    // high the whip was used; `set_pos` below cannot correct it, because the object is built after
    // it. So both are written here, exactly as native generate_rope writes them before ITS
    // generate_article: ROPE_X, and the captor's own pos.y.
    let (rope_x, rope_y) = if state::rope_x_set(entry) {
        (state::rope_x(entry), state::rope_y(entry))
    } else {
        (PostureModule::pos_x(boma) + ROPE_OFFSET_X * lr, PostureModule::pos_y(boma))
    };
    WorkModule::set_float(boma, rope_x, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLOAT_ROPE_X);
    WorkModule::set_float(boma, rope_y, SPECIAL_S_FLOAT_ROPE_Y);
    ArticleModule::generate_article(boma, id, false, -1);
    if !ArticleModule::is_exist(boma, id) {
        crate::telemetry::sink::diag(format!("[rat] WHIP p{entry} rope did not generate"));
        return;
    }
    // ROPE_X is where the victim meets the ropes -- the same line `whip_flight` attaches them at.
    let (x, y) = (rope_x, rope_y);
    ROPE_AGE[entry.min(7)] = 0;
    if let Some(abm) = crate::articles::accessor(boma, id) {
        // WHERE THE CALLBACK BUILT IT, before anything of ours moves it: the question the 10-18 log
        // could not answer, because every line it has is from after a frame of the rope's own update.
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} rope born at ({:.2},{:.2}) sit={} correct={} -- floats read back ({:.2},{:.2})",
            PostureModule::pos_x(abm), PostureModule::pos_y(abm), StatusModule::situation_kind(abm),
            GroundModule::get_correct(abm),
            WorkModule::get_float(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLOAT_ROPE_X),
            WorkModule::get_float(boma, SPECIAL_S_FLOAT_ROPE_Y)
        ));
        place_rope(abm, x, y);
        PostureModule::set_lr(abm, -lr);
        PostureModule::update_rot_y_lr(abm);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} rope spawned at ({x:.2},{y:.2}) facing {:+.0}", -lr
    ));
}

unsafe fn rope_bend(boma: *mut BattleObjectModuleAccessor) {
    let Some(id) = crate::articles::article_id("rope") else {
        return;
    };
    if crate::articles::rope_ready() && ArticleModule::is_exist(boma, id) {
        ArticleModule::change_status_exist(boma, id, *WEAPON_GAOGAEN_ROPE_STATUS_KIND_BEND);
    }
}

/// The rope's `Throw_TR` in the world, through the ROPE's own ModelModule (the only joint read
/// src/sword trusts on an article). `None` without a rope to read.
unsafe fn rope_joint(boma: *mut BattleObjectModuleAccessor) -> Option<Vector3f> {
    let id = crate::articles::article_id("rope")?;
    if !crate::articles::rope_ready() || !ArticleModule::is_exist(boma, id) {
        return None;
    }
    let abm = crate::articles::accessor(boma, id)?;
    let mut p = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
    crate::phxvec::joint_global_position(abm, Hash40::new("throw_tr"), &mut p, true);
    Some(p)
}

/// THE VICTIM RIDES THE ROPE FOR THE HOLD, AS NATIVELY.
///
/// The rope's own class links the victim to it for ATTACH_ROPE (main sub_3404560 sends them
/// 0x22b95a7320 and requests BEND; sub_3403e70 makes the link), and the rope's `bend` animates its
/// `Throw_TR` joint: local z 0 on frame 0, 7.725 on frame 1, then 0.234, 0.221, 0.207 ... a frame,
/// 9.615 by frame 12 -- the exact shape of the native victim trace (-41.55, then -48.15, -48.32,
/// -48.49 ... -49.39), and 9.615 at the rope's scale is the 7.84 `ROPE_STRETCH_X` measured. ADR
/// 0004 forbids the link itself, so the victim's x is set where it would carry them: its x at the
/// attach plus how far the joint has moved since. y is the victim's own.
unsafe fn rope_carry_begin(
    boma: *mut BattleObjectModuleAccessor,
    vboma: *mut BattleObjectModuleAccessor,
    entry: usize,
) {
    match rope_joint(boma) {
        Some(j) => {
            state::set_rope_victim_x0(entry, PostureModule::pos_x(vboma));
            state::set_rope_joint_x0(entry, j.x);
            state::set_rope_carry_on(entry, true);
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{entry} rope carry from victim x {:.2}, Throw_TR ({:.2},{:.2}) -- rope at ({:.2},{:.2})",
                PostureModule::pos_x(vboma), j.x, j.y, state::rope_x(entry), state::rope_y(entry)
            ));
        }
        None => state::set_rope_carry_on(entry, false),
    }
}

unsafe fn rope_carry(
    boma: *mut BattleObjectModuleAccessor,
    vboma: *mut BattleObjectModuleAccessor,
    entry: usize,
) -> bool {
    if !state::rope_carry_on(entry) {
        return false;
    }
    let Some(j) = rope_joint(boma) else {
        return false;
    };
    let x = state::rope_victim_x0(entry) + (j.x - state::rope_joint_x0(entry));
    let p = Vector3f { x, y: PostureModule::pos_y(vboma), z: 0.0 };
    PostureModule::set_pos(vboma, &p);
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} rope carry: Throw_TR x {:.2} (moved {:+.2}) -> victim x {x:.2}",
        j.x, j.x - state::rope_joint_x0(entry)
    ));
    true
}

/// WHERE THE ROPE IS IN ITS OWN BEND, for the release line. The victim is let go on the measured
/// native hold (`ROPE_HOLD_FRAMES`, from native traces of the VICTIM's status change), and the rope
/// lets go on its own `bend_time` in its own Bend status; both are native, and this puts the rope's
/// side next to the victim's in the log so the two can be compared frame for frame.
unsafe fn rope_cue(boma: *mut BattleObjectModuleAccessor) -> String {
    let Some(id) = crate::articles::article_id("rope") else {
        return "no rope row".to_string();
    };
    if !crate::articles::rope_ready() || !ArticleModule::is_exist(boma, id) {
        return "no rope".to_string();
    }
    let Some(abm) = crate::articles::accessor(boma, id) else {
        return "no rope accessor".to_string();
    };
    let bend_time = WorkModule::get_param_float(abm, hash40("param_rope"), hash40("bend_time"));
    format!(
        "rope status {:#x} frame {:.1} (bend_time {bend_time}, rebound {})",
        StatusModule::status_kind(abm),
        MotionModule::frame(abm),
        WorkModule::get_int(abm, *WEAPON_GAOGAEN_ROPE_INSTANCE_WORK_ID_INT_REBOUND_FRAME)
    )
}

/// `change_status_exist(ROPE, END)`, once: a rope already in End is left to finish.
unsafe fn rope_end(boma: *mut BattleObjectModuleAccessor) {
    let Some(id) = crate::articles::article_id("rope") else {
        return;
    };
    if !crate::articles::rope_ready() || !ArticleModule::is_exist(boma, id) {
        return;
    }
    if let Some(abm) = crate::articles::accessor(boma, id) {
        if StatusModule::status_kind(abm) == *WEAPON_GAOGAEN_ROPE_STATUS_KIND_END {
            return;
        }
    }
    ArticleModule::change_status_exist(boma, id, *WEAPON_GAOGAEN_ROPE_STATUS_KIND_END);
}

/// THE ONE ADDITION TO NATIVE, AND WHY. A native rope can also close itself: its Bend status runs
/// on to the rebound. This one plays `bend` inside Wait, so if a whip ever leaves by a path neither
/// native site covers -- he is hit after the victim reached the ropes, say -- the rope would stand
/// there. So: no whip status and a rope still up means it closes, the same way.
/// Frames since the current rope was spawned, per entry, for the hold's first-frames log.
static mut ROPE_AGE: [i32; 8] = [-1; 8];

/// THE ROPE STAYS WHERE IT WAS BUILT, as Incineroar's does.
///
/// Natively the rope is built at (ROPE_X, the captor's pos.y) and nothing moves it: an aerial whip
/// leaves the ropes standing in the air. Ours were built at the same point -- the spawn callback
/// reads exactly the two status floats `rope_spawn` writes (main 0xabee38..0xabee70, x then y over
/// the `top` joint's position) -- and still stood on the floor in two playtests, so something in
/// the rope's own frame moves a Pikachu-owned rope that leaves Incineroar's alone (its kinetics or
/// ground correction running on the missing Incineroar params is the likely one). Rather than
/// guess which, the rope is held at the point native code builds it, every frame it exists, and
/// the first frames after each spawn log where it actually was, so the next log names the motion.
unsafe fn rope_hold(boma: *mut BattleObjectModuleAccessor) {
    let e = entry_of(boma);
    let Some(id) = crate::articles::article_id("rope") else {
        return;
    };
    if !crate::articles::rope_ready() || !ArticleModule::is_exist(boma, id) || !state::rope_x_set(e) {
        ROPE_AGE[e] = -1;
        return;
    }
    let Some(abm) = crate::articles::accessor(boma, id) else {
        return;
    };
    let (x, y) = (state::rope_x(e), state::rope_y(e));
    let (px, py) = (PostureModule::pos_x(abm), PostureModule::pos_y(abm));
    let logging = ROPE_AGE[e] >= 0 && ROPE_AGE[e] < 12;
    if logging {
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{e} rope f{} at ({px:.2},{py:.2}) want ({x:.2},{y:.2}) st={:#x} sit={} correct={} speed=({:.2},{:.2})",
            ROPE_AGE[e], StatusModule::status_kind(abm), StatusModule::situation_kind(abm),
            GroundModule::get_correct(abm),
            KineticModule::get_sum_speed_x(abm, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN),
            KineticModule::get_sum_speed_y(abm, *KINETIC_ENERGY_RESERVE_ATTRIBUTE_MAIN)
        ));
    }
    if ROPE_AGE[e] >= 0 {
        ROPE_AGE[e] += 1;
    }
    if (px - x).abs() > 0.1 || (py - y).abs() > 0.1 || GroundModule::get_correct(abm) != *GROUND_CORRECT_KIND_NONE {
        place_rope(abm, x, y);
        if logging {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{e} rope placed -> ({:.2},{:.2}) sit={} correct={}",
                PostureModule::pos_x(abm), PostureModule::pos_y(abm), StatusModule::situation_kind(abm),
                GroundModule::get_correct(abm)
            ));
        }
    }
}

/// PUTS THE ROPE WHERE THE WHIP WAS USED AND TAKES IT OUT OF THE GROUND'S HANDS.
///
/// The 10-18 log, twelve frames of every whip: an airborne rope is born in the AIR situation and
/// by the next frame it is a GROUND object at y = 0.00 with zero speed -- not falling, snapped --
/// and `ArticleModule::set_pos` from Pikachu's side, every frame, never once moved it. Native
/// `generate_rope` sets the posts' height to Incineroar's own pos.y (or the hit point of its
/// horizontal wall check) and the rope stands there in the air, so the likeliest thing snapping
/// ours is the ground correction its own statuses ask for -- the `correct=` in the log lines says
/// whether it was. So: no ground correction, the AIR situation, and the position written into the
/// rope's OWN posture, again on any frame the correction has come back, because each of the rope's
/// statuses may set its own on entry.
unsafe fn place_rope(abm: *mut BattleObjectModuleAccessor, x: f32, y: f32) {
    GroundModule::set_correct(abm, GroundCorrectKind(*GROUND_CORRECT_KIND_NONE));
    StatusModule::set_situation_kind(abm, SituationKind(*SITUATION_KIND_AIR), true);
    KineticModule::clear_speed_all(abm);
    let z = PostureModule::pos_z(abm);
    PostureModule::set_pos(abm, &Vector3f { x, y, z });
}

/// HIS SLOT 10 (main 0xab88e0), the only place his flag clears in play. Each frame, the flag goes
/// off when he is on the ground, on a ledge, or in situation 3, or when his status is CATCH_CUT,
/// CATCH_JUMP, CAPTURE_CUT, CAPTURE_JUMP or any of the five DAMAGE statuses -- the set
/// `status - 0x3e < 0xe` under mask 0x3ec3. His slot 7 (0xab8390) clears it at a restart too,
/// which is REBIRTH here. Lifting the forbid is the port's half of the same act.
unsafe extern "C" fn air_whip_refresh(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    if entry >= 8 || !state::invalid_special_air_s(entry) {
        return;
    }
    let situation = StatusModule::situation_kind(boma);
    let st = StatusModule::status_kind(boma);
    let cleared = situation == *SITUATION_KIND_GROUND
        || situation == *SITUATION_KIND_CLIFF
        || situation == 3
        || st == *FIGHTER_STATUS_KIND_CATCH_CUT
        || st == *FIGHTER_STATUS_KIND_CATCH_JUMP
        || st == *FIGHTER_STATUS_KIND_CAPTURE_CUT
        || st == *FIGHTER_STATUS_KIND_CAPTURE_JUMP
        || st == *FIGHTER_STATUS_KIND_DAMAGE
        || st == *FIGHTER_STATUS_KIND_DAMAGE_AIR
        || st == *FIGHTER_STATUS_KIND_DAMAGE_FLY
        || st == *FIGHTER_STATUS_KIND_DAMAGE_FLY_ROLL
        || st == *FIGHTER_STATUS_KIND_DAMAGE_FLY_METEOR
        || st == *FIGHTER_STATUS_KIND_REBIRTH;
    if !cleared {
        return;
    }
    state::set_invalid_special_air_s(entry, false);
    WorkModule::unable_transition_term_forbid(boma, *FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_SPECIAL_S);
    crate::telemetry::sink::log(format!(
        "[rat] WHIP p{entry} air whip usable again (status {st:#x}, situation {situation})"
    ));
}

unsafe extern "C" fn rope_watch(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    rope_hold(boma);
    let st = StatusModule::status_kind(boma);
    let whip = st == *FIGHTER_STATUS_KIND_SPECIAL_S
        || st == RAT_STATUS_KIND_SPECIAL_S_THROW
        || st == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || st == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || st == RAT_STATUS_KIND_SPECIAL_S_FAILURE
        || st == RAT_STATUS_KIND_SPECIAL_S_END;
    if !whip {
        rope_end(boma);
    }
}

unsafe fn whip_update_areas(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    let Some(vx) = victim_pos_x(boma) else {
        return;
    };
    // The victim's offset in the captor's facing frame: positive is in front, so the whole of this
    // happens at negative values.
    let off = (vx - PostureModule::pos_x(boma)) * PostureModule::lr(boma);

    update_rope_x(fighter);

    // THE THREE AREA FLAGS ARE NOT RAISED HERE ANY MORE. They were, from `off` crossing -24, -10 and
    // -6, and that point test was six units late against the native shapes (areas.rs), which is the
    // lariat whiff. Incineroar's own search shapes raise them now, from the hook in areas.rs, and the
    // THROW loop reads them exactly as before.
    //
    // EVERY FRAME WHILE THE VICTIM IS IN FLIGHT, ten-frame samples otherwise, in the columns of the
    // native recording (`work/pt18.log`: `area L=1 Lend=0 F=0`) so the two logs line up by eye.
    let vst = crate::victim::boma(state::swing_thrown_fighter(entry))
        .map(|v| StatusModule::status_kind(v))
        .unwrap_or(-1);
    let in_flight = vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN
        || vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_ATTACH_ROPE
        || vst == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_RETURN;
    let f = MotionModule::frame(boma) as i32;
    if in_flight || f % 10 == 0 {
        let flag = |id: i32| WorkModule::is_flag(boma, id) as i32;
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} f{f} area: off={off:.2} L={} Lend={} F={} sh={} vst={vst:#x} lr={:.0}",
            flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA),
            flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_END_AREA),
            flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_FAILURE_AREA),
            flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SHOULDER),
            PostureModule::lr(boma)
        ));
    }

    // THE ROPE'S ONE REMAINING JOB, SUPPLIED BY THE PORT: turning the victim around.
    //
    // The playtest said "mario just walks away rather than getting thrown into ropes and coming
    // back for a hit", and that is the CORRECT no-rope behaviour of his own status. The ropes are
    // not stage geometry -- they are the article Incineroar generates, which ADR 0004 excludes --
    // so `status_SwingGaogaenThrown_Main` (common 0x710028d180) finds no wall to bounce off:
    // `is_touch(GROUND_TOUCH_FLAG_RIGHT/LEFT)` -> `STOP_WALL` never fires and the loop ends him in
    // WAIT. `crate::victim::trace` recorded exactly that: 0x176 -> 0x177 -> 0x0.
    //
    // But the trip BACK is its own status and it needs nothing from the rope.
    // `status_SwingGaogaenReturn` (0x710028f230) reverses his facing, plays the rope-run motion and
    // drives the STOP energy from `..._WORK_FLOAT_RETURN_SPEED_X` -- which his own CATCHED status
    // already stored from OUR `special_s_through_target_return_speed`. So the port only has to
    // supply the trigger the rope would have supplied, which is "he got out to the ropes".
    //
    // The distance is the game's own: `special_s_lariat_offset_x1` is -24, and the lariat area IS
    // where the ropes are -- that is why pressing inside it is the lariat and why the rate formula
    // measures from its entry point. So reaching -24 is the rope hit.
    //
    // This is the same substitution as the area flags above and it is the last piece of the rope
    // the move actually needs. What is still missing without the article is the rope's visual and
    // the `_over_rope` case, neither of which is a behaviour the follow-ups read.
    // THE MISSING LEG: THROWN -> ATTACH_ROPE -> RETURN, WHICH IS THE SNAP INTO THE ROPES.
    //
    // The port used to go THROWN -> RETURN directly. The native recording does not:
    //
    //     TRACE mario1 st=0x176  ControlModule::start_clatter(85, 0, 5, -1, 0, false, false)
    //     TRACE GAOGAEN0 st=0x1e1  LinkModule::send_event_nodes(link=0, gaogaen_swing_throw, 0)
    //     TRACE mario1 st=0x177  mot=0xbca3f3207  enable_energy(0x3)
    //     TRACE GAOGAEN0 st=0x1e1  LinkModule::send_event_nodes(link=3, 0x2a5eaa0cb9, 0)
    //     TRACE mario1 st=0x178  LinkModule::unlink(link=0)
    //     TRACE mario1 st=0x179  mot=0x35076a4c0  enable_energy(0x3)
    //
    // Two events, and the second goes to link 3 -- the ROPE, not the victim. The rope receives it
    // and puts the victim into 0x178, which is `SWING_GAOGAEN_ATTACH_ROPE`: `change_motion`,
    // `set_rate` and `GroundModule::correct`, the visual of being caught by the ropes. Then the
    // rope moves them on to RETURN. This port has no rope to receive that event, so it supplies
    // both halves -- the same substitution as the trigger itself, and the reason
    // `FORBIDDEN_VICTIM_STATUSES` is now empty is that all three of those functions were
    // disassembled and none of them touches a rope.
    //
    // ONE FRAME IN ATTACH_ROPE, AND THAT IS A MEASUREMENT RATHER THAN A CHOICE. Its `Main` has no
    // `change_status` in it at all, so it cannot decide its own length -- natively the rope's next
    // event is what ends it, and in the recording the victim's 0x178 and 0x179 entry traces are
    // adjacent lines. Holding them there for a duration would mean inventing one.
    whip_flight(fighter, entry, off);
}

unsafe extern "C" fn special_s_throw_main_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);

    // THE VICTIM'S OWN STATE, ONE LINE PER CHANGE. `crate::victim::trace` is the instrument the
    // cargo has used since round four and the whip never did -- which is why three rounds of whip
    // reports were about the victim while every log line was about us. It answers the question the
    // last playtest could not: whether the forced SWING_GAOGAEN_CATCHED actually takes, and
    // whether their clatter starts at our `special_s_catch_clatter_frame` of 85 or at zero.
    if let Some(vb) = crate::victim::boma(state::swing_thrown_fighter(entry)) {
        crate::victim::trace(entry, vb, "whip");
    }

    // NOT PART OF THE TRANSCRIPTION -- the rope would be doing this. See `whip_update_areas`.
    whip_update_areas(fighter);

    if !whip_victim_held(boma) {
        // The rope's own retirement is the one call ADR 0004 removes; the transition is not.
        fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_END.into(), false.into());
        return 0.into();
    }

    // Dragged along the ropes: the ACMD raises CHECK_WALL_MOVE and parks the destination in
    // FLOAT_GAOGAEN_TARGET_X, and this pins x to it every frame while keeping y and z.
    if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_CHECK_WALL_MOVE) {
        let mut pos: Vector3f = *PostureModule::pos(boma);
        pos.x = WorkModule::get_float(
            boma,
            *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLOAT_GAOGAEN_TARGET_X,
        );
        PostureModule::set_pos(boma, &pos);
    }

    // The throw itself: one event to the victim, one to the rope. The rope event is the only hash
    // in `docs/the-recording.md` that never resolved, and under ADR 0004 there is no rope article
    // to receive it, so only the victim's event is sent.
    if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE) {
        WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE);
        WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE_END);
        LinkModule::send_event_nodes(
            boma,
            *LINK_NO_CAPTURE,
            Hash40::new("gaogaen_swing_throw"),
            0,
        );
    }

    // THE FOLLOW-UP WINDOW OPENS WHEN `THROW_ROPE_END` IS SET, AND THIS PORT HAD THE TEST
    // INVERTED. That one `!` is why neither follow-up has ever happened.
    //
    // Straight out of `SpecialSThrow_main_loop` (gaogaen), and the branch polarity is read from
    // Ghidra's own `if ((bVar2 & 1U) == 0)`, which is the FALSE arm:
    //
    //     if is_flag(SPECIAL_S_FLAG_THROW_ROPE_END) then
    //         if not (180.0 <= globalTable[0xe]) then
    //             if is_flag(FAILURE_AREA) then change_status(SPECIAL_S_FAILURE, true)
    //             elseif is_flag(LARIAT_AREA) and is_flag(LARIAT_END_AREA) == false then ...
    //     else
    //         <the situation swap and the motion tail>
    //     end
    //
    // `THROW_ROPE_END` means "the victim is on their way to the ropes" -- it is raised, a dozen
    // lines above this, on the same frame the throw event goes out. So gating the follow-ups on
    // its ABSENCE made them reachable only before the throw and unreachable for the entire flight.
    // The measured log is exactly that shape: the throw event at f30 raises the flag, the victim
    // arrives in the lariat window at f60 with `in=true`, and Pikachu goes
    // `RAT_SPECIAL_S_THROW(0x1f4) -> 0x1f5` -- SPECIAL_S_END -- without ever looking.
    //
    //     [rat] TRACE pika0 st=0x1f4 ... LinkModule::send_event_nodes(event=0x13b7318a5a)
    //     [rat] WHIP p0 f60 area: off=-21.89 in=true out=true lariat=-24 end=-10 fail=-6
    //     [rat] pika0 motion 0x0fec894555 ended after 89f
    //
    // AND THE FAILURE BRANCH WAS THE WRONG STATUS. It went to `SPECIAL_S_END` with `false`;
    // Incineroar changes to `SPECIAL_S_FAILURE` with `true`. SPECIAL_S_FAILURE is a status this
    // port already ships, with its own motion -- the whiff animation -- and END is the ordinary
    // recovery. Sending a whiff to END skips the animation that tells the player they missed.
    //
    // The 180-frame guard is `_ZNK3lib8L2CValueleERKS0_` at gaogaen 0x71000229ec, the only
    // ordering operator in the whole function, so there is no ambiguity about which comparison it
    // is. `global_table[0xe]` is the status frame, as `whip_followup_loop` already reads it.
    let window_open =
        WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE_END)
            && !(180.0 <= fighter.global_table[0xe].get_f32());
    if window_open {
        if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_FAILURE_AREA) {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{entry} the victim came back past the failure line -- SPECIAL_S_FAILURE"
            ));
            fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_FAILURE.into(), true.into());
            return 0.into();
        }

        let pressed = ControlModule::check_button_on(boma, *CONTROL_PAD_BUTTON_SPECIAL)
            || ControlModule::check_button_on(boma, *CONTROL_PAD_BUTTON_ATTACK);

        if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA)
            && !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_END_AREA)
        {
            // First frame inside the area: remember where the victim was.
            if WorkModule::is_flag(
                boma,
                *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA_FIRST,
            ) {
                WorkModule::off_flag(
                    boma,
                    *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA_FIRST,
                );
                if let Some(x) = victim_pos_x(boma) {
                    state::set_lariat_area_hit_pos_x(entry, x);
                }
            }

            if WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SHOULDER) {
                // The press happened EARLIER, outside the area. This is the body slam.
                fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_SHOULDER.into(), true.into());
                return 0.into();
            }
            if pressed {
                // The press happened HERE, inside the area. This is the lariat, and where it
                // happened sets the animation speed.
                if let Some(x) = victim_pos_x(boma) {
                    state::set_lariat_button_push_pos_x(entry, x);
                }
                fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_LARIAT.into(), true.into());
                return 0.into();
            }
        }

        // Outside the area a press is REMEMBERED, not acted on. This one line is the whole of
        // "press early and he slams them instead".
        if pressed {
            WorkModule::on_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SHOULDER);
        }
    }

    // The same situation-swap-and-end tail every whip loop has. The source's `is_exist(ROPE)` guard
    // on the final transition is vacuous here for the ADR 0004 reason, so the motion ending is the
    // whole condition.
    if !MotionModule::is_end(boma) {
        let prev_ground = fighter.global_table[0x17] == *SITUATION_KIND_GROUND;
        let now_ground = fighter.global_table[0x16] == *SITUATION_KIND_GROUND;
        if !prev_ground && now_ground {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
            MotionModule::change_motion_inherit_frame(
                boma, Hash40::new("special_s_throw"), -1.0, 1.0, 0.0, false, false,
            );
            whip_kinetics(fighter, true);
        } else if prev_ground && !now_ground {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
            MotionModule::change_motion_inherit_frame(
                boma, Hash40::new("special_air_s_throw"), -1.0, 1.0, 0.0, false, false,
            );
            whip_kinetics(fighter, true);
        }
    } else {
        fighter.change_status(RAT_STATUS_KIND_SPECIAL_S_END.into(), false.into());
    }

    0.into()
}

/// The held victim's world x, or `None` if there is no live victim.
///
/// The source reaches the victim with
/// `BattleObjectManager::is_active_find_battle_object(get_int(SWING_THROWN_FIGHTER))` and then
/// `PostureModule::pos_x` on their accessor. Routed through the port's own stored id and
/// `crate::victim`, which already owns "is this cross-object handle safe to touch" -- see
/// `tools/check.sh` step 4d, which requires every cross-object handle to go through it.
unsafe fn victim_pos_x(boma: *mut BattleObjectModuleAccessor) -> Option<f32> {
    let id = state::swing_thrown_fighter(entry_of(boma));
    if !sv_battle_object::is_active(id) {
        return None;
    }
    let vboma = crate::victim::boma(id)?;
    Some(PostureModule::pos_x(vboma))
}

/// SPECIAL_S `status_end`, gaogaen `0x71000044d0`. It is FOUR INSTRUCTIONS and does nothing:
///
///     mov x0, x8 ; mov w1, wzr ; b lib::L2CValue     -- i.e. `return L2CValue(false)`
///
/// Worth stating because `tools/disasm --trace` reports this status_end as containing an
/// `init_settings` and a `set_fighter_status_data`. It does not: SPECIAL_S's end is 16 bytes and
/// SPECIAL_S_THROW's pre begins immediately after, so the trace ran straight off the end of one
/// function into the next. The two entries in `work/whip-source.txt` that share the addresses
/// 0x7100004614 and 0x7100004768 are the same function body seen twice, and transcribing the end
/// from that reading would have put a whole status setup where there is a bare return.
unsafe extern "C" fn special_s_end(fighter: &mut L2CFighterCommon) -> L2CValue {
    caught_but_not_thrown(fighter);
    false.into()
}

/// THE ONE FRAME THIS PORT ADDS, AND WHAT CLOSES IT.
///
/// His capture answer requests SPECIAL_S_THROW in the same breath as it accepts the victim, so a
/// catch the engine has made is always let go by THROW's end -- `0x1465ed7a5c` to the victim,
/// both unlinks. This port makes that request a frame later, from `try_catch`, once the victim
/// reads CATCHED (see `catch::accept_capture` for why). A hit landing on Pikachu in that frame
/// ends SPECIAL_S instead, and SPECIAL_S's end is his bare return -- so nothing released them.
/// "an opponent hits pikachu at the same time as the grab, resulting in the enemy getting stuck
/// at pikachu's feet" (2026-10-20): stuck in CATCHED, bound to our throw bone, until their
/// clatter ran out.
///
/// So when SPECIAL_S ends with a victim taken and the next status is not part of the move, this
/// runs THROW's release -- the end Incineroar would have reached, from the status he would already
/// have been in.
unsafe fn caught_but_not_thrown(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    if entry >= 8 || state::swing_thrown_fighter(entry) == *BATTLE_OBJECT_ID_INVALID as u32 {
        return;
    }
    let next = fighter.global_table[0xb].get_i32();
    if next == RAT_STATUS_KIND_SPECIAL_S_THROW
        || next == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || next == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || next == RAT_STATUS_KIND_SPECIAL_S_FAILURE
        || next == RAT_STATUS_KIND_SPECIAL_S_END
    {
        return;
    }
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} left SPECIAL_S for {next:#x} with {:#x} taken and THROW not yet entered -- releasing them as THROW's end would",
        state::swing_thrown_fighter(entry)
    ));
    whip_release_teardown(fighter);
}

/// SPECIAL_S_THROW `status_end`, gaogaen `0x7100004ba0`.
///
/// Retires the rope article, then runs the release sequence -- which the source INLINES here
/// rather than calling `0x71000206c0`, instruction for instruction identical to it. Transcribed as
/// the shared `whip_release` on purpose: one copy in the port for one behaviour in the game.
/// THE `change_status_exist` CALL IS OMITTED UNDER ADR 0004. It retires gaogaen's rope article,
/// which this port does not ship and cannot -- `tools/check.sh` step 4d fails the build if any code
/// requests `SWING_GAOGAEN_THROWN`, `_ATTACH_ROPE` or `_RETURN`. There is no article to retire, so
/// there is nothing for the call to do; it is not a gap in knowledge, it is a consequence of a
/// decision already made and checked.
unsafe fn special_s_throw_end_body(fighter: &mut L2CFighterCommon, line: &str) -> L2CValue {
    if !end_line_first(fighter, line) {
        return false.into();
    }
    whip_release(fighter);
    areas::close(fighter.module_accessor);
    false.into()
}

unsafe extern "C" fn special_s_throw_end(f: &mut L2CFighterCommon) -> L2CValue {
    special_s_throw_end_body(f, "End")
}

unsafe extern "C" fn special_s_throw_exit(f: &mut L2CFighterCommon) -> L2CValue {
    special_s_throw_end_body(f, "Exit")
}

/// SPECIAL_S_SHOULDER -- the body slam. Source pre `0x7100005170`, main `0x7100005550`,
/// end `0x7100005820`.
unsafe extern "C" fn shoulder_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, *FIGHTER_STATUS_ATTR_DISABLE_TURN_DAMAGE)
}

/// SOURCE, `0x7100005550`, in order:
///
///     if situation == GROUND { correct(GROUND, GROUND_CLIFF_STOP); change_motion("special_s_shoulder") }
///     else                   { correct(AIR);                       change_motion("special_air_s_shoulder") }
///     0x710001d4b0(agent, true)
///     sub_shift_status_main(<loop>)
/// The body slam has no motion-rate computation, so it gets a minimal ENTER of its own rather
/// than `lariat_begin`'s -- the rate fields would all be zero and reading them as data would be
/// its own small trap.
unsafe fn shoulder_begin(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    if entry >= 8 {
        return;
    }
    FOLLOWUP_TAG[entry] = "SLAM";
    let v = lariat_victim(boma);
    LARIAT_ACTIVE[entry] = true;
    LARIAT_VICTIM[entry] = v.map_or(*BATTLE_OBJECT_ID_INVALID as u32, |(id, _, _, _)| id);
    LARIAT_VDMG_IN[entry] = v.map_or(-1.0, |(_, _, _, d)| d);
    LARIAT_VDMG_LAST[entry] = LARIAT_VDMG_IN[entry];
    LARIAT_ATTACK_FRAMES[entry] = 0;
    LARIAT_FRAMES[entry] = 0;
    LARIAT_LOGGED[entry] = 0;
    LARIAT_OFF_MIN[entry] = f32::MAX;
    LARIAT_OFF_MAX[entry] = f32::MIN;
    LARIAT_RATE[entry] = MotionModule::rate(boma);
    LARIAT_HIT[entry] = false;
    LARIAT_HIT_OFF[entry] = f32::NAN;
    crate::telemetry::sink::diag(format!(
        "[rat] SLAM p{entry} ENTER -- victim {}",
        match v {
            Some((id, off, dy, d)) => format!("{id:#x} off=({off:.2},{dy:.2}) vdmg={d:.1}"),
            None => "NONE".to_string(),
        }
    ));
}

unsafe extern "C" fn shoulder_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    shoulder_begin(boma, entry_of(boma));
    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_shoulder"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_shoulder"), 0.0, 1.0, false, 0.0, false, false,
        );
    }
    whip_kinetics(fighter, true);
    fighter.sub_shift_status_main(L2CValue::Ptr(followup_main_loop as *const () as _))
}

unsafe fn shoulder_end_body(fighter: &mut L2CFighterCommon, line: &str) -> L2CValue {
    if !end_line_first(fighter, line) {
        return false.into();
    }
    // Before `whip_release`, for the same reason the lariat's verdict is: the release tears the
    // link down and the victim becomes unreadable, and their damage is the whole test.
    lariat_verdict(fighter.module_accessor, entry_of(fighter.module_accessor));
    whip_release(fighter);
    false.into()
}

unsafe extern "C" fn shoulder_end(f: &mut L2CFighterCommon) -> L2CValue {
    shoulder_end_body(f, "End")
}

unsafe extern "C" fn shoulder_exit(f: &mut L2CFighterCommon) -> L2CValue {
    shoulder_end_body(f, "Exit")
}

/// SPECIAL_S_LARIAT -- the spinning throw. Source pre `0x7100005870`, main `0x7100005c50`,
/// end `0x71000062c0`.

// ============================================================================================
// WHY THE LARIAT SOMETIMES SWINGS THROUGH NOTHING
//
// Reported: "alolan whip sometimes misses mario entirely when a lariat is correctly timed", and
// reproduced several times in pt38 -- 27 whips, 20 of which reached SPECIAL_S_LARIAT. That log
// cannot say which of the 20 connected, because NOTHING is logged between entering the lariat
// and leaving it: 567 `area:` lines describe the approach and then the move goes dark.
//
// So this does not guess at the cause. It records the three things that can produce a miss, per
// lariat, and ends with one greppable verdict so "sometimes" becomes a count.
//
// WHAT CAN MISS, and what each looks like here:
//
//   1. THE MOTION RATE SKIPS THE HITBOX. `lariat_main` sets the rate from where the button was
//      pressed inside the area:
//
//          dist = |button_push_pos_x - area_hit_pos_x| ;  t = dist / area_length
//          rate = special_s_lariat_motion_rate_min + (max - min) * t
//
//      `t` IS NOT CLAMPED. If `area_length` is small or stale relative to `dist`, t exceeds 1
//      and the rate exceeds the param's max -- and a large enough rate steps the motion past the
//      hitbox's active frames within a single game frame. The ENTER line prints every input and
//      the quotient, so an out-of-range `t` is visible rather than inferred.
//
//   2. THE VICTIM IS NOT WHERE THE SWING IS. Nothing in this port positions the victim during
//      the lariat -- the engine carries them on the capture node -- so if the capture has quietly
//      gone (link torn, `is_capture` false, the watchdog in `followup_main_loop` having released
//      a stale victim) they stand still while Pikachu swings. The per-frame line carries `off`,
//      the victim's x in Pikachu's own frame, next to `link` and `cap`.
//
//   3. THE HITBOX IS NEVER LIVE. `AttackModule::is_attack(boma, 0, false)` says whether group 0
//      has an active hitbox this frame. A lariat whose live-frame count stays 0 for its whole
//      duration failed in the ACMD or its frame window, which is a different bug from 1 and 2.
//
// The verdict compares the VICTIM'S OWN damage across the status, which is the only unambiguous
// test of connection: a hit raises it, hitlag and knockback do not.
//
// BOUNDED. `LARIAT_LINES` caps the per-frame lines per lariat, because twenty lariats at twenty
// frames each would bury the rest of the log, and the interesting frames are the early ones.
const LARIAT_LINES: i32 = 14;

static mut LARIAT_ACTIVE: [bool; 8] = [false; 8];
/// Which follow-up is being instrumented, so the same three functions serve both.
///
/// THE BODY SLAM NEEDS THE SAME TREATMENT AS THE LARIAT AND FOR THE SAME REASON. "the early
/// timing which sends the opponent up seems to go too fast, like it has no hitstun during the
/// hit" -- and the ACMD is not the cause. Its ATTACK carries a hitlag multiplier of 0.4, which is
/// a REDUCED freeze and would feel precisely like that, except `tools/check-acmd-values.sh`
/// verifies all 3594 non-geometric args against the source and passes: 0.4 is Incineroar's own
/// number, so the script is right.
///
/// What is left is the victim's STATE when the hit lands. A captured object does not take a
/// normal reaction, so a slam that connects while the capture is still up would launch them with
/// no hitlag at all -- which is the complaint, stated as a mechanism. `vst`, `cap` and `link` on
/// the frame the damage rises are what answer it, and those columns already exist for the lariat.
static mut FOLLOWUP_TAG: [&str; 8] = ["LARIAT"; 8];
static mut LARIAT_VICTIM: [u32; 8] = [0; 8];
static mut LARIAT_VDMG_IN: [f32; 8] = [0.0; 8];
static mut LARIAT_ATTACK_FRAMES: [i32; 8] = [0; 8];
static mut LARIAT_FRAMES: [i32; 8] = [0; 8];
static mut LARIAT_LOGGED: [i32; 8] = [0; 8];
static mut LARIAT_OFF_MIN: [f32; 8] = [0.0; 8];
static mut LARIAT_OFF_MAX: [f32; 8] = [0.0; 8];
/// Carried into the verdict so ONE grep correlates HIT/MISS with the rate that produced it.
///
/// I THOUGHT THIS WAS THE PRIME SUSPECT AND THE CODE REFUTES ME. Recorded because the refutation
/// is the useful part, and because shipping the guess as a headline would have aimed the next
/// playtest at the wrong column.
///
/// The idea was that `t = dist / len` is NOT clamped, and both positions feeding `dist` are WORLD
/// x -- `PostureModule::pos_x` of the victim -- while `len` is fixed at 14
/// (`|special_s_lariat_offset_x1 - ..._end_offset_x1|` = |-24 - -10|, confirmed in pt38's own
/// `area:` lines). If `lariat_area_hit_pos_x` ever failed to record it would stay 0.0, `dist`
/// would become the victim's ABSOLUTE world x, and the rate would scale with distance from the
/// stage centre -- a miss that depends on WHERE the whip happened, which is the shape of
/// "sometimes".
///
/// Three things kill it:
///
///   * `whip_update_areas` early-returns unless `victim_pos_x` is Some, and the `area:` line is
///     printed inside it -- so all 567 of those lines in pt38 are proof the read was working
///     throughout the area phase, which is exactly when AREA_FIRST is consumed.
///   * AREA_FIRST is raised only on the transition INTO the area and cleared by the loop that
///     records the position, so `dist` is the victim's travel WITHIN a 14-unit window. t <= ~1.
///   * `special_s_lariat_motion_rate_min`/`_max` are 1 and 2, so a t in [0,1] gives a rate in
///     [1,2], and the ACMD's hitbox runs frame 9 to `clear_all` at frame 20. Eleven frames cannot
///     be collapsed by 2x.
///
/// WHAT IS NOW THE LEADING CANDIDATE is case 2, the capture. The hitbox is a 7.29-radius sphere on
/// `arml` with no offset; the victim spends the whole approach at an `off` of -10 to -24, and the
/// only thing that brings them inside that sphere is the engine carrying them on the capture node.
/// If the capture has gone, Pikachu swings at nothing and the animation looks perfectly correct --
/// which is what "misses mario entirely" describes.
///
/// AND THE HITBOX GEOMETRY IS NOT THE BUG, WHICH IS WORTH STATING BECAUSE IT WAS ABOUT TO BE.
///
/// The reading above -- 7.29-radius sphere on `arml`, victim 13.26 away at closest approach --
/// is correct, and it was then written up as "the lariat's real defect is hitbox geometry, not
/// timing". That inference does not follow, and `hbtrace` settles it against Incineroar's own
/// skeleton rather than against intuition:
///
///     game_specialslariat (gaogaen, scale 1) -- 11 active hitbox-frames
///          f  id bone            REFERENCE x/y/z            OURS x/y/z     dev
///          9   0 arml        -1.37  10.59   2.97   -1.37  10.59   2.97    0.00
///         ..  ..                     ..                        ..         0.00
///         19   0 arml        -0.26  12.59  -7.20   -0.26  12.59  -7.20    0.00
///       mean deviation 0.00, worst 0.00 world units at f17 id0 arml (n=11)
///
/// Every frame is MEASURED, not skipped: `arml` is a bone Pikachu has, and hbtrace prints
/// "bone absent from one skeleton" / "NOT MEASURED" when it is not (see its guards). So our
/// hitbox sits exactly where Incineroar's sits, to two decimal places, for the whole live window.
///
/// WHAT THE TRACE ALSO SHOWS is why the move feels wrong anyway: the swing is mostly in Z, from
/// +2.97 to -7.20, while x stays between -3.35 and -0.26. It is a hitbox that passes THROUGH
/// Pikachu rather than out in front of him, reaching about 7 units either side. A victim beyond
/// that is not hit, and `LARIAT_HIT_OFF`'s every-hit-at-+7.08 is that edge.
///
/// So "the victim is too far through Pikachu before it lands" is a faithful reproduction of
/// Incineroar's own move on a body a fraction of his size. That is what "exact range from the
/// source character" produces here, and changing it would be inventing a number. If it is ever
/// to be changed, that is a deliberate design decision to depart from the source and belongs in
/// an ADR -- not a bug fix.
///
/// The rate is still printed, because ruling it out from a log beats ruling it out from a reading,
/// and because the per-frame `off`/`link`/`cap` columns are what will actually decide this.
static mut LARIAT_RATE: [f32; 8] = [0.0; 8];
/// Latched per frame, because a HIT releases the victim and the end of the status is too late to
/// read them. See `lariat_frame`.
static mut LARIAT_VDMG_LAST: [f32; 8] = [-1.0; 8];
static mut LARIAT_HIT: [bool; 8] = [false; 8];
/// Where the victim was, in Pikachu's own frame, on the frame the damage actually went up.
///
/// THE NUMBER THE COMPLAINT IS ABOUT. pt39 lands every one of its seven hits at off=+6.75 to
/// +7.08 -- the victim already through Pikachu and in FRONT of him -- and the three misses have
/// them at +9.54 and climbing to +31 while the hitbox is live. "Too far through pikachu before it
/// lands" is this column, and it is the same cause as the whiff rather than a second bug.
static mut LARIAT_HIT_OFF: [f32; 8] = [0.0; 8];

/// The victim's id, their x in Pikachu's own frame, their y offset, and their damage.
///
/// `None` when there is no live victim -- which is itself the answer to case 2 above.
unsafe fn lariat_victim(boma: *mut BattleObjectModuleAccessor) -> Option<(u32, f32, f32, f32)> {
    let id = state::swing_thrown_fighter(entry_of(boma));
    if id == *BATTLE_OBJECT_ID_INVALID as u32 || !sv_battle_object::is_active(id) {
        return None;
    }
    let vboma = crate::victim::boma(id)?;
    let off = (PostureModule::pos_x(vboma) - PostureModule::pos_x(boma)) * PostureModule::lr(boma);
    let dy = PostureModule::pos_y(vboma) - PostureModule::pos_y(boma);
    Some((id, off, dy, DamageModule::damage(vboma, 0)))
}

/// Called from `lariat_main`, after `set_rate`, with the numbers that produced the rate.
unsafe fn lariat_begin(
    boma: *mut BattleObjectModuleAccessor,
    entry: usize,
    rate: f32,
    push: f32,
    area_hit: f32,
    len: f32,
    t: f32,
    lo: f32,
    hi: f32,
) {
    if entry >= 8 {
        return;
    }
    FOLLOWUP_TAG[entry] = "LARIAT";
    let v = lariat_victim(boma);
    LARIAT_ACTIVE[entry] = true;
    LARIAT_VICTIM[entry] = v.map_or(*BATTLE_OBJECT_ID_INVALID as u32, |(id, _, _, _)| id);
    LARIAT_VDMG_IN[entry] = v.map_or(-1.0, |(_, _, _, d)| d);
    LARIAT_ATTACK_FRAMES[entry] = 0;
    LARIAT_FRAMES[entry] = 0;
    LARIAT_LOGGED[entry] = 0;
    LARIAT_OFF_MIN[entry] = f32::MAX;
    LARIAT_OFF_MAX[entry] = f32::MIN;
    LARIAT_RATE[entry] = rate;
    LARIAT_VDMG_LAST[entry] = v.map_or(-1.0, |(_, _, _, d)| d);
    LARIAT_HIT[entry] = false;
    LARIAT_HIT_OFF[entry] = f32::NAN;
    let who = match v {
        Some((id, off, dy, d)) => format!("{id:#x} off=({off:.2},{dy:.2}) vdmg={d:.1}"),
        None => "NONE".to_string(),
    };
    let warn = if !t.is_finite() || t > 1.0 {
        "  <- t OUT OF RANGE, so the rate exceeds the param max"
    } else {
        ""
    };
    crate::telemetry::sink::diag(format!(
        "[rat] {} p{entry} ENTER rate={rate:.3} from {lo:.2}+({hi:.2}-{lo:.2})*t, t={t:.3} \
         (dist={:.2} len={len:.2}, push={push:.2} area_hit={area_hit:.2}){warn} -- victim {who}",
        FOLLOWUP_TAG[entry],
        (push - area_hit).abs(),
    ));
}

/// Called every frame of the lariat from `followup_main_loop`.
unsafe fn lariat_frame(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    if entry >= 8 || !LARIAT_ACTIVE[entry] {
        return;
    }
    LARIAT_FRAMES[entry] += 1;
    let live = AttackModule::is_attack(boma, 0, false);
    if live {
        LARIAT_ATTACK_FRAMES[entry] += 1;
    }
    let v = lariat_victim(boma);
    if let Some((_, off, _, d)) = v {
        LARIAT_OFF_MIN[entry] = LARIAT_OFF_MIN[entry].min(off);
        LARIAT_OFF_MAX[entry] = LARIAT_OFF_MAX[entry].max(off);
        // LATCHED HERE, NOT READ AT THE END, and the first version got that wrong. `lariat_verdict`
        // re-read the victim after the status was over -- by which time a HIT has released them,
        // `swing_thrown_fighter` is invalid and `lariat_victim` returns None. So every one of
        // pt39's ten lariats printed UNKNOWN(victim gone), including the seven that connected.
        // A verdict that cannot say HIT is not a verdict.
        if d > LARIAT_VDMG_LAST[entry] + 0.01 && LARIAT_VDMG_LAST[entry] >= 0.0 {
            LARIAT_HIT[entry] = true;
            LARIAT_HIT_OFF[entry] = off;
        }
        LARIAT_VDMG_LAST[entry] = d;
    }
    if LARIAT_LOGGED[entry] >= LARIAT_LINES {
        return;
    }
    LARIAT_LOGGED[entry] += 1;
    // `d_arml` IS THE NUMBER THE HITBOX ACTUALLY TESTS, and `off` is not.
    //
    // The ACMD's hitbox is a 7.291667-radius sphere on bone `arml` with x/y/z offsets of zero, so
    // what decides a hit is the distance from THAT BONE to the victim -- not their offset from
    // Pikachu's centre, which is what every other line in this file reports. During a lariat the
    // arm swings well away from the centre, so the two can differ by more than the radius.
    //
    // This is the column that tells a geometric miss from a state one. pt38's last reading before
    // each lariat has the victim at an `off` of -12 to -23 while the lariat animation moves
    // Pikachu only +2.69 -- which would leave 9.4 against a 7.29 radius, a miss, except that
    // nothing there measured the ARM. If `d_arml` comes back comfortably under 7.29 on the live
    // frames and the swing still misses, the geometry is fine and the cause is elsewhere.
    let d_arml = match v {
        Some((id, _, _, _)) => crate::victim::boma(id).map(|vb| {
            let mut a = Vector3f { x: -9999.0, y: -9999.0, z: 0.0 };
            crate::phxvec::joint_global_position(boma, Hash40::new("arml"), &mut a, true);
            if a.x < -9000.0 {
                return -1.0;
            }
            let dx = PostureModule::pos_x(vb) - a.x;
            let dy = PostureModule::pos_y(vb) - a.y;
            (dx * dx + dy * dy).sqrt()
        }),
        None => None,
    };
    // `vst` IS THE CENTRAL COLUMN, and leaving it out was an oversight.
    //
    // Across pt38's twenty lariats the victim NEVER entered
    // FIGHTER_STATUS_KIND_SWING_GAOGAEN_LARIAT (0x17A) -- not once. They stay in
    // SWING_GAOGAEN_RETURN (0x179), drifting back along a rope ADR 0004 does not ship, which is
    // why they are still 12 to 23 units behind when the swing comes out.
    //
    // Nothing in `lua2cpp_gaogaen.nro` requests 0x17A -- `--scan 0x27e0` finds it nowhere -- and
    // the single reference in `lua2cpp_common.nro`, at 0x710028ff74, is a `globalTable[0xb]`
    // next-status GUARD inside a status_end, not a transition. The engine does it: `main` at
    // 0x637ec4 loads `mov w1, #0x17a` straight into the argument register for
    // `StatusModule::change_status_request`, reached through the same `vtable[0x48]` that the
    // Revenge HIT/TURN branch uses. So this is the same class of gap as that one -- a victim-side
    // transition the engine makes for Incineroar and cannot make for a Pikachu captor.
    //
    // Printing `vst` makes the next log say so directly instead of by inference, and it is the
    // number that will confirm a fix: 0x17a here, `d_arml` under 7.29, VERDICT HIT.
    let vst = match v {
        Some((id, _, _, _)) => crate::victim::boma(id).map(|vb| StatusModule::status_kind(vb)),
        None => None,
    };
    let where_ = match v {
        Some((_, off, dy, d)) => format!(
            "off=({off:.2},{dy:.2}) vdmg={d:.1} vst={} d_arml={} (hitbox r=7.29)",
            vst.map_or("-".to_string(), |s| format!("{s:#x}")),
            match d_arml {
                Some(d) if d >= 0.0 => format!("{d:.2}"),
                Some(_) => "bone absent".to_string(),
                None => "-".to_string(),
            }
        ),
        None => "victim GONE".to_string(),
    };
    // PIKACHU'S OWN x AND lr, so `off` can be DECOMPOSED. Without these the column is a
    // difference of two moving things and every reading of it is a guess.
    //
    // It already cost one. During SWING_GAOGAEN_RETURN the victim closes at exactly +2.80 per
    // frame -- `special_s_through_target_return_speed` to the digit, so the param provider and the
    // engine are both correct -- but across the lariat the closing rate works out at about 3.9
    // (27.28 units in 7 game frames). I was ready to blame the return speed for that; the return
    // speed is exact, so the remainder is Pikachu, and `off` alone cannot say how much or which
    // way. `moved x +2.69` for the whole motion does not reconcile with ~1.1 per frame of closing
    // either, which is the contradiction these two columns exist to settle.
    crate::telemetry::sink::diag(format!(
        "[rat] {} p{entry} f{:.1} rate={:.2} attack={live} link={} cap={} \
         pika_x={:.2} lr={:.0} {where_}",
        FOLLOWUP_TAG[entry],
        MotionModule::frame(boma),
        MotionModule::rate(boma),
        LinkModule::is_link(boma, *LINK_NO_CAPTURE),
        CaptureModule::is_capture(boma),
        PostureModule::pos_x(boma),
        PostureModule::lr(boma),
    ));
}

/// Called from `lariat_end`. ONE LINE, and HIT/MISS is the word to grep for.
unsafe fn lariat_verdict(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    if entry >= 8 || !LARIAT_ACTIVE[entry] {
        return;
    }
    LARIAT_ACTIVE[entry] = false;
    let was = LARIAT_VDMG_IN[entry];
    let now = LARIAT_VDMG_LAST[entry];
    // FROM THE LATCH, not from a fresh read. A hit releases the victim, so re-reading them here
    // returns None and reported UNKNOWN for all ten of pt39's lariats -- seven of which had
    // landed. UNKNOWN now means only what it says: no victim was ever readable.
    let verdict = if LARIAT_HIT[entry] {
        "HIT"
    } else if was >= 0.0 && now >= 0.0 {
        "MISS"
    } else {
        "UNKNOWN(no victim seen)"
    };
    let span = if LARIAT_OFF_MIN[entry] == f32::MAX {
        "-".to_string()
    } else {
        format!("{:.2}..{:.2}", LARIAT_OFF_MIN[entry], LARIAT_OFF_MAX[entry])
    };
    crate::telemetry::sink::diag(format!(
        "[rat] {} p{entry} VERDICT {verdict} rate={:.3} hit_off={} -- victim {:#x} \
         vdmg {was:.1} -> {now:.1}, {} frame(s), hitbox live on {} of them, off ranged {span}",
        FOLLOWUP_TAG[entry],
        LARIAT_RATE[entry],
        if LARIAT_HIT_OFF[entry].is_nan() {
            "-".to_string()
        } else {
            format!("{:+.2}", LARIAT_HIT_OFF[entry])
        },
        LARIAT_VICTIM[entry],
        LARIAT_FRAMES[entry],
        LARIAT_ATTACK_FRAMES[entry],
    ));
}
unsafe extern "C" fn lariat_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, *FIGHTER_STATUS_ATTR_DISABLE_TURN_DAMAGE)
}

/// The only follow-up that is not just motion-plus-kinetics: its ANIMATION SPEED is interpolated
/// by how far into the lariat window the button was pressed.
///
/// SOURCE, `0x7100005c50`, after the motion change:
///
///     dist = math_abs(get_float(LARIAT_BUTTON_PUSH_POS_X) - get_float(LARIAT_AREA_HIT_POS_X))
///     len  = get_float(LARIAT_AREA_LENGTH)
///     t    = 1.0
///     if 0 < len { t = dist / len }
///     lo   = param_special_s.special_s_lariat_motion_rate_min
///     hi   = param_special_s.special_s_lariat_motion_rate_max
///     MotionModule::set_rate(lo + (hi - lo) * t)
///
/// THE THREE FLOATS COME FROM `state`, NOT FROM `WorkModule`. They are gaogaen instance-work
/// floats 0x50, 0x51 and 0x52, and Pikachu's `FIGHTER_INSTANCE_WORK_ID_FLOAT_TERM` is 0x4C -- so
/// unlike most of the collisions in this port these would be a genuine out-of-bounds write rather
/// than a silent alias. See the header of `state.rs`.
unsafe extern "C" fn lariat_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);

    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_lariat"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_lariat"), 0.0, 1.0, false, 0.0, false, false,
        );
    }

    let dist = (state::lariat_button_push_pos_x(entry) - state::lariat_area_hit_pos_x(entry)).abs();
    let len = state::lariat_area_length(entry);
    let t = if len > 0.0 { dist / len } else { 1.0 };
    let lo = WorkModule::get_param_float(
        boma,
        hash40("param_special_s"),
        hash40("special_s_lariat_motion_rate_min"),
    );
    let hi = WorkModule::get_param_float(
        boma,
        hash40("param_special_s"),
        hash40("special_s_lariat_motion_rate_max"),
    );
    let rate = lo + (hi - lo) * t;
    MotionModule::set_rate(boma, rate);
    lariat_begin(
        boma,
        entry,
        rate,
        state::lariat_button_push_pos_x(entry),
        state::lariat_area_hit_pos_x(entry),
        len,
        t,
        lo,
        hi,
    );

    whip_kinetics(fighter, true);
    fighter.sub_shift_status_main(L2CValue::Ptr(followup_main_loop as *const () as _))
}

unsafe fn lariat_end_body(fighter: &mut L2CFighterCommon, line: &str) -> L2CValue {
    if !end_line_first(fighter, line) {
        return false.into();
    }
    // BEFORE `whip_release`, which tears the link down and would make the victim unreadable --
    // the verdict needs their damage, and that is the whole test of whether the swing connected.
    lariat_verdict(fighter.module_accessor, entry_of(fighter.module_accessor));
    whip_release(fighter);
    false.into()
}

unsafe extern "C" fn lariat_end(f: &mut L2CFighterCommon) -> L2CValue {
    lariat_end_body(f, "End")
}

unsafe extern "C" fn lariat_exit(f: &mut L2CFighterCommon) -> L2CValue {
    lariat_end_body(f, "Exit")
}

/// SPECIAL_S_FAILURE -- the whiff. Source pre `0x7100006310`, main `0x71000066f0`,
/// end `0x7100006ab0`.
unsafe extern "C" fn failure_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, *FIGHTER_STATUS_ATTR_DISABLE_TURN_DAMAGE)
}

/// SOURCE, `0x71000066f0`: motion, kinetics, and then INCINEROAR HURTS HIMSELF FOR MISSING --
/// `special_s_fail_damage` out of his own param, applied with `DamageModule::add_damage`, gated on
/// `HitModule::get_total_status` being HIT_STATUS_NORMAL so it does not land while he is invincible
/// or already in hitlag.
unsafe extern "C" fn failure_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_failure"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_failure"), 0.0, 1.0, false, 0.0, false, false,
        );
    }
    whip_kinetics(fighter, true);

    if HitModule::get_total_status(boma, 0) as i32 == *HIT_STATUS_NORMAL {
        let damage = WorkModule::get_param_float(
            boma,
            hash40("param_special_s"),
            hash40("special_s_fail_damage"),
        );
        DamageModule::add_damage(boma, damage, 0);
    }

    fighter.sub_shift_status_main(L2CValue::Ptr(followup_main_loop as *const () as _))
}

/// SOURCE, `0x7100006ab0`: the release, and then -- uniquely among the six -- IT TURNS HIM AROUND.
///
///     0x71000206c0(agent)
///     if <situation test> { PostureModule::reverse_lr(); PostureModule::update_rot_y_lr() }
/// THE TURN-AROUND HAS NEVER HAPPENED EITHER, for the same reason the release never has.
///
/// This is the second casualty of the dead `End` line and it is the one you can see: Incineroar
/// ends a whiffed whip facing the other way, and modified Pikachu has been shrugging and staying
/// put through every one of the 24 failures in pt22. It comes back with the release, on the line
/// that arrives.
unsafe fn failure_end_body(fighter: &mut L2CFighterCommon, line: &str) -> L2CValue {
    if !end_line_first(fighter, line) {
        return false.into();
    }
    let boma = fighter.module_accessor;
    whip_release(fighter);
    // `next == DOWN_SPOT`, NOT `situation == GROUND`, AND THE PLAYTEST CONFIRMED IT BEFORE THE
    // DECOMP DID: "Pikachu now behaves correctly after a missed whip, no turn around."
    //
    // `SpecialSFailure_end` is two statements -- the shared release, then:
    //
    //     if globalTable[0xb] == FIGHTER_STATUS_KIND_DOWN_SPOT {
    //         PostureModule::reverse_lr(); PostureModule::update_rot_y_lr()
    //     }
    //
    // So Incineroar turns around only when the whiff puts him on the FLOOR, not on every grounded
    // whiff. Reading it as a situation test would have spun Pikachu on his heel after every shrug,
    // which is a thing Incineroar does not do.
    if fighter.global_table[0xb] == *FIGHTER_STATUS_KIND_DOWN_SPOT {
        PostureModule::reverse_lr(boma);
        PostureModule::update_rot_y_lr(boma);
    }
    false.into()
}

unsafe extern "C" fn failure_end(f: &mut L2CFighterCommon) -> L2CValue {
    failure_end_body(f, "End")
}

unsafe extern "C" fn failure_exit(f: &mut L2CFighterCommon) -> L2CValue {
    failure_end_body(f, "Exit")
}

/// SPECIAL_S_END -- the common exit. Source pre `0x7100006b70`, main `0x7100006f50`,
/// end `0x7100007380`.
///
/// Its pre is the ONLY one of the six whose `set_fighter_status_data` passes no status attr at all:
/// no START_TURN, no DISABLE_TURN_DAMAGE.
unsafe extern "C" fn end_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_pre(fighter, 0)
}

/// SOURCE, `0x7100006f50`: motion, kinetics, then a last chance to drop a victim who is somehow
/// still attached -- the same parent-id-against-SWING_THROWN_FIGHTER test the release helper opens
/// with, without the node half.
unsafe extern "C" fn end_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
        MotionModule::change_motion(
            boma, Hash40::new("special_s_end"), 0.0, 1.0, false, 0.0, false, false,
        );
    } else {
        GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
        MotionModule::change_motion(
            boma, Hash40::new("special_air_s_end"), 0.0, 1.0, false, 0.0, false, false,
        );
    }
    whip_kinetics(fighter, true);

    let link = *LINK_NO_CAPTURE;
    if LinkModule::is_link(boma, link) {
        let parent = LinkModule::get_parent_id(boma, link, false);
        // `state`, not `WorkModule` -- see `state.rs`. Gaogaen's
        // `..._INT_BATTLE_OBJECT_ID_SWING_THROWN_FIGHTER` is 0x100000C0, which lands inside
        // Pikachu's own int block (his INT_TERM is 0x100000C2), so writing it there is a silent
        // alias rather than an error.
        let thrown = state::swing_thrown_fighter(entry_of(boma));
        if parent as u32 == thrown {
            LinkModule::unlink(boma, link);
        }
    }

    fighter.sub_shift_status_main(L2CValue::Ptr(followup_main_loop as *const () as _))
}

/// SOURCE, `0x7100007380`: retire the rope and nothing else --
/// `change_status_exist(ROPE, WEAPON_GAOGAEN_ROPE_STATUS_KIND_END)`, which `rope_end` is. Until
/// 2026-10-18 there was no rope to retire (ADR 0004); the visual rope is that article now.
unsafe extern "C" fn end_end(fighter: &mut L2CFighterCommon) -> L2CValue {
    rope_end(fighter.module_accessor);
    false.into()
}

/// IS THE FIGHTER WE CAUGHT STILL THERE? -- gaogaen `0x7100021910`.
///
/// A watchdog, and the reason the whip does not leave a victim welded on when something unusual
/// happens to them. It re-reads the stored id every frame and asks four separate questions: the id
/// is not INVALID, the object is not null, the object is active, and it is a FIGHTER currently in
/// one of the four `SWING_GAOGAEN_*` victim statuses. Anything else and the caller tears the link
/// down.
///
/// ALL FOUR STATUSES ARE TESTED, INCLUDING THE THREE ADR 0004 EXCLUDES. `_ATTACH_ROPE`, `_RETURN`
/// and `_THROWN` belong to the rope flight this port does not implement, so those comparisons can
/// never match here -- but they are read-only comparisons, not requests, so this is a literal
/// transcription and `tools/check-victim.sh` is satisfied by construction: it greps for the
/// constants inside a `change_status` call, which is the thing that actually crashes.
unsafe fn whip_victim_held(boma: *mut BattleObjectModuleAccessor) -> bool {
    let id = state::swing_thrown_fighter(entry_of(boma));
    if id == *BATTLE_OBJECT_ID_INVALID as u32 {
        return false;
    }
    if sv_battle_object::is_null(id) {
        return false;
    }
    if !sv_battle_object::is_active(id) {
        return false;
    }
    if sv_battle_object::category(id) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return false;
    }
    // Through `crate::victim::boma`, which is the ONLY sanctioned way to turn an id into another
    // object's accessor here -- it re-checks plausibility, null and that the accessor's own
    // `battle_object_id` matches what was asked for. `tools/check-victim.sh` fails the build on a
    // raw `sv_battle_object::module_accessor`, and it caught this exact line.
    let Some(vboma) = crate::victim::boma(id) else {
        return false;
    };
    let st = StatusModule::status_kind(vboma);
    st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED
        || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_ATTACH_ROPE
        || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_RETURN
        || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN
}

/// Hands gravity back, gaogaen `0x710001fc90`. Self-gating on its own flag, so it is safe to call
/// every frame -- which is what the source does.
unsafe fn whip_air_gravity(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_ENABLE_GRAVITY) {
        return;
    }
    WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_ENABLE_GRAVITY);
    let gravity = *FIGHTER_KINETIC_ENERGY_ID_GRAVITY;
    // The two situations do DIFFERENT things, not one thing conditionally: in the air gravity is
    // reset and switched on, on the ground it is only un-disabled. Worth being exact about --
    // resetting gravity on a grounded fighter is how a move ends up popping him off the floor.
    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        KineticUtility::clear_unable_energy(gravity, boma);
    } else {
        reset_energy(fighter, gravity, *ENERGY_GRAVITY_RESET_TYPE_GRAVITY, 0.0);
        KineticModule::enable_energy(boma, gravity);
    }
}

/// AFTER A WHIP YOU DRIFT LESS, and this is where that comes from -- gaogaen `0x710001ff80`.
///
/// Nothing in the recording hinted at this and nothing about the move's description implies it: the
/// follow-up restores air control with the fighter's ordinary air stats MULTIPLIED by two
/// whip-specific params.
///
///     accel_x_mul = air_accel_x_mul    * special_s_attack_after_control_speed_x_mul
///     accel_x_add = air_accel_x_add    * special_s_attack_after_control_speed_x_mul
///     stable      = air_speed_x_stable * special_s_attack_after_control_speed_x_stable
///
/// `air_accel_x_mul`, `air_accel_x_add` and `air_speed_x_stable` are read with NO parent param --
/// they are the fighter's own attributes out of `fighter_param`, so on a Pikachu they are PIKACHU's
/// air stats, scaled by Incineroar's after-attack multipliers. That is the correct reading of the
/// source and also the behaviour this moveset wants: Pikachu's mobility, Incineroar's move.
unsafe fn whip_air_control(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    if !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_WORK_ID_FLAG_AIR_CONTROL) {
        return;
    }
    // Tested against SITUATION_KIND_AIR explicitly, not "not ground" -- there is a third situation
    // (CLIFF) and the source does not run this in it.
    if fighter.global_table[0x16] != *SITUATION_KIND_AIR {
        return;
    }
    let control = *FIGHTER_KINETIC_ENERGY_ID_CONTROL;
    reset_energy(
        fighter,
        control,
        *ENERGY_CONTROLLER_RESET_TYPE_FALL_ADJUST,
        0.0,
    );
    KineticModule::enable_energy(boma, control);

    let after_mul = WorkModule::get_param_float(
        boma,
        hash40("param_special_s"),
        hash40("special_s_attack_after_control_speed_x_mul"),
    );
    let accel_mul = WorkModule::get_param_float(boma, hash40("air_accel_x_mul"), 0) * after_mul;
    let accel_add = WorkModule::get_param_float(boma, hash40("air_accel_x_add"), 0) * after_mul;
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(accel_mul));
    sv_kinetic_energy::controller_set_accel_x_mul(fighter.lua_state_agent);
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(accel_add));
    sv_kinetic_energy::controller_set_accel_x_add(fighter.lua_state_agent);

    let stable = WorkModule::get_param_float(boma, hash40("air_speed_x_stable"), 0)
        * WorkModule::get_param_float(
            boma,
            hash40("param_special_s"),
            hash40("special_s_attack_after_control_speed_x_stable"),
        );
    fighter.agent.clear_lua_stack();
    fighter.agent.push_lua_stack(&mut L2CValue::new_int(control as u64));
    fighter.agent.push_lua_stack(&mut L2CValue::new_num(stable));
    sv_kinetic_energy::set_stable_speed(fighter.lua_state_agent);

    WorkModule::off_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_WORK_ID_FLAG_AIR_CONTROL);
}

/// THE PER-FRAME LOOP SHARED BY SHOULDER, LARIAT, FAILURE AND END.
///
/// The game has four of these -- `0x7100021d00`, `0x7100020fc0`, `0x7100020aa0`, `0x710001f770` --
/// and their heads and tails are instruction-for-instruction identical. They differ only in the two
/// motion names and in whether they carry a body. So this is one function branching on status, for
/// the same reason `whip_kinetics` is: four summaries of one shape is how the old implementation
/// drifted.
///
/// THE TRANSITIONS ARE THE GAME'S OWN, WHICH IS THE POINT. `sub_transition_group_check_air_cliff`,
/// `sub_wait_ground_check_common` and `sub_air_check_fall_common` are `L2CFighterCommon` methods
/// compiled into the engine; the source calls them and so does this. Nothing here reimplements
/// "when should the whip end" -- it asks the same three questions in the same order and honours the
/// same answers.
///
/// THE COMMON CHECKS ONLY RUN WHEN THE ANIMATION IS CANCELLABLE. `is_enable_cancel` gates them,
/// which is not obvious and matters: before that point the fighter cannot be pulled out into wait
/// or fall no matter what the ground says.
unsafe fn whip_followup_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let status = StatusModule::status_kind(boma);

    // THE LARIAT'S SLOW WIND-UP HAS A SECOND HALF, AND THE PORT ONLY HAD THE FIRST.
    //
    // `lariat_main` interpolates the animation rate by how late in the window the button came --
    // `lo + (hi - lo) * t` between `special_s_lariat_motion_rate_min` and `_max` -- and then
    // nothing ever put it back. So a late press slowed the ENTIRE lariat, hit included, instead
    // of only its wind-up.
    //
    // `SpecialSLariat_main_loop` is where it comes back, and `check-callparity.sh` is what
    // pointed here: `MotionModule::rate` and `set_frame` are called by the source and by nothing
    // in this port.
    //
    //     if MotionModule::rate() != 1.0 {
    //         target = WorkModule::get_float(SPECIAL_S_FLOAT_LARIAT_HIT_FRAME)
    //         if target <= MotionModule::frame() {
    //             MotionModule::set_frame(target, true)
    //             MotionModule::set_rate(1.0)
    //         }
    //     }
    //
    // So the animation crawls until it reaches the hit frame, then SNAPS to exactly that frame
    // and runs at full speed from there. The hit itself always lands at the same point of the
    // animation however late the input was; only the approach stretches. `LARIAT_HIT_FRAME` is
    // already set to 9.0 by this moveset's own ACMD, so the value was there the whole time.
    if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT || status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER {
        lariat_frame(boma, entry_of(boma));
    }
    if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        let rate = MotionModule::rate(boma);
        if rate != 1.0 {
            let target = WorkModule::get_float(
                boma,
                *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLOAT_LARIAT_HIT_FRAME,
            );
            if target <= MotionModule::frame(boma) {
                MotionModule::set_frame(boma, target, true);
                MotionModule::set_rate(boma, 1.0);
            }
        }
    }

    // SPECIAL_S's OWN main_loop IS THIS SAME SKELETON -- `0x71000239d0` is instruction-for-
    // instruction the follow-ups' loop with the start motions, no victim watchdog, and no gravity
    // restore. Five of the six loops are one function.
    let (mot_ground, mot_air) = if status == *FIGHTER_STATUS_KIND_SPECIAL_S {
        ("special_s_start", "special_air_s_start")
    } else if status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER {
        ("special_s_shoulder", "special_air_s_shoulder")
    } else if status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        ("special_s_lariat", "special_air_s_lariat")
    } else if status == RAT_STATUS_KIND_SPECIAL_S_FAILURE {
        ("special_s_failure", "special_air_s_failure")
    } else {
        ("special_s_end", "special_air_s_end")
    };

    if fighter.sub_transition_group_check_air_cliff().get_bool() {
        return 1.into();
    }
    if CancelModule::is_enable_cancel(boma) {
        if fighter.sub_wait_ground_check_common(false.into()).get_bool() {
            return 1.into();
        }
        if fighter.sub_air_check_fall_common().get_bool() {
            return 1.into();
        }
    }

    // SHOULDER and LARIAT only: drop a victim who has stopped being a victim. FAILURE never had
    // one and END has already let go.
    if status == RAT_STATUS_KIND_SPECIAL_S_SHOULDER || status == RAT_STATUS_KIND_SPECIAL_S_LARIAT {
        if LinkModule::is_link(boma, *LINK_NO_CAPTURE)
            && !WorkModule::is_flag(boma, *FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_HIT)
            && !whip_victim_held(boma)
        {
            // `whip_release` returns false when it bailed out early and true when it actually tore
            // the link down; only then is the stored id stale and worth clearing.
            // The watchdog calls the BODY: see `whip_release_teardown`. It has already decided,
            // from the three conditions above, that the victim is stale.
            {
                whip_release_teardown(fighter);
                state::set_swing_thrown_fighter(entry_of(boma), *BATTLE_OBJECT_ID_INVALID as u32);
            }
        }
    }

    if !MotionModule::is_end(boma) {
        // LANDING OR LEAVING THE GROUND MID-ANIMATION swaps to the matching motion and KEEPS THE
        // FRAME -- `change_motion_inherit_frame`, not `change_motion` -- then re-runs the kinetics
        // for the new situation. Without this the follow-up restarts its animation on every
        // transition, which is what "it visually looks like the character models are off" was.
        let prev_ground = fighter.global_table[0x17] == *SITUATION_KIND_GROUND;
        let now_ground = fighter.global_table[0x16] == *SITUATION_KIND_GROUND;
        if !prev_ground && now_ground {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND_CLIFF_STOP));
            MotionModule::change_motion_inherit_frame(
                boma, Hash40::new(mot_ground), -1.0, 1.0, 0.0, false, false,
            );
            whip_kinetics(fighter, true);
        } else if prev_ground && !now_ground {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
            MotionModule::change_motion_inherit_frame(
                boma, Hash40::new(mot_air), -1.0, 1.0, 0.0, false, false,
            );
            whip_kinetics(fighter, true);
        }
        // SPECIAL_S calls only the air-control half. The gravity restore is a follow-up thing:
        // during the catch itself gravity is still being held off deliberately.
        if status != *FIGHTER_STATUS_KIND_SPECIAL_S {
            whip_air_gravity(fighter);
        }
        whip_air_control(fighter);
    } else if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        fighter.change_status((*FIGHTER_STATUS_KIND_WAIT).into(), false.into());
    } else {
        fighter.change_status((*FIGHTER_STATUS_KIND_FALL).into(), false.into());
    }

    0.into()
}

unsafe extern "C" fn followup_main_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    whip_followup_loop(fighter)
}

/// Whether the whip selects its own ledge-grab box, as Incineroar's SPECIAL_S main does (see the
/// SOURCE note at the end of `special_s_main`).
///
/// OFF BY DEFAULT, AND ARMING IT IS A SINGLE-VARIABLE EXPERIMENT FOR A WATCHED BOOT. It needs the
/// box at index 1 of Pikachu's vl.prc, and `tools/gen-vlprc.sh` ships that file exactly when this
/// line reads `true` -- it greps this line, so the flag and the file cannot disagree. The last
/// vl.prc this mod shipped crashed on fighter load and that cause is not settled (gen-vlprc.sh's
/// header and check.sh 3b read it differently), so the observable on arming is, first, that
/// Pikachu loads at all, and then how the whip behaves at a ledge against Incineroar's.
pub const WHIP_CLIFF_HANGDATA: bool = true;
/// `FIGHTER_GAOGAEN_CLIFF_HANG_DATA_SPECIAL_S` (const-table offset 0xb610, value 1): the index the
/// source passes, and the one `gen-vlprc.sh` asserts the appended box lands at.
const WHIP_CLIFF_HANGDATA_INDEX: u32 = 1;

/// All six statuses, pre / main / end, each transcribed from the address named on it.
///
/// Registering this REPLACES `specials/specials/mod.rs` for the whip. The two must never be
/// installed at once -- whichever registered last would silently own the status, and "which
/// implementation am I testing" is not a question worth having.
pub fn install() {
    crate::charaslot::agent("pikachu")
        .status(Pre, *FIGHTER_STATUS_KIND_SPECIAL_S, special_s_pre)
        .status(Init, *FIGHTER_STATUS_KIND_SPECIAL_S, special_s_init)
        .status(Main, *FIGHTER_STATUS_KIND_SPECIAL_S, special_s_main)
        .status(End, *FIGHTER_STATUS_KIND_SPECIAL_S, special_s_end)
        .status(Pre, RAT_STATUS_KIND_SPECIAL_S_THROW, special_s_throw_pre)
        .status(Main, RAT_STATUS_KIND_SPECIAL_S_THROW, special_s_throw_main)
        .status(End, RAT_STATUS_KIND_SPECIAL_S_THROW, special_s_throw_end)
        .status(Exit, RAT_STATUS_KIND_SPECIAL_S_THROW, special_s_throw_exit)
        .status(Pre, RAT_STATUS_KIND_SPECIAL_S_SHOULDER, shoulder_pre)
        .status(Main, RAT_STATUS_KIND_SPECIAL_S_SHOULDER, shoulder_main)
        .status(End, RAT_STATUS_KIND_SPECIAL_S_SHOULDER, shoulder_end)
        .status(Exit, RAT_STATUS_KIND_SPECIAL_S_SHOULDER, shoulder_exit)
        .status(Pre, RAT_STATUS_KIND_SPECIAL_S_LARIAT, lariat_pre)
        .status(Main, RAT_STATUS_KIND_SPECIAL_S_LARIAT, lariat_main)
        .status(End, RAT_STATUS_KIND_SPECIAL_S_LARIAT, lariat_end)
        .status(Exit, RAT_STATUS_KIND_SPECIAL_S_LARIAT, lariat_exit)
        .status(Pre, RAT_STATUS_KIND_SPECIAL_S_FAILURE, failure_pre)
        .status(Main, RAT_STATUS_KIND_SPECIAL_S_FAILURE, failure_main)
        .status(End, RAT_STATUS_KIND_SPECIAL_S_FAILURE, failure_end)
        .status(Exit, RAT_STATUS_KIND_SPECIAL_S_FAILURE, failure_exit)
        .status(Pre, RAT_STATUS_KIND_SPECIAL_S_END, end_pre)
        .status(Main, RAT_STATUS_KIND_SPECIAL_S_END, end_main)
        .status(End, RAT_STATUS_KIND_SPECIAL_S_END, end_end)
        .on_line(Main, rope_watch)
        .on_line(Main, air_whip_refresh)
        .install();
    areas::install();
    catch::install();
    hit::install();
}

/// WHERE THE ROPES ARE, in the captor's facing frame at the moment of the throw.
///
/// MEASURED, LIKE `ROPE_HOLD_FRAMES`, AND FOR THE SAME REASON. The ropes belong to gaogaen's
/// ROPE article, which ADR 0004 excludes, so their position is not in `param_special_s` -- the
/// whole object is dumped in `tools/prc-tool` output and there is no rope entry in it. What there
/// is instead is 8070 frames of traced native Incineroar, and the outbound leg in them has ZERO
/// variance across 58 whips:
///
///     victim st  frame  off        delta
///     0x176      19     +1.49              last CATCHED frame, being dragged in
///     0x177      0      -7.09              THROWN begins, always here
///     0x177      1      -18.29     -11.20  = special_s_through_target_speed
///     0x177      2      -29.49     -11.20
///     0x177      3      -40.69     -11.20  <- the ropes
///     0x178      0      -41.55             ATTACH_ROPE
///     0x178      -      -48.15      -6.60  = four frames of _speed_over_rope (1.6)
///     0x178      -      -48.32 .. -49.39   a decaying spring tail, 1.24 in total
///     0x179      1      -46.59     +2.80   = special_s_through_target_return_speed
///
/// Every number in that table except the two `off` extremes is a param this port already reads.
/// `-40.69` is exactly `-7.09 - 3 * 11.20`, so the leg is four frames of the game's own speed and
/// the constant is really "four frames" written as a distance -- which is the form the trigger
/// needs, because comparing a world x cannot drift with a captor who is still sliding.
///
/// THE PORT WAS USING `special_s_lariat_offset_x1` (-24) FOR THIS, and that is the reported bug:
/// -24 puts the line between the second and third frame of the leg, so the victim attached at
/// -29.49 instead of -40.69. One frame short of the ropes, every time. "It goes 4 tiles in the
/// training room instead of 5."
const ROPE_OFFSET_X: f32 = -40.69;
/// Status float 0x1000008, unnamed in the constant table: native generate_rope's posts' height.
const SPECIAL_S_FLOAT_ROPE_Y: i32 = 0x0100_0008;

/// How far the ropes give before they stop, measured from `ROPE_OFFSET_X`.
///
/// The 6.60 and the 1.24 spring tail in the table above, which together put the native extreme at
/// off = -48.53. The engine produces this leg ITSELF once the victim is past
/// `SPECIAL_S_FLOAT_ROPE_X` -- it drops them from `_speed` to `_speed_over_rope` -- so this is not
/// a motion this port drives, it is only where it stops.
///
/// AND THE VARIANCE WAS THE MISSING STOP, NOT THE CREEP. Before the rope was a place at all the
/// port let that 1.6 run until the hold timer happened to fire, and the same whip finished
/// anywhere from -48.69 to -58.29: "modified pikachu sometimes throws farther". The creep is
/// deterministic; what was not was when anybody told it to end.
///
/// AND THE PORT PAYS IT OUT ITSELF NOW, in `whip_flight`. The round that added this constant
/// assumed the engine would produce the slow leg once the victim passed `SPECIAL_S_FLOAT_ROPE_X`,
/// and recorded the ATTACH_ROPE animation as a known gap. pt23 measured both assumptions false:
/// the victim took FIVE full 11.20 steps to -51.89 where native takes four to -40.69, and then
/// sat at -51.89 for every one of the twenty hold frames. The engine has the number -- `rope_x`
/// and `GENERATED_ROPE` are both in the param log -- and does not act on it in time.
///
/// So the attach happens at the line, which is native's timing and native's position, and the
/// give is paid out one `_speed_over_rope` per frame inside ATTACH_ROPE, which is native's status
/// as well. The gap is closed rather than recorded.
const ROPE_STRETCH_X: f32 = 7.84;

/// How long the ropes hold the victim, in captor animation frames.
///
/// THE ONE NUMBER IN THE WHIP THAT IS MEASURED RATHER THAN READ. It is not in `param_special_s` --
/// the whole object is dumped in `tools/prc-tool` output and there is no rope entry in it -- because
/// it belongs to the rope ARTICLE, which ADR 0004 excludes. So it comes from three native whips
/// that agree to the frame:
///
///     NATIVE captor st=0x1e1 f=44 | victim st=0x178 off=-41.55
///     NATIVE captor st=0x1e1 f=64 | victim st=0x179 off=-46.59
///     NATIVE captor st=0x1e1 f=42 | victim st=0x178 off=-39.46
///     NATIVE captor st=0x1e1 f=63 | victim st=0x179 off=-44.50
///
/// Twenty and twenty-one captor animation frames, with the victim moving five units in all of
/// them: the stretch and the hold. This is the "missing pieces of animation for the bounce against
/// the rope" from the playtest, and holding them for one frame is why "the timing needed to get the
/// ideal lariat is way too fast".
const ROPE_HOLD_FRAMES: i32 = 20;

/// THE TWO LEGS OF THE FLIGHT, TIMED BY THE GAME'S OWN FRAME COUNTS INSTEAD OF BY A DISTANCE.
///
/// This replaces a watcher that put the victim on the ropes the frame their captor-relative x
/// crossed `special_s_lariat_offset_x1` (-24). The native measurement says that is the wrong
/// mechanism and the wrong place:
///
///     f1   victim 0x176 CATCHED      off=+14.41   rope flags 00
///     f36  victim 0x177 THROWN       off=-7.09    rope flags 01   <- the ACMD's frame-37 flag
///     f44  victim 0x178 ATTACH_ROPE  off=-41.55   rope flags 01
///     f64  victim 0x179 RETURN       off=-46.59   rope flags 01
///     f73  follow-up                 off=+3.09
///
/// The victim is already BEHIND him at -7.09 when the throw fires -- the swing happens during
/// CATCHED -- and the rope catches them at -41.55, seventeen units past the -24 line. So -24 was
/// never the rope; it is a tripwire the victim crosses on the way out and again on the way back,
/// which is what the three area params are for and why they are all `node = top` with
/// `x1 == x2`.
///
/// THE LEG LENGTHS ARE PARAMS, AND THEY MATCH THE MEASUREMENT EXACTLY:
///
///     special_s_through_target_motion_frame_fix        = 8   THROWN, measured f36 -> f44
///     special_s_through_target_return_motion_frame_fix = 8   RETURN, measured f64 -> ~f73
///
/// So the outbound leg ends on a frame count, not at a place, and the distance it covers is
/// whatever `special_s_through_target_speed` = 11.2 and the engine's braking produce -- which is
/// the game deciding it rather than this port choosing it.
///
/// AND THE AREA FLAGS ARE NEVER RAISED NATIVELY. `area L=0 Lend=0 F=0` on every frame of all
/// three whips, while Incineroar still reached LARIAT and SHOULDER. Whatever raises them for him
/// is the rope article's business. This port raises them from the geometry instead -- see the
/// block above -- which now works for the first time, because the victim finally travels far
/// enough to cross the three lines on the way back.
unsafe fn whip_flight(fighter: &mut L2CFighterCommon, entry: usize, off: f32) {
    let boma = fighter.module_accessor;
    let id = state::swing_thrown_fighter(entry);
    let Some(vboma) = crate::victim::boma(id) else {
        return;
    };
    let vst = StatusModule::status_kind(vboma);
    let thrown = *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN;
    let attached = *FIGHTER_STATUS_KIND_SWING_GAOGAEN_ATTACH_ROPE;
    if vst != thrown && vst != attached {
        state::set_flight_frames(entry, 0);
        return;
    }
    let n = state::flight_frames(entry) + 1;
    state::set_flight_frames(entry, n);

    if vst == thrown {
        // THEY REACH THE ROPE AT A PLACE, AND THE FRAME COUNT IS ONLY THE BACKSTOP.
        //
        // The per-frame trace of our own whip says the engine is already doing this correctly:
        //
        //   f38 off=-18.29  f40 -29.49  f42 -40.69  f44 -51.89   <- 11.2/frame, the throw
        //   f46 -53.49  f48 -55.09  f50 -56.69  f52 -58.29       <- 1.6/frame, _speed_over_rope
        //
        // The speed drops from `special_s_through_target_speed` to `_speed_over_rope` at f44,
        // which is the victim's own status noticing it has passed `SPECIAL_S_FLOAT_ROPE_X`. The
        // rope is THERE. Waiting for `_motion_frame_fix` = 8 frames then let them creep another
        // seventeen units past it before attaching -- native ATTACH_ROPE begins at off=-41.55 and
        // ours was beginning at -58.29. That is "alolan whip throw distance still varies -- native
        // incineroar always throws 5 tiles, modified pikachu sometimes throws farther": the creep
        // is 1.6 a frame off a captor who is himself still sliding, so the overshoot is whatever
        // those two happen to add up to.
        //
        // So the trigger is the rope line we latched ourselves, compared in world x, which cannot
        // drift with the captor the way a captor-relative offset does. `_motion_frame_fix` stays
        // as the bound -- it is the game's own number for how long this leg may last, and without
        // it a victim who somehow never reaches the line would stay in THROWN forever.
        // ATTACH AT THE ROPE LINE. THE ENGINE WILL NOT SLOW THEM, SO WAITING COSTS A WHOLE STEP.
        //
        // The previous round waited until the victim had passed the line PLUS the give, on the
        // theory that `SPECIAL_S_FLOAT_ROPE_X` makes the engine drop them from `_speed` to
        // `_speed_over_rope` and that slow leg is the stretch. pt23 measured it and it does not:
        //
        //     f38 off=-18.29   f40 -29.49   f42 -40.69   f44 -51.89   vst=0x177
        //     f46..f64         -51.89 for every one of the twenty hold frames   vst=0x178
        //
        // Five full 11.20 steps where native takes four, and then dead still. Both hooks are
        // being read -- `rope_x` and `GENERATED_ROPE` are in the param log -- so the engine has
        // the number and does not act on it in time. At 11.20 a frame there is no landing
        // anywhere near the give: the step that crosses the line overshoots it by 11.20, which is
        // the whole of "still sometimes goes further than 5 tiles".
        //
        // Native's THROWN ends AT the line, off -40.69, and ours reaches exactly that on the
        // fourth step. So that is where this attaches now, and the give is paid out below.
        // TO THE NEAREST STEP, BECAUSE THE FLIGHT IS QUANTISED AND `<= 0.0` LOSES BY A HAIR.
        //
        // pt24 attached at off -51.89 on all 50 whips even though the line was right:
        //
        //     reached the ropes after 4f at off=-51.89 (rope_x=-51.58 their_x=-62.78)
        //
        // `their_x` is one full `_speed` step past `rope_x`, so the frame before it the victim
        // was at -51.58 -- rope_x to every digit printed. `(pos - rope_x) * lr <= 0.0` is an
        // exact-equality test between two floats reached by different arithmetic (the engine
        // integrating `start + 3 * 11.2`, and `captor_x + ROPE_OFFSET_X` latched at the throw),
        // and it came out a hair positive every single time. Consistently, because the same
        // arithmetic produces the same residue.
        //
        // The victim moves in whole `_speed` steps, so "has reached the line" cannot be resolved
        // finer than one step anyway: the honest test is which step lands NEAREST the line, and
        // half a step is the midpoint between the two candidates -- 0.0 away versus 11.2 away.
        // No tolerance constant, just the game's own speed.
        let lr = PostureModule::lr(boma);
        let speed = WorkModule::get_param_float(
            boma,
            hash40("param_special_s"),
            hash40("special_s_through_target_speed"),
        );
        let reached =
            (PostureModule::pos_x(vboma) - state::rope_x(entry)) * lr <= speed * 0.5;
        let bound = WorkModule::get_param_float(
            boma,
            hash40("param_special_s"),
            hash40("special_s_through_target_motion_frame_fix"),
        ) as i32;
        if reached || n >= bound.max(1) {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{entry} {id:#x} reached the ropes after {n}f at off={off:.2} \
                 (rope_x={:.2} their_x={:.2} by_place={reached} bound={bound}) -- attaching",
                state::rope_x(entry),
                PostureModule::pos_x(vboma)
            ));
            state::set_rope_spent(entry, 0.0);
            rope_carry_begin(boma, vboma, entry);
            state::set_flight_frames(entry, 0);
            // The captor's animation frame at the moment of attaching, so the hold can be counted
            // in the same units it was measured in. See `ROPE_HOLD_FRAMES`.
            state::set_rope_hold_from(entry, MotionModule::frame(boma) as i32);
            crate::victim::request_status(vboma, attached, "whip rope caught them");
            rope_bend(boma);
        }
        return;
    }

    // COUNTED IN THE CAPTOR'S ANIMATION FRAMES, WHICH IS THE UNIT IT WAS MEASURED IN.
    //
    // The native hold is captor animation frame 44 to 64. `game_specialsthrow` sets
    // `FT_MOTION_RATE(0.5)` from animation frame 20, so twenty ANIMATION frames there are forty
    // GAME frames -- and this counter was counting game frames, holding for half as long in
    // animation terms while the playtest read the whole bounce as too long anyway. Counting the
    // same thing the measurement counted removes the ambiguity entirely: if twenty animation
    // frames is wrong, the number is wrong, rather than the unit.
    // THE FALLBACK WHEN NO ROPE CARRIES THEM (`rope_carry` does, as natively, whenever the rope
    // article is up): PAY OUT THE ROPE'S GIVE, ONE `_speed_over_rope` PER FRAME.
    //
    // Native ATTACH_ROPE does not hold the victim still: it slides them the last 7.84 out and
    // then settles, and the shape is identical across all 58 traced whips --
    //
    //     0x178  -41.55  -48.15  -48.32  -48.49  -48.63 ... -49.39
    //
    // -- a fast part that is four frames of `special_s_through_target_speed_over_rope` (1.6) and
    // a spring tail of 1.24. What drags them is the ROPE ARTICLE, which ADR 0004 does not ship,
    // so pt23 shows our victim frozen at one `off` for all twenty frames instead.
    //
    // THE MOVE IS FORCED INTO THIS STATUS BY THIS FILE, so driving it from this file is the same
    // ownership the rest of the whip already has -- `take_captive` calls `CaptureModule::capture`
    // by hand for exactly the same reason. The speed is the game's; only the total is measured,
    // and it stops dead once the measured give is spent rather than creeping the way the
    // pre-place version did.
    let carried = rope_carry(boma, vboma, entry);
    let spent = state::rope_spent(entry);
    if !carried && spent < ROPE_STRETCH_X {
        let over_rope = WorkModule::get_param_float(
            boma,
            hash40("param_special_s"),
            hash40("special_s_through_target_speed_over_rope"),
        );
        if over_rope > 0.0 {
            let step = over_rope.min(ROPE_STRETCH_X - spent);
            let lr = PostureModule::lr(boma);
            let p = Vector3f {
                x: PostureModule::pos_x(vboma) - step * lr,
                y: PostureModule::pos_y(vboma),
                z: 0.0,
            };
            PostureModule::set_pos(vboma, &p);
            state::set_rope_spent(entry, spent + step);
        }
    }

    let held = MotionModule::frame(boma) as i32 - state::rope_hold_from(entry);
    if held >= ROPE_HOLD_FRAMES {
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} rope releases {id:#x} after {held} animation frame(s) \
             ({n} game frames) at off={off:.2} -- rebounding; {}",
            rope_cue(boma)
        ));
        state::set_flight_frames(entry, 0);
        crate::victim::request_status(
            vboma,
            *FIGHTER_STATUS_KIND_SWING_GAOGAEN_RETURN,
            "whip rope rebound",
        );
        // The same frame the rope's bend sends its owner 0x25c84e475a, which is what opens the
        // lariat areas natively (areas.rs).
        areas::place(boma);
    }
}
