// DK's cargo carry as REAL STATUSES, which is how he does it.
//
// WHY THIS REPLACES THE MOTION-SWAP CARRY IN ../cargo.
//
// The previous design kept Pikachu in his own WAIT / WALK / TURN and only overrode the motion to
// DK's `shoulder_*` pose, so that his locomotion, speeds and jump would be inherited for free.
// Tracing the real Donkey Kong killed that idea: he is never in WAIT or WALK while carrying.
//
//     CATCH_PULL(0x3a) -> 0x1EA on throw_f
//     0x1EA -> 0x1EB   on frame 15 of throw_f
//     0x1EB <-> 0x1EC  shoulder_wait / shoulder_walk_middle
//     0x1EB <-> 0x1ED  shoulder_wait / shoulder_turn
//
// and every one of the reported symptoms falls out of the difference:
//
//   "as soon as pikachu starts moving the carry animation ends" -- WALK re-picks its own motion
//   every frame, so it overwrote the pose immediately.
//
//   "he moves with unbounded speed" -- WALK runs on CONTROL kinetic energy, which kept
//   accelerating while the shoulder animation ALSO carried root motion. DK's SHOULDER_WALK is
//   FIGHTER_KINETIC_TYPE_MOTION_LOOP: the animation moves him and there is no control energy to
//   run away with.
//
//   "none of the throws actually work" -- the cargo throw ACMDs use
//   ATTACK_ABS(FIGHTER_ATTACK_ABSOLUTE_KIND_THROW), which reads
//   FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT. Only a throw STATUS fills that in, so changing
//   motion to `throw_f_f` played an animation and nothing else.
//
//   "mario gets stuck to pikachu's feet" -- nothing was positioning the victim at all.
//
// EVERY init_settings BELOW IS DK'S, read out of his decompiled `pre` handlers in
// vendor/ssbu-status/.../lua2cpp_donkey.nro/donkey/donkey/status/Shoulder*/pre.c.
//
// THE VICTIM IS DRIVEN BY HAND, not by SHOULDERED_DONKEY. Round 3 established that requesting
// those statuses is the leading suspect for the freeze -- their code runs on the victim and is
// written for a carrier that is Donkey Kong. So their position is set directly from Pikachu's
// shoulder joint each frame, which is what the whip module already does for its own victim and
// has never crashed. What is lost is their pose: they hang upright rather than sitting.
use super::status::*;
use {
    smash::{
        lua2cpp::*,
        phx::*,
        app::{sv_animcmd::*, lua_bind::*, *},
        lib::{lua_const::*, L2CValue, L2CAgent},
        hash40
    },
    smash_script::*,
    smashline::{*, Priority::*}
};

/// The lift ends on DK's own flag, FIGHTER_DONKEY_STATUS_SHOULDER_START_FLAG_SHOULDER_WAIT, which
/// `game_throwf` raises on frame 16 -- not on a frame count kept here. See `shoulder_start_loop`.

/// Stick deflection needed to walk or to turn, from `common/walk_stick_x` and
/// `common/turn_stick_x` -- the same commons DK's ShoulderWait reads.
const WALK_STICK_X: &str = "walk_stick_x";
const TURN_STICK_X: &str = "turn_stick_x";
/// `common/turn_frame`, the countdown ShoulderTurn_main writes into
/// FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME so the engine knows when to flip him.
const TURN_FRAME: &str = "turn_frame";

/// The carried fighter's battle object id, per entry.
///
/// THE ID FORMAT IS MEASURED, NOT GUESSED. Three features were blocked on turning an entry id
/// into a battle object id, and rather than guess, the telemetry logged what the engine itself
/// hands back during Pikachu's ordinary grab. The answer: `captured object id = 0x10000` while we
/// were entry 0 and the victim was entry 1. So a fighter's object id is `entry << 16`, not the
/// `0x5000000n` the invalid sentinel suggested. Kept here as the id directly, since that is what
/// `sv_battle_object` wants.
// `crate::victim::NOBODY`, not `0`: player one's battle object id IS zero, so a zero here
// resolves to a real fighter. See the note on `crate::victim::HELD_ID`.
static mut VICTIM: [u32; 8] = [crate::victim::NOBODY; 8];
static mut CARRY_FRAMES: [i32; 8] = [0; 8];

unsafe fn entry_of(boma: *mut BattleObjectModuleAccessor) -> usize {
    let e = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize;
    if e >= 8 { 0 } else { e }
}

/// VALIDATED, because a pointer that is not an accessor is the worst crash this project has had.
///
/// The old version accepted anything that was not the invalid sentinel and not `is_null`. That
/// leaves a stale id -- `CatchModule::capture_object_id` read a frame too late -- resolving to a
/// pointer the engine will happily make a virtual call through, and an Instruction Abort at a
/// garbage address names no function and no line. `crate::victim::boma` additionally requires the
/// accessor to agree about its own `battle_object_id`, which a stale or recycled pointer will not.
unsafe fn victim_boma(entry: usize) -> *mut BattleObjectModuleAccessor {
    crate::victim::boma(VICTIM[entry]).unwrap_or(std::ptr::null_mut())
}

/// Put the carried fighter on Pikachu's shoulder, every frame.
///
/// Reads the joint position rather than offsetting from the fighter's origin, so the victim rides
/// the animation instead of floating at a fixed height -- which is the difference between being
/// carried and being attached to a point in space.
unsafe fn hold_victim(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    let vboma = victim_boma(entry);
    if vboma.is_null() {
        return;
    }
    // WHAT THE ENGINE IS DOING TO THEM, one line per change. The carry ends on THEIR side --
    // `CaptureWaitCommon` escapes when `ControlModule::get_clatter_time` reaches zero -- so the
    // clatter is the measurement that separates "never started" from "ran out". See
    // src/victim.rs.
    crate::victim::trace(entry, vboma, "cargo");
    // ONE CRUMB PER CARRY, NOT PER FRAME. The cargo crash is an Instruction Abort with no
    // symbol, so the only way to know whether control reached this function at all is for the
    // log to say so -- but a line every frame at 60fps would bury everything else. So it is
    // written on the first frame of each carry, which is also the frame the crash happens on.
    if CARRY_FRAMES[entry] <= 1 {
        crate::telemetry::sink::crumb(format!(
            "[rat] SHOULDER p{entry} hold_victim: victim {:#x} validated, about to read joint \
             'shoulderl' and write their posture",
            VICTIM[entry]
        ));
    }
    // IF THE ENGINE IS STILL HOLDING THEM, DO NOTHING. THIS IS THE SAFEST VERSION OF THIS
    // FUNCTION AND ALSO THE MOST FAITHFUL ONE.
    //
    // The cargo grab is an ordinary capture that was re-caught rather than released -- DK's
    // game_throwf uses ATTACK_ABS(FIGHTER_ATTACK_ABSOLUTE_KIND_CATCH). So while the capture link
    // survives, the engine is already placing the victim every frame: `status_CapturePulled` in
    // lua2cpp_common.nro calls `CaptureModule::update_node_pos`, `motion` and `motion_lw` and
    // nothing else -- no LinkModule parent reads, nothing fighter-specific, and Pikachu has the
    // `Throw` bone it positions against.
    //
    // Writing their posture on top of that is two writers fighting over one transform, and it is
    // the only cross-object write in the whole carry -- which makes it the leading candidate for
    // an Instruction Abort with no symbol. So it is now the FALLBACK, taken only once the engine
    // has let go, and the log says which of the two is driving.
    if CaptureModule::is_capture(vboma)
        && CaptureModule::catch_object_id(vboma) as u32 == (*boma).battle_object_id
    {
        if CARRY_FRAMES[entry] <= 1 {
            crate::telemetry::sink::crumb(format!(
                "[rat] SHOULDER p{entry} victim {:#x} is still in the engine's capture and \
                 naming us as master -- leaving their position to CaptureModule",
                VICTIM[entry]
            ));
        }
        return;
    }

    // NO HAND-WRITTEN FALLBACK ANY MORE. If the engine is not holding them, THE CARRY IS OVER.
    //
    // This used to read Pikachu's `shoulderl` joint and write the victim's posture, with a further
    // fallback to the fighter's own position plus 8 when the joint returned the origin. Both are
    // now removed, and the reason is that the fallback was the bug rather than the safety net:
    // once the victim mashed out, the port kept positioning a fighter who had escaped, which is
    // the reported "after some time mario still gets stuck to pikachu's feet".
    //
    // The fallback was written when the port never established a capture, so the engine genuinely
    // was not placing anybody and hand-placement was all there was. That changed: `enter_carry`
    // now records the capture and links both ends, and the playtest log confirms the engine takes
    // over -- "leaving their position to CaptureModule" on every frame of a working carry.
    //
    // So there are exactly two states, and neither of them wants this code. Held: the engine
    // places them, the early return above fires. Not held: `still_held` has gone false and the
    // carry ends. Writing a captured fighter's transform from two places was also the leading
    // suspect for the cargo Instruction Abort, and this removes the only cross-object write in the
    // whole carry.
    let _ = vboma;
    crate::telemetry::sink::crumb(format!(
        "[rat] SHOULDER p{entry} victim {:#x} is NOT in our capture -- not positioning them; \
         still_held will end the carry",
        VICTIM[entry]
    ));
}

/// True while the victim is still ours to carry.
///
/// THE CAPTURE LINK COMES FIRST, AND THE STATUS LIST IS THE FALLBACK. Keying this on the victim's
/// status alone was fragile in a way that shows up as "the carry does nothing": the engine's own
/// THROW ends when our SHOULDER_START takes over, so the victim leaves THROWN within a frame or
/// two and every status in the list stops matching. `CaptureModule::catch_object_id` naming us is
/// the durable fact, and it is the same question `hold_victim` asks.
/// The victim mashed out, so the next `carry_change` goes to CATCH_CUT whatever its caller asked.
///
/// DK's answer to a mash-out (2026-10-20, DK donor audit): the carried fighter's own
/// SHOULDERED_DONKEY substatus sends 0x21ba53a92c to its parent when its clatter runs out, and his
/// slot 46 (main 0x993ee0) answers `change_status_request(CATCH_CUT, false)` -- from any carry
/// status, ground or air. The port's carry ended in WAIT or FALL instead, which drops the
/// catch-cut pose and timing. The port detects the mash-out itself (below), since its victim is not
/// in SHOULDERED_DONKEY, and every carry loop's "victim lost" transition goes through
/// `carry_change`, which reads this.
static mut MASHED_OUT: [bool; 8] = [false; 8];

unsafe fn still_held(boma: *mut BattleObjectModuleAccessor, entry: usize) -> bool {
    // OURS TO ANSWER. "The opponent falls off Pikachu's shoulder after a second" is this
    // function, and the reason is the same one that cancelled the whip's rope throw: it was
    // asking the ENGINE whether we were still holding someone.
    //
    // The cargo grab is an ordinary capture that DK's game_throwf re-catches rather than
    // releases -- but the engine's own THROW status ends the moment SHOULDER_START takes over,
    // and with it the capture link and every CAPTURE_* status. So every test here went false
    // within a frame or two of the carry starting, and the carry dropped the victim.
    //
    // `crate::victim::held` is the fact, with a 170-frame ceiling so it cannot become a stuck
    // grab. The engine's link is still accepted where it exists -- `hold_victim` leans on it to
    // do the positioning for us -- but its absence proves nothing.
    let _ = boma;
    if crate::victim::held(entry).is_none() {
        return false;
    }
    // THE CLATTER RUNNING OUT IS THE ENGINE'S OWN END-OF-CARRY, AND MISSING IT IS WHY THE VICTIM
    // ENDED UP AT PIKACHU'S FEET AFTER A WHILE.
    //
    // `src/victim.rs` has quoted this condition since round four without anything acting on it:
    //
    //     CaptureWaitCommon:  if ControlModule::get_clatter_time(boma) <= 0.0 -> escape
    //
    // and the last playtest shows it happening, twice, on the carried fighter:
    //
    //     VICTIM p0 cargo: status=0xc6 captured=true clatter=102.0
    //     VICTIM p0 cargo: status=0xc6 captured=true clatter=0.0      <- mashed out
    //     VICTIM p0 cargo: status=0xc5 captured=true clatter=86.0     <- and re-entered
    //
    // Clatter reaching zero is Mario escaping, which is correct and is the whole point of mashing.
    // The port did not notice, kept believing it held him, and `hold_victim` fell through to
    // hand-writing his posture -- which is the reported "after some time mario still gets stuck to
    // pikachu's feet". The 170-frame ceiling then fired as a backstop and logged
    // "hold ceiling reached -- something never let go", which was the symptom, not the cause.
    //
    // The comment above says the engine's link "absence proves nothing", and that WAS true when
    // the port never established a capture. It does now -- the same log line says
    // `captured=true` -- so the engine's answer is load-bearing again and this is the question it
    // answers.
    if let Some(vboma) = crate::victim::boma(VICTIM[entry]) {
        if ControlModule::get_clatter_time(vboma, 0) <= 0.0 {
            crate::telemetry::sink::diag(format!(
                "[rat] SHOULDER p{entry} victim {:#x} mashed out (clatter 0) -- ending the carry, \
                 which is what CaptureWaitCommon does",
                VICTIM[entry]
            ));
            // RELEASED HERE, NOT LEFT TO THE CEILING. Returning false ends the carry and
            // `shoulder_exit` cuts the catch, but nothing dropped the hold -- so `HELD_ID` stayed
            // set and `tick_hold`'s ceiling was what finally let go, seconds later. That is the
            // reported "t-posing stuck behavior... becomes dislodged after a few seconds": the
            // few seconds are the ceiling. `release` requests CAPTURE_CUT on them, which is how
            // the engine pops an escapee out of an ordinary grab.
            crate::victim::release(entry, "victim mashed out of the carry");
            MASHED_OUT[entry] = true;
            return false;
        }
    }
    true
}

/// Common `pre` for the grounded carry states. DK uses the same shape for all of them and varies
/// only the kinetic type and the ground correction.
/// The carry status settings, which are Donkey Kong's down to the last argument.
///
/// `FS_SUCCEEDS_KEEP_ATTACK_ABSOLUTE` IS THE ONE THAT WAS MISSING, and all eleven of his carry
/// statuses pass it -- ShoulderStart, Wait, Walk, Turn, Fall, Landing, Pass and the four jumps.
/// This port passed 0.
///
/// The measurement says what that costs. `crate::victim::trace` logged the carried fighter as
/// `status=0x44 clatter=65.0` on the first frame of the carry and `status=0xe` two lines later:
/// 0x44 is FIGHTER_STATUS_KIND_CAPTURE_CUT and 0xe is FIGHTER_STATUS_KIND_FALL. The victim was
/// ALREADY CUT LOOSE before the carry loop ran once, and the clatter counting 65 -> 31 -> 0 is the
/// tail of an escape that had already been decided. Every playtest report of the victim "falling
/// off his shoulder" was describing a fighter who was never held.
///
/// The attack-absolute data is the throw relationship -- it is what
/// FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT is read against -- and entering a status without
/// this flag discards it, so the engine has no reason to keep the capture alive.
/// EVERY ARGUMENT IS NOW PER-STATUS, BECAUSE DK'S ARE.
///
/// This helper used to hardcode four of them and it was wrong on three counts, each measurable:
///
///   * `SITUATION_KIND_NONE` for all ten. DK names the real situation in every one --
///     GROUND for Start/Wait/Walk/Turn/Landing/JumpSquat, AIR for Fall/Jump/Pass. `init_settings`
///     uses it to decide whether the status is entered as a grounded or airborne one, which is
///     what tells the engine's ground correction and the fall machinery what they are looking at.
///   * `NONE_FLAG/_INT/_FLOAT` for all ten. ShoulderFall passes the three `FALL` keep flags,
///     because it is a fall and wants the fall work preserved.
///   * `set_fighter_status_data`'s 7th argument always 0. ShoulderWalk passes
///     `FIGHTER_STATUS_ATTR_SCALE_KINETIC_ENERGY` -- and ShoulderWalk is the one status in the
///     carry whose kinetic type is MOTION_LOOP, i.e. the one where the animation's own
///     displacement is the movement. That attribute is how the engine scales it. Without it the
///     walk had nothing to scale and nothing to move, which is half of "cargo throw can only move
///     the opposite direction that the initial grab happened in".
///
/// Argument names follow skyline-smash's own (`arg2`, `grab_invun`, `arg6`, `arg8`), because
/// guessing at better ones would be inventing meaning the binding does not have.
#[allow(clippy::too_many_arguments)]
unsafe fn shoulder_pre(
    fighter: &mut L2CFighterCommon,
    situation: i32,
    kinetic: i32,
    ground_correct: i32,
    keep: (i32, i32, i32),
    arg2: bool,
    arg6: bool,
    arg8: u32,
) -> L2CValue {
    StatusModule::init_settings(
        fighter.module_accessor,
        smash::app::SituationKind(situation),
        kinetic,
        ground_correct as u32,
        smash::app::GroundCliffCheckKind(*GROUND_CLIFF_CHECK_KIND_NONE),
        true,
        keep.0,
        keep.1,
        keep.2,
        *FS_SUCCEEDS_KEEP_ATTACK_ABSOLUTE,
    );
    FighterStatusModuleImpl::set_fighter_status_data(
        fighter.module_accessor,
        arg2,
        *FIGHTER_TREADED_KIND_NO_REAC,
        false,
        false,
        arg6,
        0,
        arg8,
        0,
        0,
    );
    0.into()
}

/// `FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_*`, the triple eight of the ten carry statuses pass.
unsafe fn keep_none() -> (i32, i32, i32) {
    (
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_FLAG,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_INT,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_NONE_FLOAT,
    )
}

// ---- SHOULDER_START : the lift, out of throw_f ----------------------------------------------

unsafe extern "C" fn shoulder_start_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(fighter, *SITUATION_KIND_GROUND, *FIGHTER_KINETIC_TYPE_MOTION, *GROUND_CORRECT_KIND_GROUND_OTTOTTO, keep_none(), true, false, 0)
}

unsafe extern "C" fn shoulder_start_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] = 0;
    // CRUMBED, because the cargo crash lands here and the report cannot say why. The Atmosphere
    // backtrace for it is `rat_of_doom + 0x9cf8` under smashline own line hook with no engine
    // frame between -- an Instruction Abort, so a branch to an address that is not code. That
    // rules in a bad function or object pointer and rules out a null field read, and it names
    // nothing else. These two lines bracket the status handoff so the log says which side of it
    // the game died on.
    crate::telemetry::sink::crumb(format!(
        "[rat] SHOULDER p{entry} START entered, victim={:#x}, about to shift to the carry loop",
        VICTIM[entry]
    ));
    crate::telemetry::probe::event(format!(
        "[rat] SHOULDER p{entry} START, victim={:#x}; {}",
        VICTIM[entry],
        crate::telemetry::probe::ctx(boma)
    ));
    // DK'S ShoulderStart_main, IN FULL: `change_motion(throw_f, 0.0, 1.0, false)`, then his stats
    // line, then the loop. The port used to assume Pikachu ARRIVED on `throw_f` -- true when the
    // carry was entered from THROW, false since `globalTable[0x45]` brings him straight from the
    // catch -- so every lift played the catch pose (34 of 34 logged lifts on `catch_pull` or
    // `catch_wait`) and `game_throwf`, `effect_throwf` and `sound_throwf` never ran: no lift
    // animation, no WHOLE_HIT invincibility, no lift effect or sound (found 2026-10-20 by the
    // DK donor audit).
    MotionModule::change_motion(boma, Hash40::new("throw_f"), 0.0, 1.0, false, 0.0, false, false);
    notify_event_msc_cmd!(
        fighter,
        Hash40::new_raw(0x20cbc92683),
        1,
        *FIGHTER_LOG_DATA_INT_ATTACK_NUM_KIND,
        *FIGHTER_LOG_ATTACK_KIND_ADDITIONS_ATTACK_01 - 1
    );
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_start_loop as *const () as _))
}

/// ON THE SHOULDER, NOT AT THE FEET -- the second attempt at `SHOULDERED_DONKEY`, one frame later
/// and with a precondition.
///
/// WHY IT CRASHED THE FIRST TIME, from the report rather than from a guess. Data Abort on
/// MainThread at `main + 0x484da4`:
///
///     plVar8 = *(long **)(lVar9 + lVar7 * 0x68 + 0x58);   // a LINK SLOT field
///     ...
///     uVar5 = (**(code **)(*plVar8 + 0x3c8))(plVar8);     // virtual call, plVar8 == null
///
/// `0x68` is the link-slot stride -- the same stride `LinkModule::link` indexes with at
/// main + 0x47f120 -- so `+0x58` is a field of the capture link slot, holding a resolved OBJECT
/// POINTER. And `Link` does not write it: it writes the parent at `+0x30` and the id at `+0x48`
/// and nothing else. The engine fills the cached pointer in itself as part of a real catch, and
/// the port forced the status on the SAME FRAME as the link, before it existed.
///
/// So this waits a frame and refuses unless the slot looks resolved: the node list must name our
/// victim, which means the engine has walked the link at least once. That is a positive
/// precondition rather than a delay in the hope it is enough.
///
/// WHY BOTHER, when `docs/the-recording.md` says the real victim plays `capture_wait`. Because
/// `CAPTURE_WAIT` positions them where an ORDINARY GRAB holds them, and the playtest says exactly
/// that: "moving while carrying mario causes him to get stuck to pikachu's feet". The recording is
/// right about the motion and says nothing about the node; the shoulder pose lives in
/// `SHOULDERED_DONKEY`, which is why the whole family exists.
unsafe fn shoulder_the_victim(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    if !SHOULDER_THE_VICTIM || CARRY_FRAMES[entry] != 2 {
        return;
    }
    let them = VICTIM[entry];
    let Some(vboma) = crate::victim::boma(them) else {
        return;
    };
    // The precondition: the engine has resolved the link far enough to name our victim through it.
    if LinkModule::get_node_object_id(boma, *LINK_NO_CAPTURE) as u32 != them {
        crate::telemetry::sink::diag(format!(
            "[rat] SHOULDER p{entry} NOT shouldering {them:#x}: the capture link's node does not \
             name them yet, so main+0x484da4's cached object pointer would still be null"
        ));
        return;
    }
    crate::telemetry::sink::diag(format!(
        "[rat] SHOULDER p{entry} shouldering {them:#x} on carry frame 2 (their st={:#x})",
        StatusModule::status_kind(vboma)
    ));
    crate::victim::request_status(
        vboma,
        *FIGHTER_STATUS_KIND_SHOULDERED_DONKEY_START,
        "cargo shoulder",
    );
}

/// OFF, BECAUSE THE ENGINE ALREADY DOES IT AND ASKING TWICE CRASHED.
///
/// The playtest that carried Mario twice and died on the third attempt ends on this function's own
/// line, and the line answers the whole question:
///
///     SHOULDER p0 shouldering 0x10000 on carry frame 2 (their st=0xc5)
///
/// `their st` is read BEFORE the request, and 0xc5 IS
/// `FIGHTER_STATUS_KIND_SHOULDERED_DONKEY_START`. The victim was already in it. The engine moves
/// them there itself in response to the `hash40("shoulder")` event `enter_carry` sends to
/// LINK_NO_CAPTURE -- which is exactly the native path, and exactly what `docs/the-recording.md`
/// shows Donkey Kong doing with that event.
///
/// So the port's job was only ever to send the event, and it already did. Forcing a status the
/// fighter is already in re-runs its entry, and the engine's path for a re-entry is what faulted.
/// The two carries that worked are the evidence that the native path is sufficient on its own.
///
/// Kept rather than deleted because the reasoning above is only legible next to the code it
/// rejects, and because the earlier crash analysis (the link slot's `+0x58` cached pointer at
/// main + 0x484da4) is still the right reading of THAT crash -- the frame-2 delay and the node
/// precondition are what let the first two carries succeed at all.
const SHOULDER_THE_VICTIM: bool = false;

unsafe extern "C" fn shoulder_start_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    // THE SECOND HALF OF THE CARGO CRASH BRACKET. shoulder_start_main writes a crumb saying it is
    // about to shift into this loop; this one says the loop was reached. If the log ends on the
    // first crumb and never shows the second, the game died inside sub_shift_status_main -- which
    // is what the Instruction Abort backtrace suggests and what no symbol in it can confirm.
    if CARRY_FRAMES[entry] == 1 {
        crate::telemetry::sink::crumb(format!(
            "[rat] SHOULDER p{entry} START loop reached, frame 1"
        ));
    }
    shoulder_the_victim(boma, entry);
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    // DK'S ShoulderStart_main_loop (donkey 0x7100024aa0, from the disassembly -- the decompile
    // drops the branch that skips his interrupts when both common checks say no):
    //
    //   in the cancel window (throw_f's cancel_frame, 16):
    //       unless sub_wait_ground_check_common(false) and sub_air_check_fall_common() are both
    //       false: his throw check, then his jump check, then TURN on a turn command and WALK on a
    //       walk or dash command, on the ground
    //   then FLAG_SHOULDER_WAIT (game_throwf, frame 16): SHOULDER_WAIT on the ground, SHOULDER_FALL
    //   in the air
    if CancelModule::is_enable_cancel(boma) {
        let ground = fighter.sub_wait_ground_check_common(false.into()).get_bool();
        let any = ground || fighter.sub_air_check_fall_common().get_bool();
        if any {
            if carry_interrupts(fighter, entry) {
                return 1.into();
            }
            let cat1 = fighter.global_table[0x20].get_i32();
            let on_ground = fighter.global_table[0x16] == *SITUATION_KIND_GROUND;
            if cat1 & (*FIGHTER_PAD_CMD_CAT1_FLAG_TURN_DASH | *FIGHTER_PAD_CMD_CAT1_FLAG_TURN) != 0 && on_ground {
                return carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_TURN, "SHOULDER_TURN");
            }
            if cat1 & (*FIGHTER_PAD_CMD_CAT1_FLAG_DASH | *FIGHTER_PAD_CMD_CAT1_FLAG_WALK) != 0 && on_ground {
                return carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_WALK, "SHOULDER_WALK");
            }
        }
    }
    if WorkModule::is_flag(boma, *FIGHTER_DONKEY_STATUS_SHOULDER_START_FLAG_SHOULDER_WAIT) {
        if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
            return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_WAIT, "SHOULDER_WAIT");
        }
        if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
            return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
        }
    }
    0.into()
}

// ---- SHOULDER_WAIT : the hold, and the decision point ----------------------------------------

unsafe extern "C" fn shoulder_wait_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(fighter, *SITUATION_KIND_GROUND, *FIGHTER_KINETIC_TYPE_MOTION, *GROUND_CORRECT_KIND_GROUND_OTTOTTO, keep_none(), true, false, 0)
}

unsafe extern "C" fn shoulder_wait_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    crate::telemetry::sink::crumb(format!(
        "[rat] SHOULDER p{} WAIT entered, about to change motion to shoulder_wait",
        entry_of(boma)
    ));
    // Not straight out of the lift: DK lets `throw_f` play out into the wait, and the wait loop
    // changes to `shoulder_wait` when it ends (ShoulderWait_main tests globalTable[0xa]).
    if fighter.global_table[0xa].get_i32() != RAT_STATUS_KIND_SHOULDER_START {
        MotionModule::change_motion(boma, Hash40::new("shoulder_wait"), 0.0, 1.0, false, 0.0, false, false);
    }
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_wait_loop as *const () as _))
}


/// The carry probe (every carry frame) and CATCHDEST (once per grab). OFF -- both questions are
/// answered (2026-10-18): the throw command needed every ground-attack cat1 flag, and the back throw
/// was dropped because a 24-byte struct write zeroed globalTable[0x46] (see `set_table_slot`). Turn
/// back on for any future cargo or grab work.
const CARRY_PROBE: bool = false;

unsafe fn requested_throw(fighter: &mut L2CFighterCommon) -> Option<i32> {
    let boma = fighter.module_accessor;

    // THE FIRST THING DK'S HELPER DOES, AND THIS PORT ONLY DESCRIBED IT. The comment above has
    // listed `ControlModule::get_clatter_time` on the victim, "`<= 0` returns early with no
    // throw", since the helper was first read -- and nothing implemented it. Straight from
    // donkey 0x7100022520, the first eight calls of the function:
    //
    //     LinkModule::get_node_object_id(boma, LINK_NO_CAPTURE)
    //     sv_battle_object::module_accessor(that)
    //     ControlModule::get_clatter_time(that, 0)
    //     operator<=(0.0)      -> return false
    //
    // A victim whose mash timer has hit zero is a victim who is leaving, and throwing them on the
    // frame they escape is a throw with nobody in it. The node id is read off the LINK rather
    // than off our own bookkeeping, which is DK's source of truth too.
    let them = LinkModule::get_node_object_id(boma, *LINK_NO_CAPTURE) as u32;
    if let Some(vboma) = crate::victim::boma(them) {
        if ControlModule::get_clatter_time(vboma, 0) <= 0.0 {
            return None;
        }
    }

    // THE BUTTON IS THE TRIGGER. THE STICK ONLY CHOOSES THE DIRECTION.
    //
    // This had it the other way round: a cat2 throw flag on its own committed a throw. Those
    // flags fire on a STICK FLICK -- that is what a "throw command" is in the input system -- so
    // walking while carrying threw the victim. Playtest: "modified pikachu cannot move while
    // cargo throwing without actually throwing", and the previous log agrees, showing
    // SHOULDER_WAIT lasting six frames before a THROW_F_LW.
    //
    // That contradicted the actual move and it also contradicted DK's own helper, which I had
    // read too loosely. `FUN_7100022520` computes FOUR cat2 masks and ONE cat1 mask and combines
    // them -- five constants OR'd into the cat1 mask, then an `operator&` against
    // globalTable[0x20]. A single `and` against cat1 in the decision means the BUTTON is
    // mandatory; the four cat2 tests are how the direction is picked once it is pressed. The
    // cat1 mask being five flags wide is consistent with "any attack input".
    //
    // So: no press, no throw. Then the direction comes from the cat2 command flags if the input
    // system resolved one, and from the raw stick otherwise -- the command flags are better
    // because they account for smash-stick deflection, buffering and per-controller deadzones,
    // and the raw read is the fallback for an attack pressed with the stick already held.
    // `IsThrowStick()` RETURNS A TABLE, NOT A BOOL, AND THAT IS THE WHOLE OF "CARGO DOWN AND UP
    // THROW RESULT IN FORWARD THROW WITH THE LEFT STICK BUT WORK FINE WITH THE C-STICK".
    //
    // DK's helper, disassembled to the branch (donkey 0x7100022744 onward):
    //
    //     btn = globalTable[0x20] & (CAT1_SPECIAL_N | _SPECIAL_S | _SPECIAL_HI | _SPECIAL_LW
    //                                | _ATTACK_N)
    //     stick = self:IsThrowStick()
    //     if btn and (globalTable[0x21] & CAT2_THROW_F  or stick["f"])  -> THROW_F_F,  true
    //     if btn and (globalTable[0x21] & CAT2_THROW_B  or stick["b"])  -> THROW_F_B,  true
    //     if btn and (globalTable[0x21] & CAT2_THROW_HI or stick["hi"]) -> THROW_F_HI, true
    //     if btn and (globalTable[0x21] & CAT2_THROW_LW or stick["lw"]) -> THROW_F_LW, true
    //
    // The four `operator[](phx::Hash40)` calls resolve to `f`, `b`, `hi` and `lw` -- four fields of
    // a table the engine fills in from its own throw-stick logic. This port read the return value
    // as `IsThrowStick().get_bool()` and then invented +/-0.5 stick thresholds beside it, then
    // deleted those and defaulted to forward, which is why the C-stick still worked and the left
    // stick did not: the C-stick raises a cat2 THROW command flag, and the left stick with an
    // attack press raises none -- its direction is ONLY in that table.
    //
    // THE BUTTON IS THE CAT1 COMMAND MASK, which is also DK's and replaces a
    // `check_button_trigger` pair. The note that pair replaced is still true -- a cat2 flag alone
    // as the trigger threw the victim on the first carry frame and froze the game in round 2 --
    // but cat1 is not cat2: those five are ATTACK/SPECIAL *commands*, recognised once per input by
    // the input system, and they are what DK gates on. `MAX_SHIFTS_PER_FRAME` did not exist when
    // that freeze happened and now caps the whole class at eight changes a frame.
    // THE MASK NOW COVERS EVERY GROUND ATTACK COMMAND, and the five it had are why the C-stick did
    // nothing. `ATTACK_N` is 0x1 and was the only attack flag in it; a C-stick raises `ATTACK_S3`
    // (0x2) or `ATTACK_S4` (0x10) depending on the stick setting, and neither was there. So a
    // C-stick throw fell straight through this helper into the ordinary attack system -- which is
    // exactly what the playtest saw: "pikachu letting go of the opponent, 3% damage, and an ftilt
    // in the other direction". The f-tilt WAS the missing flag, announcing itself.
    //
    // All seven ground attack commands are in it now -- N, the three tilts, the three smashes --
    // because each is "the player pressed an attack while carrying", and the cat2 direction beside
    // it says which throw. The four specials stay from DK's own mask. Air attacks are deliberately
    // out: the carry has its own jump and fall statuses.
    let btn = fighter.global_table[0x20].get_i32()
        & (*FIGHTER_PAD_CMD_CAT1_FLAG_SPECIAL_N
            | *FIGHTER_PAD_CMD_CAT1_FLAG_SPECIAL_S
            | *FIGHTER_PAD_CMD_CAT1_FLAG_SPECIAL_HI
            | *FIGHTER_PAD_CMD_CAT1_FLAG_SPECIAL_LW
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_N
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_S3
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_HI3
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_LW3
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_S4
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_HI4
            | *FIGHTER_PAD_CMD_CAT1_FLAG_ATTACK_LW4);
    // THE READS AND THE PROBE BOTH MOVED ABOVE THE EARLY RETURN, 2026-10-17, AND THE FIRST
    // ATTEMPT AT THIS PROBE WAS USELESS BECAUSE THEY WERE BELOW IT. It was changed from "only
    // when a button is down" to "every carry frame" and still produced ONE line in a whole
    // session, because `if btn == 0 { return None }` sits above it and the frames worth seeing
    // -- a stick held with no button yet, which is the frame the turn fires on -- all take that
    // return. Widening the probe's own condition while leaving the function's was no change at
    // all.
    //
    // Reading cat2 and `IsThrowStick()` a few frames earlier than DK does costs two accessor
    // calls per carry frame and changes no decision: the loop below still runs only when `btn`
    // is non-zero, and both reads are pure.
    let cat2 = fighter.global_table[0x21].get_i32();
    let stick = fighter.IsThrowStick();
    // ON EVERY CARRY FRAME, NOT ONLY BUTTON FRAMES -- the first capture's blind spot.
    //
    // Gating this on `btn != 0` gave five lines for a whole session and none of them covered the
    // frames that actually decide the throw: the ones where the stick is held and no button is
    // down yet. The turn fires on one of those, and what it does to `lr` is the whole fault. Five
    // lines was enough to see the RESULT (`lr=-1 stick_x_lr=+1.000 f=true` on a throw the player
    // entered by holding BACK) and not enough to see it happen.
    //
    // A carry is a handful of seconds a few times a session, so one line per frame of it is a
    // smaller log than the jab probe writes. `turn_frame` and the two thresholds are printed with
    // it because they are the numbers the turn is decided against, and a param read back wrong has
    // already cost this file one round of work.
    if CARRY_PROBE { crate::telemetry::probe::event(format!(
        "[rat] SHOULDER carry-probe st={} f={:.0} cat1={:#x} btn={btn:#x} cat2={cat2:#x} lr={:+.0}          stick=({:+.3},{:+.3}) x_lr={:+.3} turn<={:.3} walk>={:.3} turn_frame={:.1}/{:.1}          TURN_FLAG={} f/b/hi/lw={}/{}/{}/{}",
        StatusModule::status_kind(boma),
        MotionModule::frame(boma),
        // RAW cat1, not the masked `btn`. The mask was the thing under suspicion, and printing
        // only what survives it is how a missing flag stayed invisible for three rounds.
        fighter.global_table[0x20].get_i32(),
        PostureModule::lr(boma),
        ControlModule::get_stick_x(boma),
        ControlModule::get_stick_y(boma),
        stick_x_lr(fighter),
        common_param_f(boma, TURN_STICK_X),
        common_param_f(boma, WALK_STICK_X),
        WorkModule::get_float(boma, *FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME),
        common_param_f(boma, TURN_FRAME),
        u8::from(WorkModule::is_flag(boma, *FIGHTER_STATUS_TURN_FLAG_TURN)),
        stick["f"].try_get_bool().unwrap_or(false),
        stick["b"].try_get_bool().unwrap_or(false),
        stick["hi"].try_get_bool().unwrap_or(false),
        stick["lw"].try_get_bool().unwrap_or(false),
    ));
    }
    // A cat2 THROW FLAG ALONE IS NOT ENOUGH, AND TRYING IT COST A CARRY. 2026-10-17.
    //
    // The reasoning was good and the conclusion was wrong. `btn` measured zero on 72 of 73 carry
    // frames while cat2 carried THROW_F and THROW_HI, so the engine plainly had an answer this
    // function was discarding -- and honouring cat2 on its own did make a throw come out. It also
    // made EVERY stick tilt a throw: "I can't carry the opponent with cargo throw - trying to move
    // the stick in either direction after picking the opponent up just triggers a throw instead of
    // movement."
    //
    // Which is what the cat1 press is FOR, and DK is right to require it. In an ordinary grab a
    // stick tilt IS a throw, so the input system raises a cat2 throw direction as soon as the
    // stick leaves neutral while holding someone. In a CARGO carry the same tilt is a walk. The
    // press is the only thing separating them.
    if btn == 0 {
        return None;
    }

    // THE PROBE THAT REPLACES A FOURTH GUESS AT THE BACK THROW.
    //
    // THREE FIXES HAVE NOW BEEN AIMED AT THIS DISPATCH and the move still does not come out, so
    // this prints the real input state at the real moment instead of another theory. What the last
    // measured carry actually said was THROW_F_F x5, SHOULDER_TURN x4, THROW_F_B x0 -- and the
    // crumb below, which fires on a press that resolves to no direction, x0. Those two facts
    // together already rule out "the direction test is wrong": a press always resolved to SOME
    // direction, and it was always forward.
    //
    // WHICH LEAVES THE TURN. `shoulder_wait_main` tests the stick AFTER this helper, so a throw
    // beats a turn in the same frame -- but only in the same frame. A back stick held for one frame
    // with no cat1 press yet takes SHOULDER_TURN, which flips `lr`, and `lr` is what makes a stick
    // direction "f" or "b": both `stick_x_lr` and the engine's own IsThrowStick table are
    // facing-relative. So the back input turns him, and the attack that arrives a frame later is a
    // FORWARD throw by the time it is read. That is a complete account of the telemetry, and it is
    // a theory until these numbers say so.
    //
    // Printed on any frame with a press OR a stick direction, which is rare enough to read and
    // narrow enough not to flood a carry. `lr` is the one that settles it: if it has already
    // flipped by the time ATTACK_N appears, the fix is in the turn's guard, not here.

    // DK tests them in this order: f, b, hi, lw.
    //
    // AND THE CHOSEN DIRECTION IS WRITTEN WHERE `throw_init` READS IT, which is the half this port
    // never closed. `throw_init` picks the victim's thrown animation off
    // `FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND` -- faithfully, because that is what DK
    // reads -- but on DK the writer is his CatchWait, and our carry reaches the throw statuses
    // straight from here without passing through it. So the work int was never written, every
    // cargo throw read 0, fell past the three `if`s, and gave the victim `thrown_f_donkey_lw`.
    //
    // Measured 2026-10-17: a back throw that dispatched CORRECTLY to RAT_THROW_F_B logged
    // "motion_kind=0x0 -> victim plays thrown_f_donkey_lw". The status was right and the throw
    // still looked wrong, which is what "back throw still doesn't work" was describing by then.
    //
    // Writing it here rather than teaching `throw_init` to read the status kind keeps DK's own
    // read intact and puts the write where the decision is made.
    for (mask, name, status, motion) in [
        (*FIGHTER_PAD_CMD_CAT2_FLAG_THROW_F, "f", RAT_STATUS_KIND_THROW_F_F, "throw_f_f"),
        (*FIGHTER_PAD_CMD_CAT2_FLAG_THROW_B, "b", RAT_STATUS_KIND_THROW_F_B, "throw_f_b"),
        (*FIGHTER_PAD_CMD_CAT2_FLAG_THROW_HI, "hi", RAT_STATUS_KIND_THROW_F_HI, "throw_f_hi"),
        (*FIGHTER_PAD_CMD_CAT2_FLAG_THROW_LW, "lw", RAT_STATUS_KIND_THROW_F_LW, "throw_f_lw"),
    ] {
        if cat2 & mask != 0 || stick[name].try_get_bool().unwrap_or(false) {
            WorkModule::set_int64(
                boma,
                Hash40::new(motion).hash,
                *FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND,
            );
            return Some(status);
        }
    }
    // NO DIRECTION AT ALL IS NOT A THROW FOR DK -- he has four tests and no `else`, so an
    // attack press with a neutral stick falls out of the helper and the carry continues.
    //
    // This used to return forward here, on the reasoning that "a cargo attack press with the
    // stick neutral is a forward throw in the real move". That was an invention twice over: it is
    // not what the source does, and the four `stick[...]` fields are exactly the engine's own
    // answer to "was a direction asked for". Logged rather than silently swallowed, because a
    // button press that produces no direction at all is the input this port has most often got
    // wrong.
    crate::telemetry::sink::crumb(format!(
        "[rat] SHOULDER throw: cat1 press with no direction (cat2={cat2:#x}, stick f/b/hi/lw = \
         {}/{}/{}/{}) -- not a throw, per DK's four tests and no else",
        stick["f"].try_get_bool().unwrap_or(false),
        stick["b"].try_get_bool().unwrap_or(false),
        stick["hi"].try_get_bool().unwrap_or(false),
        stick["lw"].try_get_bool().unwrap_or(false),
    ));
    None
}

/// `common/pass_stick_y`, `common/pass_flick_y` -- the soft-platform drop, and the FIRST thing
/// both of DK's ground loops test.
const PASS_STICK_Y: &str = "pass_stick_y";
const PASS_FLICK_Y: &str = "pass_flick_y";
/// `common/jump_stick_y`, `common/jump_flick_y`, `common/jump_neutral_y` -- the jump out of the
/// carry.
const JUMP_STICK_Y: &str = "jump_stick_y";
const JUMP_FLICK_Y: &str = "jump_flick_y";
const JUMP_NEUTRAL_Y: &str = "jump_neutral_y";

/// `global_table[0x1a]`, THE ENGINE'S OWN CACHED STICK X, TIMES `lr`.
///
/// THIS IS THE WHOLE ANSWER TO "CARGO THROW CAN ONLY MOVE THE OPPOSITE DIRECTION THAT THE INITIAL
/// GRAB HAPPENED IN".
///
/// Both of DK's ground loops compute exactly this expression and compare it against a param. The
/// port compared `ControlModule::get_stick_x(boma).abs()` against one threshold and
/// `stick_x * lr` against the negation of another, which is three separate departures:
///
///   * `abs()` throws away the sign, so "stick forward" and "stick backward" were the same input
///     and the walk could only ever go one way -- the reported symptom, exactly.
///   * the thresholds were read with `get_param_float(boma, hash40("turn_stick_x"), 0)`, passing
///     the KEY as the param OBJECT and 0 as the key. The engine wants
///     `(hash40("common"), hash40("turn_stick_x"))`. Both reads returned 0, and `.max(0.1)` then
///     silently substituted a made-up 0.1 for both -- see `docs/decisions.md` on never inventing
///     a number.
///   * the turn test negated the param. DK does not: `common/turn_stick_x` is already the
///     negative threshold, so negating it flips the whole comparison.
///
/// `0x1a` is the cached stick x rather than a fresh `ControlModule` read, and that is checked, not
/// assumed: the same `globalTable[0x1a] * lr` appears in Game & Watch's `FinalRun_main_loop`
/// compared against `common/turn_run_stick_x`, and in DK's ShoulderWait compared against
/// `common/turn_stick_x` and `common/walk_stick_x` -- three stick-x thresholds, one slot. The
/// multiply is `_ZNK3lib8L2CValuemlERKS0_`, resolved out of the NRO's own .dynsym rather than read
/// off Ghidra's collapsed `operator_` name.
unsafe fn stick_x_lr(fighter: &mut L2CFighterCommon) -> f32 {
    fighter.global_table[0x1a].get_f32() * PostureModule::lr(fighter.module_accessor)
}

unsafe fn common_param_f(boma: *mut BattleObjectModuleAccessor, key: &str) -> f32 {
    WorkModule::get_param_float(boma, hash40("common"), hash40(key))
}

unsafe fn common_param_i(boma: *mut BattleObjectModuleAccessor, key: &str) -> i32 {
    WorkModule::get_param_int(boma, hash40("common"), hash40(key))
}

/// DK's soft-platform drop test, shared by ShoulderWait (donkey 0x7100024240) and ShoulderWalk
/// (0x7100023cd0), where it is the first thing either of them checks after the throw and jump
/// helpers:
///
///     if get_stick_y() <= get_param_float(common, pass_stick_y)
///        and globalTable[0x1d] < get_param_int(common, pass_flick_y)
///        and globalTable[0x16] == SITUATION_KIND_GROUND
///        and GroundModule::is_passable_check()
///     then change_status(SHOULDER_PASS, true) end
///
/// `globalTable[0x1d]` is the flick-y age in frames -- it is compared with an INT param called
/// `pass_flick_y`, and the same slot appears in the jump helper against `jump_flick_y`.
unsafe fn shoulder_pass_check(fighter: &mut L2CFighterCommon, entry: usize) -> bool {
    let boma = fighter.module_accessor;
    if ControlModule::get_stick_y(boma) <= common_param_f(boma, PASS_STICK_Y)
        && fighter.global_table[0x1d].get_i32() < common_param_i(boma, PASS_FLICK_Y)
        && fighter.global_table[0x16] == *SITUATION_KIND_GROUND
        && GroundModule::is_passable_check(boma)
    {
        carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_PASS, "SHOULDER_PASS");
        return true;
    }
    false
}

/// DK's JUMP-OUT-OF-THE-CARRY, `FUN_7100023820`, transcribed. Called every frame by ShoulderWait,
/// ShoulderWalk and ShoulderTurn -- three of his eleven -- and by nothing else.
///
/// THIS FUNCTION IS "I ALSO CAN'T JUMP WHILE IN CARGO THROW". It did not exist here.
///
///     if (check_button_trigger(CONTROL_PAD_BUTTON_JUMP)
///         or (globalTable[0x20] & FIGHTER_PAD_CMD_CAT1_FLAG_JUMP_BUTTON))
///        and globalTable[0x16] == SITUATION_KIND_GROUND then
///         change_status(SHOULDER_JUMP_SQUAT_B, true); return true
///     end
///     if get_param_float(common, jump_stick_y) <= get_stick_y()
///        and globalTable[0x1d] < get_param_int(common, jump_flick_y)
///        and globalTable[0x16] == SITUATION_KIND_GROUND
///        and ControlModule::is_enable_flick_jump() then
///         change_status(SHOULDER_JUMP_SQUAT, true); return true
///     end
///     return false
///
/// TWO JUMPSQUATS, AND THE SUFFIX IS THE INPUT, NOT THE DIRECTION. `_B` is the one the BUTTON
/// reaches and the plain one is the one the STICK FLICK reaches -- which reads backwards until you
/// see what the difference is for: `FUN_7100022f30` tests `status_kind == SHOULDER_JUMP_SQUAT_B`
/// and, if so, watches for the jump button being RELEASED during the squat to reserve a short
/// hop. A flick jump has no button to release, so it decides the same thing from
/// `common/jump_neutral_y` instead. Two statuses because the short-hop rule differs, not because
/// the jump does.
unsafe fn shoulder_jump_check(fighter: &mut L2CFighterCommon, entry: usize) -> bool {
    let boma = fighter.module_accessor;
    let pressed = ControlModule::check_button_trigger(boma, *CONTROL_PAD_BUTTON_JUMP)
        || (fighter.global_table[0x20].get_i32() & *FIGHTER_PAD_CMD_CAT1_FLAG_JUMP_BUTTON) != 0;
    if pressed && fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        crate::telemetry::probe::event(format!(
            "[rat] SHOULDER p{entry} jump (button) out of the carry after {}f",
            CARRY_FRAMES[entry]
        ));
        carry_change_input(
            fighter,
            entry,
            RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B,
            "SHOULDER_JUMP_SQUAT_B",
        );
        return true;
    }
    if common_param_f(boma, JUMP_STICK_Y) <= ControlModule::get_stick_y(boma)
        && fighter.global_table[0x1d].get_i32() < common_param_i(boma, JUMP_FLICK_Y)
        && fighter.global_table[0x16] == *SITUATION_KIND_GROUND
        && ControlModule::is_enable_flick_jump(boma)
    {
        crate::telemetry::probe::event(format!(
            "[rat] SHOULDER p{entry} jump (flick) out of the carry after {}f",
            CARRY_FRAMES[entry]
        ));
        carry_change_input(
            fighter,
            entry,
            RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT,
            "SHOULDER_JUMP_SQUAT",
        );
        return true;
    }
    false
}

/// The two things every grounded carry loop does before it looks at the stick: DK's
/// `FUN_7100022520` (the throw) and `FUN_7100023820` (the jump), in that order, and either one
/// returning true ends the frame.
///
/// Returns `Some(())` when one of them took the frame.
unsafe fn carry_interrupts(fighter: &mut L2CFighterCommon, entry: usize) -> bool {
    let boma = fighter.module_accessor;
    if let Some(next) = requested_throw(fighter) {
        crate::telemetry::probe::event(format!(
            "[rat] SHOULDER p{entry} throw {} after {}f; {}",
            crate::telemetry::probe::st(next),
            CARRY_FRAMES[entry],
            crate::telemetry::probe::ctx(boma)
        ));
        carry_change_input(fighter, entry, next, "requested throw");
        return true;
    }
    shoulder_jump_check(fighter, entry)
}

unsafe extern "C" fn shoulder_wait_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        crate::telemetry::probe::event(format!(
            "[rat] SHOULDER p{entry} victim lost after {}f; {}",
            CARRY_FRAMES[entry],
            crate::telemetry::probe::ctx(boma)
        ));
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    // DK's two helpers, in his order: the throw, then the jump.
    if carry_interrupts(fighter, entry) {
        return 1.into();
    }
    // Then the soft-platform drop, which is his third test and not his last.
    if shoulder_pass_check(fighter, entry) {
        return 1.into();
    }

    // DONKEY KONG'S SHOULDERWAIT DECISION, donkey 0x7100024240, transcribed:
    //
    //     if globalTable[0x1a] * lr <= get_param_float(common, turn_stick_x)
    //        and globalTable[0x16] == SITUATION_KIND_GROUND      -> SHOULDER_TURN, true
    //     if get_param_float(common, walk_stick_x) <= globalTable[0x1a] * lr
    //        and globalTable[0x16] == SITUATION_KIND_GROUND      -> SHOULDER_WALK, true
    //     if globalTable[0x16] == SITUATION_KIND_AIR             -> SHOULDER_FALL, false
    //     if MotionModule::is_end() and motion_kind() != hash40("shoulder_wait")
    //                                                            -> change_motion(shoulder_wait)
    //
    // NOTE THE ARGUMENT ORDER OF THE TWO COMPARISONS. Turn is `stick <= turn_stick_x`; walk is
    // `walk_stick_x <= stick`. They are the same operator (`_ZNK3lib8L2CValueleERKS0_`) with the
    // operands swapped, which is how one slot and two params give a signed window: below the
    // negative threshold is a turn, above the positive one is a walk, between them is neither.
    // `.abs()` cannot express that, which is why the port could only walk one way.
    //
    // THE AIR TEST MOVED. It used to be first, and `!= GROUND` rather than `== AIR` -- so any
    // situation that is neither (CLIFF, for one) fell into SHOULDER_FALL. DK tests `== AIR` and
    // tests it last, after the stick.
    let stick = stick_x_lr(fighter);
    let ground = fighter.global_table[0x16] == *SITUATION_KIND_GROUND;
    if stick <= common_param_f(boma, TURN_STICK_X) && ground {
        return carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_TURN, "SHOULDER_TURN");
    }
    if common_param_f(boma, WALK_STICK_X) <= stick && ground {
        return carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_WALK, "SHOULDER_WALK");
    }
    if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
    }
    // HIS ANIMATION REFRESH, WHICH IS WHY THE LOG SAID `WAIT entered` FOUR TIMES A CARRY.
    //
    // `shoulder_wait_main` changes motion on entry, so the port's only way to loop the pose was
    // to re-enter the status -- and re-entering WAIT is what the measured log shows happening,
    // four times in one carry with nothing else between. DK refreshes it in place instead, and
    // only when the motion has actually ended and is not already the one he wants.
    if MotionModule::is_end(boma) && MotionModule::motion_kind(boma) != hash40("shoulder_wait") {
        MotionModule::change_motion(
            boma,
            Hash40::new("shoulder_wait"),
            0.0,
            1.0,
            false,
            0.0,
            false,
            false,
        );
    }
    0.into()
}

// ---- SHOULDER_WALK ---------------------------------------------------------------------------

unsafe extern "C" fn shoulder_walk_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    // MOTION_LOOP: the animation moves him. This is the fix for the unbounded speed.
    shoulder_pre(
        fighter,
        *SITUATION_KIND_GROUND,
        *FIGHTER_KINETIC_TYPE_MOTION_LOOP,
        *GROUND_CORRECT_KIND_GROUND_OTTOTTO,
        keep_none(),
        true,
        false,
        // THE ONE ARGUMENT THAT IS NOT ZERO IN ANY OF THE TEN. See `shoulder_pre`.
        *FIGHTER_STATUS_ATTR_SCALE_KINETIC_ENERGY as u32,
    )
}

/// DK's `SHOULDER_WALK` `INIT_STATUS`, donkey `0x7100008650`, which is ONE CALL:
///
///     sub_walk_uniq_process_init_common("shoulder_walk_fast", "shoulder_walk_middle",
///                                       "shoulder_walk_slow", 0)
///
/// THIS REPLACES A HAND-ROLLED THREE-WAY POSE PICK. `shoulder_walk_main` used to read
/// `ControlModule::get_stick_x` and choose between the three motions at thresholds of 0.85 and
/// 0.50, which are numbers from nowhere -- not DK's, not Pikachu's, not any prc. The engine has a
/// three-speed walk built in; `sub_walk_uniq_process_init_common` hands it the three motion names
/// and it does the rest from the FIGHTER'S OWN walk params, which on a Pikachu means Pikachu's
/// walk thresholds and Pikachu's speeds -- the same relationship every other attribute in this
/// moveset has to its source.
///
/// The argument ORDER is fast, middle, slow, and it was checked rather than assumed: the raw
/// hashes in DK's function are 0x127d758abd, 0x1462101369, 0x126d14b2a4 and `tools/hash40.sh`
/// resolves them in that order to `shoulder_walk_fast`, `_middle`, `_slow`. Two of the three are
/// eighteen characters, so the length byte alone could not have told fast from slow.
///
/// THE COMMENT THAT USED TO STAND HERE WAS THE LOAD-BEARING WRONG FACT IN THIS WHOLE MODULE. It
/// said: "His `EXEC_STATUS` for this status (`0x7100006170`) contains no calls at all -- the
/// per-frame drive is entirely the common walk code, which is the point of routing through it."
///
/// `0x7100006170` is `L2CFighterDonkey::status::ShoulderWalk_exec` and it contains ONE call, which
/// is the per-frame drive:
///
///     sub_walk_uniq_process_main_common("shoulder_walk_fast", "shoulder_walk_middle",
///                                       "shoulder_walk_slow", lib::L2CValue::NIL)
///
/// So "the per-frame drive is entirely the common walk code" was right and "contains no calls at
/// all" was wrong about the same three lines of assembly, and because the port believed the second
/// half it registered no `Exec` -- which means `calc_walk_speed` and `set_walk_motion` ran once,
/// at `INIT_STATUS`, and never again. A three-speed walk whose speed is chosen once is a walk
/// that does not move.
///
/// HOW THE OLD READING HAPPENED, since the same mistake is cheap to repeat: I read the
/// disassembly of the wrong address and did not cross-check it against
/// `vendor/ssbu-status/.../ShoulderWalk/exec.c`, which has had the call in it the whole time. The
/// named decomp is the cheaper source and it should be read first; the disassembler is for what
/// the decomp could not name.
///
/// THE ARGUMENT TYPES ARE ALSO FIXED HERE. These were `L2CValue::new_int(hash)`. DK constructs
/// them with `_ZN3lib8L2CValueC1EN3phx6Hash40E` -- the Hash40 constructor, PLT stub 0x7100120a20,
/// the same stub for all three -- so they are L2C values of type Hash, not Int, and the fourth
/// argument is `_ZN3lib8L2CValueC1Eb` with `wzr`, so a Bool false rather than an Int 0. L2C is
/// typed; `as_hash()` on an Int is not the same read.
unsafe extern "C" fn shoulder_walk_init(fighter: &mut L2CFighterCommon) -> L2CValue {
    fighter.sub_walk_uniq_process_init_common(
        L2CValue::new_hash(Hash40::new("shoulder_walk_fast").hash),
        L2CValue::new_hash(Hash40::new("shoulder_walk_middle").hash),
        L2CValue::new_hash(Hash40::new("shoulder_walk_slow").hash),
        L2CValue::new_bool(false),
    );
    0.into()
}

/// DK's `ShoulderWalk` `EXEC_STATUS`, donkey `0x7100006170`, which runs EVERY FRAME.
///
/// The fourth argument is `lib::L2CValue::NIL` and that is read off the binary rather than off
/// Ghidra's label for it. The instruction is an `adrp`/`ldr` of GOT slot `0x1766c0` followed by
/// the COPY constructor `_ZN3lib8L2CValueC1ERKS0_`, and `disasm --got` names that slot
/// `_ZN3lib8L2CValue3NILE`. Ghidra's export calls the same address `LUA_SCRIPT_LINE_SYSTEM_POST`,
/// which is a real constant (= 1) but not what is there: every genuine lua_const in these
/// functions is a four-byte `ldr w1, [x24, #off]` out of
/// `L2CAgentGeneratedBase::const_value_table__` at slot `0x1766b8`, never a whole-object copy.
/// The same NIL slot is what DK substitutes when `sv_battle_object::module_accessor` returns null
/// in his throw helper, which only makes sense for a nil.
unsafe extern "C" fn shoulder_walk_exec(fighter: &mut L2CFighterCommon) -> L2CValue {
    fighter.sub_walk_uniq_process_main_common(
        L2CValue::new_hash(Hash40::new("shoulder_walk_fast").hash),
        L2CValue::new_hash(Hash40::new("shoulder_walk_middle").hash),
        L2CValue::new_hash(Hash40::new("shoulder_walk_slow").hash),
        L2CValue::new_void(),
    );
    0.into()
}

unsafe extern "C" fn shoulder_walk_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    // No motion change here any more: `shoulder_walk_init` handed the three names to the engine's
    // own walk process, which owns both the pose and the speed from this point.
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_walk_loop as *const () as _))
}

unsafe extern "C" fn shoulder_walk_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    if carry_interrupts(fighter, entry) {
        return 1.into();
    }
    if shoulder_pass_check(fighter, entry) {
        return 1.into();
    }

    // DONKEY KONG'S SHOULDERWALK DECISION, donkey 0x7100023cd0, and it is SHORTER than the port's:
    //
    //     if globalTable[0x1a] * lr < get_param_float(common, walk_stick_x)
    //        and globalTable[0x16] == SITUATION_KIND_GROUND      -> SHOULDER_WAIT, true
    //     if globalTable[0x16] == SITUATION_KIND_AIR             -> SHOULDER_FALL, false
    //
    // THERE IS NO TURN BRANCH HERE. The port had one, testing `stick_x * lr < -0.1` -- a
    // threshold from nowhere -- and DK has none: walking with the stick pulled behind you drops
    // below `walk_stick_x`, which returns you to WAIT, and WAIT is where the turn decision lives.
    // Turning straight out of the walk skips the thing that owns that choice.
    //
    // THE OPERATOR IS `<`, NOT `<=`. ShoulderWait uses `<=` for both of its comparisons and
    // ShoulderWalk uses `<` for this one (`_ZNK3lib8L2CValueltERKS0_` at donkey 0x7100023fbc
    // against `_ZNK3lib8L2CValueleERKS0_` at 0x7100024668), so exactly at the threshold he keeps
    // walking. Copied rather than rounded off.
    let stick = stick_x_lr(fighter);
    if stick < common_param_f(boma, WALK_STICK_X)
        && fighter.global_table[0x16] == *SITUATION_KIND_GROUND
    {
        return carry_change_input(fighter, entry, RAT_STATUS_KIND_SHOULDER_WAIT, "SHOULDER_WAIT");
    }
    if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
    }
    0.into()
}

// ---- SHOULDER_TURN ---------------------------------------------------------------------------

unsafe extern "C" fn shoulder_turn_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(fighter, *SITUATION_KIND_GROUND, *FIGHTER_KINETIC_TYPE_TURN, *GROUND_CORRECT_KIND_GROUND, keep_none(), false, false, 0)
}

/// `ShoulderTurn_main`, donkey, transcribed -- and the two lines the port did not have are the
/// entire reason the turn ever worked or did not.
///
///     WorkModule::set_float(get_param_float(common, turn_frame),
///                           FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME)
///     WorkModule::off_flag(FIGHTER_STATUS_TURN_FLAG_TURN)
///     MotionModule::change_motion(hash40("shoulder_turn"), 0.0, 1.0, false, 0.0, false, false)
///
/// THE PORT FLIPPED HIM BY HAND AND THAT IS A SECOND WRITER. It called
/// `PostureModule::reverse_lr` + `update_rot_y_lr` in the loop on `MotionModule::is_end`, with a
/// comment claiming that "matches DK, whose animation carries the rotation and whose status only
/// commits it once". DK's ShoulderTurn calls neither function. The flip is the ENGINE's, and these
/// two work variables are how it is asked for: `FIGHTER_KINETIC_TYPE_TURN` (already in
/// `shoulder_turn_pre`) plus a `TURN_FRAME` countdown plus `TURN_FLAG_TURN` cleared is the same
/// contract every ordinary Turn status signs. With the engine flipping him AND the port flipping
/// him, the two cancel -- he faces the way he started, `global_table[0x1a] * lr` never changes
/// sign, and the carry can only ever walk in one direction. Which is the report.
unsafe extern "C" fn shoulder_turn_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let frames = common_param_f(boma, TURN_FRAME);
    WorkModule::set_float(boma, frames, *FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME);
    WorkModule::off_flag(boma, *FIGHTER_STATUS_TURN_FLAG_TURN);
    MotionModule::change_motion(boma, Hash40::new("shoulder_turn"), 0.0, 1.0, false, 0.0, false, false);
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_turn_loop as *const () as _))
}

/// `FUN_7100023390`, DK's TURN DRIVER -- the per-frame half of the turn, which the port had none of.
///
/// THIS IS "THE SPRITE PERIODICALLY TURNS AROUND VERY QUICKLY" WHEN CARRYING BACKWARDS, and the
/// measured digest is the whole diagnosis:
///
///     504(=0x1f8) 1f -> 506(=0x1fa) 16f -> 504 1f -> 506 16f -> 504 1f -> 506 16f
///
/// WAIT for one frame, TURN for sixteen -- `shoulder_turn` is a 15-frame motion -- then WAIT for
/// one frame and turn again, forever. `shoulder_turn_main` wrote `common/turn_frame` into
/// `FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME` and cleared `FIGHTER_STATUS_TURN_FLAG_TURN`, which
/// is the contract -- and then NOTHING COUNTED THE COUNTDOWN DOWN. `lr` never flipped, so the
/// stick still pointed behind him when TURN handed back to WAIT, and WAIT turned him again.
///
/// The driver, from donkey 0x7100023390:
///
///     if arg == 1 then
///         if 0.0 <= get_float(TURN_WORK_FLOAT_TURN_FRAME) then
///             WorkModule::add_float(-1.0, TURN_WORK_FLOAT_TURN_FRAME)
///         elseif not is_flag(TURN_FLAG_TURN) then
///             WorkModule::on_flag(TURN_FLAG_TURN)
///             PostureModule::reverse_lr()
///         end
///     end
///
/// So the flip is ONE event, guarded by its own flag, `turn_frame` frames into the status -- not
/// something to do at `MotionModule::is_end`, which is what the port's deleted hand-rolled version
/// did and got backwards.
///
/// `arg == 1` AND WHERE IT COMES FROM, named because it is the one thing here that is inferred.
/// `ShoulderTurn_main` calls this once with a `false` -- which fails the `== 1` test and does
/// nothing -- and separately assigns `globalTable[0x15] = DAT_71000235b0`, a thunk that calls it
/// with 1. `[0x15]` is the same slot the jumpsquat uses for its own per-frame helper, so it is the
/// status's per-frame line; running the body once per loop is the same work at the same rate.
unsafe fn drive_turn(boma: *mut BattleObjectModuleAccessor) {
    if 0.0 <= WorkModule::get_float(boma, *FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME) {
        WorkModule::add_float(boma, -1.0, *FIGHTER_STATUS_TURN_WORK_FLOAT_TURN_FRAME);
    } else if !WorkModule::is_flag(boma, *FIGHTER_STATUS_TURN_FLAG_TURN) {
        WorkModule::on_flag(boma, *FIGHTER_STATUS_TURN_FLAG_TURN);
        PostureModule::reverse_lr(boma);
    }
}

/// `ShoulderTurn_main_loop`, donkey: the throw helper, the jump helper, then `is_end` deciding
/// between FALL and WAIT on the situation. Nothing else.
unsafe extern "C" fn shoulder_turn_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    drive_turn(boma);
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    if carry_interrupts(fighter, entry) {
        return 1.into();
    }
    if MotionModule::is_end(boma) {
        if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
            return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
        }
        if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
            return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_WAIT, "SHOULDER_WAIT");
        }
    }
    0.into()
}

// ---- SHOULDER_FALL / _LANDING ----------------------------------------------------------------

unsafe extern "C" fn shoulder_fall_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(
        fighter,
        *SITUATION_KIND_AIR,
        *FIGHTER_KINETIC_TYPE_MOTION_FALL,
        *GROUND_CORRECT_KIND_AIR,
        // THE ONLY STATUS OF THE TEN THAT KEEPS ANY WORK, and it keeps the FALL work -- which is
        // what carries the fall speed and the fall-special flags across the transition into it.
        (
            *FIGHTER_STATUS_WORK_KEEP_FLAG_FALL_FLAG,
            *FIGHTER_STATUS_WORK_KEEP_FLAG_FALL_INT,
            *FIGHTER_STATUS_WORK_KEEP_FLAG_FALL_FLOAT,
        ),
        false,
        true,
        0,
    )
}

/// `ShoulderFall_main`, donkey: the motion change is CONDITIONAL on where he came from.
///
///     if globalTable[0xa] != FIGHTER_DONKEY_STATUS_KIND_SHOULDER_START then
///         change_motion(hash40("shoulder_fall"), 0.0, 1.0, false, 0.0, false, false)
///     end
///
/// `globalTable[0xa]` is the previous status kind (`[0xb]` is the next one, which `shoulder_exit`
/// already reads). Falling straight out of the lift keeps the lift animation running rather than
/// cutting to the fall pose mid-lift.
unsafe extern "C" fn shoulder_fall_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    if fighter.global_table[0xa].get_i32() != RAT_STATUS_KIND_SHOULDER_START {
        MotionModule::change_motion(boma, Hash40::new("shoulder_fall"), 0.0, 1.0, false, 0.0, false, false);
    }
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_fall_loop as *const () as _))
}

/// `ShoulderFall_main_loop`, donkey:
///
///     if throw_helper() then return 1 end
///     if globalTable[0x16] == SITUATION_KIND_GROUND then
///         change_status(SHOULDER_LANDING, false)
///     elseif MotionModule::is_end() and motion_kind() != hash40("shoulder_fall") then
///         change_motion(hash40("shoulder_fall"), 0.0, 1.0, false, 0.0, false, false)
///     end
///
/// NO JUMP HELPER. He calls it from Wait, Walk and Turn and from none of the airborne statuses --
/// there is no second jump out of a cargo carry.
unsafe extern "C" fn shoulder_fall_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_FALL, "victim lost -> FALL");
    }
    if let Some(next) = requested_throw(fighter) {
        return carry_change_input(fighter, entry, next, "requested throw");
    }
    if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_LANDING, "SHOULDER_LANDING");
    }
    if MotionModule::is_end(boma) && MotionModule::motion_kind(boma) != hash40("shoulder_fall") {
        MotionModule::change_motion(boma, Hash40::new("shoulder_fall"), 0.0, 1.0, false, 0.0, false, false);
    }
    0.into()
}

unsafe extern "C" fn shoulder_landing_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(fighter, *SITUATION_KIND_GROUND, *FIGHTER_KINETIC_TYPE_MOTION, *GROUND_CORRECT_KIND_GROUND_OTTOTTO, keep_none(), true, false, 0)
}

unsafe extern "C" fn shoulder_landing_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    MotionModule::change_motion(boma, Hash40::new("shoulder_landing"), 0.0, 1.0, false, 0.0, false, false);
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_landing_loop as *const () as _))
}

unsafe extern "C" fn shoulder_landing_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    // `ShoulderLanding_main_loop`, donkey: the air test comes FIRST and unconditionally -- you can
    // be knocked off the stage during the landing -- and only then does `is_end` decide.
    if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
    }
    if MotionModule::is_end(boma) {
        let next = if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
            RAT_STATUS_KIND_SHOULDER_WAIT
        } else {
            RAT_STATUS_KIND_SHOULDER_FALL
        };
        return carry_change(fighter, entry, next, "landing over");
    }
    0.into()
}

// ---- THE JUMP OUT OF THE CARRY, AND THE DROP THROUGH A PLATFORM ------------------------------
//
// DK's last four carry statuses, and the reason this port had six of eleven. See
// `shoulder_jump_check` for the helper that reaches them.

/// Both jumpsquats share one `pre`: GROUND, MOTION, `GROUND_CORRECT_KIND_GROUND` -- not the
/// OTTOTTO teeter correction the standing statuses use, because a jumpsquat is not a stance.
unsafe extern "C" fn shoulder_jump_squat_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(
        fighter,
        *SITUATION_KIND_GROUND,
        *FIGHTER_KINETIC_TYPE_MOTION,
        *GROUND_CORRECT_KIND_GROUND,
        keep_none(),
        true,
        false,
        0,
    )
}

/// `FUN_7100022f30`, the short-hop decision, run every frame of the squat by the same function
/// that runs the loop (DK installs entry point `0x7100023150` -- helper then loop -- in
/// `globalTable[0x15]`, and hands `sub_shift_status_main` entry point `0x71000231b0`, which is the
/// loop alone).
///
///     if globalTable[9] == FIGHTER_DONKEY_STATUS_KIND_SHOULDER_JUMP_SQUAT_B then
///         if ControlModule::check_button_off(CONTROL_PAD_BUTTON_JUMP) then
///             WorkModule::on_flag(FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI)
///         end
///     elseif ControlModule::get_stick_y() < get_param_float(common, jump_neutral_y) then
///         WorkModule::on_flag(FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI)
///     end
///
/// A DEVIATION, NAMED: `globalTable[0x15]`'s role is not identified here, so rather than write a
/// slot whose meaning is a guess, the loop below calls this itself once per frame. That is what
/// installing `0x7100023150` achieves -- the two entry points differ by exactly this call -- and
/// running the superset entry once a frame is the same work in the same order. What it does not
/// reproduce is whatever else `[0x15]` is read by, which is why it is written down here.
unsafe fn reserve_jump_mini(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    if fighter.global_table[9].get_i32() == RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B {
        if ControlModule::check_button_off(boma, *CONTROL_PAD_BUTTON_JUMP) {
            WorkModule::on_flag(boma, *FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI);
        }
    } else if ControlModule::get_stick_y(boma) < common_param_f(boma, JUMP_NEUTRAL_Y) {
        WorkModule::on_flag(boma, *FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI);
    }
}

/// `FUN_7100022d00`, the `main` both jumpsquats share.
unsafe extern "C" fn shoulder_jump_squat_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    MotionModule::change_motion(
        boma,
        Hash40::new("shoulder_jump_squat"),
        0.0,
        1.0,
        false,
        0.0,
        false,
        false,
    );
    if !StopModule::is_stop(boma) {
        reserve_jump_mini(fighter);
    }
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_jump_squat_loop as *const () as _))
}

/// `0x7100023150`/`0x71000231b0`, the jumpsquat loop:
///
///     reserve_jump_mini()                                  -- the [0x15] entry point's extra call
///     if ControlModule::is_jump_mini_button() then
///         WorkModule::on_flag(FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI)
///     end
///     if MotionModule::is_end() then change_status(SHOULDER_JUMP, true)
///     elseif globalTable[0x16] == SITUATION_KIND_AIR then change_status(SHOULDER_FALL, true) end
///     if throw_helper() then return 1 end
unsafe extern "C" fn shoulder_jump_squat_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        apply_lift_param(boma, entry, false);
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "victim lost -> WAIT");
    }
    reserve_jump_mini(fighter);
    if ControlModule::is_jump_mini_button(boma) {
        WorkModule::on_flag(boma, *FIGHTER_STATUS_WORK_ID_FLAG_RESERVE_JUMP_MINI);
    }
    if MotionModule::is_end(boma) {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_JUMP, "SHOULDER_JUMP");
    }
    if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
    }
    if let Some(next) = requested_throw(fighter) {
        return carry_change_input(fighter, entry, next, "requested throw");
    }
    0.into()
}

/// `ShoulderJump_pre`, donkey: AIR, `FIGHTER_KINETIC_TYPE_JUMP`, `GROUND_CORRECT_KIND_AIR`.
///
/// JUMP is the kinetic type that reads the fighter's own jump params -- Pikachu's `jump_y`,
/// `jump_speed_x_max` and the rest -- so the height of a cargo jump is Pikachu's height and not a
/// number written here. That is the same relationship `sub_walk_uniq_process_*_common` gives the
/// walk.
unsafe extern "C" fn shoulder_jump_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(
        fighter,
        *SITUATION_KIND_AIR,
        *FIGHTER_KINETIC_TYPE_JUMP,
        *GROUND_CORRECT_KIND_AIR,
        keep_none(),
        false,
        true,
        0,
    )
}

unsafe extern "C" fn shoulder_jump_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    MotionModule::change_motion(boma, Hash40::new("shoulder_jump"), 0.0, 1.0, false, 0.0, false, false);
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_jump_loop as *const () as _))
}

/// `ShoulderJump_main_loop`, donkey, which is two tests:
///
///     if throw_helper() then return 1 end
///     if MotionModule::is_end() then change_status(SHOULDER_FALL, false) end
unsafe extern "C" fn shoulder_jump_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    CARRY_FRAMES[entry] += 1;
    hold_victim(boma, entry);

    if !still_held(boma, entry) {
        return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_FALL, "victim lost -> FALL");
    }
    if let Some(next) = requested_throw(fighter) {
        return carry_change_input(fighter, entry, next, "requested throw");
    }
    if MotionModule::is_end(boma) {
        return carry_change(fighter, entry, RAT_STATUS_KIND_SHOULDER_FALL, "SHOULDER_FALL");
    }
    0.into()
}

/// `ShoulderPass_pre`, donkey: AIR, MOTION_FALL, and `GROUND_CORRECT_KIND_KEEP` -- KEEP rather
/// than AIR because `main` is about to do the correction itself, in the right order relative to
/// `pass_floor`.
unsafe extern "C" fn shoulder_pass_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    shoulder_pre(
        fighter,
        *SITUATION_KIND_AIR,
        *FIGHTER_KINETIC_TYPE_MOTION_FALL,
        *GROUND_CORRECT_KIND_KEEP,
        keep_none(),
        false,
        true,
        0,
    )
}

/// `ShoulderPass_main`, donkey, four calls in this order and the order is the whole function:
///
///     ControlModule::reset_flick_y()
///     GroundModule::pass_floor()
///     self:set_situation(SITUATION_KIND_AIR)
///     GroundModule::correct(GROUND_CORRECT_KIND_AIR)
///
/// `pass_floor`'s result is constructed into an L2CValue and immediately discarded in his code, so
/// it is not a condition -- the drop is unconditional once the status is entered, and the status
/// is only entered after `GroundModule::is_passable_check` said yes. `reset_flick_y` FIRST is what
/// stops the same downward flick being read again next frame as another drop.
///
/// DK then shifts to a loop that is the same function as `ShoulderFall_main` -- Ghidra folded them
/// -- so the pass hands straight over to the fall, which is what the motion and the kinetic type
/// already say it is.
unsafe extern "C" fn shoulder_pass_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    ControlModule::reset_flick_y(boma);
    GroundModule::pass_floor(boma);
    fighter.set_situation(L2CValue::new_int(*SITUATION_KIND_AIR as u64));
    GroundModule::correct(boma, smash::app::GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
    fighter.sub_shift_status_main(L2CValue::Ptr(shoulder_fall_main as *const () as _))
}

// ---- THE FOUR CARGO THROWS -------------------------------------------------------------------

/// Common `pre` for the throws, matching the engine's own THROW status shape.
// THE THROW STATUS SETTINGS ARE DONKEY KONG'S, ARGUMENT FOR ARGUMENT, AND THE KEEP FLAGS ARE
// WHY THIS MATTERS. `FIGHTER_STATUS_WORK_KEEP_FLAG_THROW_INT` is what preserves the THROW status
// work ints across the transition into the throw -- and
// FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT, the id of the fighter being thrown, is one of
// them. This passed `NONE_INT`, which tells the engine to CLEAR every status work int on entry,
// so the throw began with no record of who it was throwing.
//
// The kinetic type is his too: UNIQ, not MOTION. His four cargo throws call no kinetic or speed
// function at all -- `CatchModule::catch_cut`, `set_fighter_status_data`, `init_settings`,
// `get_node_object_id`, `send_event_nodes_throw`, `get_int64` and `set_int` is the whole list --
// so he plants and throws rather than sliding, and MOTION was letting the animation's root motion
// move him.
/// DK's `ThrowFF_pre` .. `ThrowFLw_pre`, which differ only in the log mask's lift kind. Their
/// `set_fighter_status_data` (2026-10-20, DK donor audit) is (false, NO_REAC, false, TRUE, false,
/// THROW_LIFT_<dir> | ACTION_CATEGORY_ATTACK | ACTION_TRIGGER_ON | FLAG_THROW, 0,
/// POWER_UP_ATTACK_BIT_THROW, 0); the port passed a CATCH log mask, false and 0.
unsafe fn throw_pre(fighter: &mut L2CFighterCommon, lift: i32) -> L2CValue {
    StatusModule::init_settings(
        fighter.module_accessor,
        smash::app::SituationKind(*SITUATION_KIND_NONE),
        *FIGHTER_KINETIC_TYPE_UNIQ,
        *GROUND_CORRECT_KIND_KEEP as u32,
        smash::app::GroundCliffCheckKind(*GROUND_CLIFF_CHECK_KIND_NONE),
        true,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_THROW_FLAG,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_THROW_INT,
        *FIGHTER_STATUS_WORK_KEEP_FLAG_THROW_FLOAT,
        0,
    );
    FighterStatusModuleImpl::set_fighter_status_data(
        fighter.module_accessor,
        false,
        *FIGHTER_TREADED_KIND_NO_REAC,
        false,
        true,
        false,
        (lift
            | *FIGHTER_LOG_MASK_FLAG_ACTION_CATEGORY_ATTACK
            | *FIGHTER_LOG_MASK_FLAG_ACTION_TRIGGER_ON
            | *FIGHTER_LOG_MASK_FLAG_THROW) as u64,
        0,
        *FIGHTER_POWER_UP_ATTACK_BIT_THROW as u32,
        0,
    );
    0.into()
}
unsafe extern "C" fn throw_ff_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_pre(fighter, *FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_THROW_LIFT_F)
}
unsafe extern "C" fn throw_fb_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_pre(fighter, *FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_THROW_LIFT_B)
}
unsafe extern "C" fn throw_fhi_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_pre(fighter, *FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_THROW_LIFT_HI)
}
unsafe extern "C" fn throw_flw_pre(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_pre(fighter, *FIGHTER_LOG_MASK_FLAG_ATTACK_KIND_THROW_LIFT_LW)
}

/// Start one of the four throws.
///
/// THE TARGET WORK VARIABLES ARE THE POINT. The cargo throw ACMDs read
/// FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT, _TARGET_HIT_GROUP and _TARGET_HIT_NO and pass them
/// to ATK_HIT_ABS. Without them the ATTACK_ABS(THROW) has nobody to throw, which is precisely why
/// changing motion alone did nothing. Filling them here is what turns the animation into a throw.
/// The victim's thrown motion for each of our four throw statuses, and the event that delivers it.
///
/// DK'S OWN LOOP, CLOSED. `ShoulderStart_exit` writes the throw's own motion name into
/// `FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND` (see `leave_carry`), and then `ThrowFF_init`
/// reads it straight back out and maps it to the motion the VICTIM plays:
///
///   WorkModule::get_int64(boma, FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND)
///     hash40("throw_f_f")  -> hash40("thrown_f_donkey_f")
///     hash40("throw_f_b")  -> hash40("thrown_f_donkey_b")
///     hash40("throw_f_hi") -> hash40("thrown_f_donkey_hi")
///     else                 -> hash40("thrown_f_donkey_lw")
///   LinkModule::send_event_nodes_throw(boma, hash40("shoulder_throw"), that, true,
///       FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_GROUP,
///       FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_NO,
///       FIGHTER_STATUS_THROW_WORK_FLOAT_MOTION_RATE)
///
/// Every one of those five names is confirmed by hash rather than guessed -- 0x11474b27b0,
/// 0x114026e3a9, 0x12b3c9e354, 0x122daa1b33 and 0xe9b37bc21 in the decompiled `init` are exactly
/// hash40 of the five strings above.
///
/// AND THE VICTIM ALREADY HAS THE ANIMATIONS, which is what makes this free. `thrown_f_donkey_f`
/// and its three siblings ship with EVERY fighter -- `extracted/fighter/pickel/motion/body/c00/`
/// has `d05thrownfdonkeyf.nuanmb` and `d05thrownfdonkeyb.nuanmb` -- because anyone can be cargo
/// thrown by Donkey Kong. Nothing has to be shipped for this and the animation budget is untouched.
///
/// Without it the victim is launched with whatever pose they were already in, which is the other
/// half of "a spinning arms animation that looks like an animation that would happen when mario is
/// falling": the carry never told them to be carried and the throw never told them they were
/// thrown.

/// `ThrowFF_init`, and it IS an init line -- `tools/check-statuslines.sh` found all four throws
/// with an `init.c` in the decomp and no `Init` registered here.
///
/// THE BODY WAS ALREADY HERE, IN `main`, WHICH IS ONE STATUS LINE TOO LATE. `pre`, then `init`,
/// then `main`: telling the victim they have been thrown is the first thing DK does in the status,
/// and doing it from `main` means the throw's own first frame has already run. It also has to
/// happen before `game_throwff`'s `ATTACK_ABS` on frame 0 has anything to resolve against.
///
/// AND IT READS THE MOTION OUT OF THE WORK INT RATHER THAN OFF A STRING WE PASSED IN.
/// `ShoulderStart_exit` wrote the throw's motion name into
/// `FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND` (that is `leave_carry`), and DK's init reads it
/// straight back to pick the victim's thrown animation. The port had a `thrown_motion(&str)` doing
/// the same mapping off a hardcoded argument, which worked but left the work int written and
/// unread -- a loop the source closes and this port did not.
///
/// The target object is the LINK's node id for the same reason: it is what DK reads, and it cannot
/// disagree with the engine the way our own `VICTIM[entry]` can.
unsafe extern "C" fn throw_init(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    let kind = WorkModule::get_int64(boma, *FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND);
    let thrown = if kind == Hash40::new("throw_f_f").hash {
        "thrown_f_donkey_f"
    } else if kind == Hash40::new("throw_f_b").hash {
        "thrown_f_donkey_b"
    } else if kind == Hash40::new("throw_f_hi").hash {
        "thrown_f_donkey_hi"
    } else {
        "thrown_f_donkey_lw"
    };
    WorkModule::set_int64(boma, 0, *FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_GROUP);
    WorkModule::set_int64(boma, 0, *FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_NO);
    if linked_victim(boma, entry, "throw") {
        LinkModule::send_event_nodes_throw(
            boma,
            Hash40::new("shoulder_throw"),
            Hash40::new(thrown),
            true,
            *FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_GROUP,
            *FIGHTER_STATUS_THROW_WORK_INT_TARGET_HIT_NO,
            *FIGHTER_STATUS_THROW_WORK_FLOAT_MOTION_RATE,
        );
        // `set_int`, NOT `set_int64`, AND THE DIFFERENCE IS NOT COSMETIC.
        //
        // `WorkModule`'s INT and INT64 work ids are separate arrays. DK writes TARGET_OBJECT with
        // `set_int`, so it lives in the INT array and the engine reads it back with `get_int`.
        // This wrote it with `set_int64`, which puts the victim id at that index of the INT64
        // array -- a different variable -- and then read it back the same wrong way, so the
        // telemetry printed a plausible `target=0x10000` while the engine saw zero.
        //
        // `check-callparity.sh` surfaced it as "source calls set_int, port does not", which is
        // the fourth distinct shape of finding that tool has produced: not a missing call, a call
        // made through the wrong-width accessor.
        let them = LinkModule::get_node_object_id(boma, *LINK_NO_CAPTURE);
        WorkModule::set_int(boma, them as i32, *FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT);
    } else {
        // No link means no engine-side throw target, and `game_throwff`'s `ATK_HIT_ABS` on frame
        // 15 reads this. Our own bookkeeping is the fallback, which is the ADR 0004 shape again:
        // the precondition DK gets for free has to be supplied here.
        WorkModule::set_int(
            boma,
            VICTIM[entry] as i32,
            *FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT,
        );
    }
    crate::telemetry::probe::event(format!(
        "[rat] SHOULDER p{entry} throw init: motion_kind={kind:#x} -> victim plays {thrown}, \
         target={:#x}; {}",
        WorkModule::get_int(boma, *FIGHTER_STATUS_THROW_WORK_INT_TARGET_OBJECT),
        crate::telemetry::probe::ctx(boma)
    ));
    0.into()
}

 unsafe fn throw_main(fighter: &mut L2CFighterCommon, motion: &str) -> L2CValue {
    let boma = fighter.module_accessor;
    MotionModule::change_motion(boma, Hash40::new(motion), 0.0, 1.0, false, 0.0, false, false);
    fighter.sub_shift_status_main(L2CValue::Ptr(throw_loop as *const () as _))
}

unsafe extern "C" fn throw_loop(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    // DK'S OWN THROW LOOP, `FUN_7100021af0`, AND IT IS THE ANSWER TO "TOO MUCH ENDING LAG".
    //
    //     if CancelModule::is_enable_cancel() then
    //         if globalTable[0x16] == SITUATION_KIND_GROUND then
    //             if sub_wait_ground_check_common(false) then return 1 end
    //         elseif globalTable[0x16] == SITUATION_KIND_AIR then
    //             if sub_air_check_fall_common() then return 1 end
    //         end
    //     end
    //
    // THE PORT WAITED FOR `MotionModule::is_end` INSTEAD, and the motion list says what that
    // costs. Every one of the four throws has a first-actionable frame well inside its animation:
    //
    //     throw_f_f   faf 46   animation 49
    //     throw_f_b   faf 43   animation 59
    //     throw_f_hi  faf 30   animation 49      <- nineteen frames of invented end lag
    //     throw_f_lw  faf 45   animation 59
    //
    // `CancelModule::is_enable_cancel` is how the engine reports that the FAF has passed, which is
    // why it is the FIRST call in DK's loop -- and `sub_wait_ground_check_common` /
    // `sub_air_check_fall_common` are the common helpers that then hand control back. A brand-new
    // status id gets none of that for free: 0x1FD is not in the engine's throw family, so nothing
    // was reading the FAF at all.
    if CancelModule::is_enable_cancel(boma) {
        if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
            if fighter.sub_wait_ground_check_common(false.into()).get_bool() {
                return 1.into();
            }
        } else if fighter.global_table[0x16] == *SITUATION_KIND_AIR
            && fighter.sub_air_check_fall_common().get_bool()
        {
            return 1.into();
        }
    }
    // The animation running out is still a backstop, for the case where neither common helper
    // takes the frame -- a situation that is neither GROUND nor AIR, which is how the port used to
    // lose a whole carry at a ledge.
    // His end test reads globalTable[0x16] and only knows GROUND and AIR; any other situation
    // falls through to the kinetics below, as his does.
    if MotionModule::is_end(boma) {
        if fighter.global_table[0x16] == *SITUATION_KIND_GROUND {
            return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_WAIT, "throw animation over");
        }
        if fighter.global_table[0x16] == *SITUATION_KIND_AIR {
            return carry_change(fighter, entry, *FIGHTER_STATUS_KIND_FALL, "throw animation over");
        }
    }

    // THE KINETICS FOLLOW THE SITUATION, EVERY FRAME, AND THAT IS THE LANDING SLIDE.
    //
    // "If I throw the opponent while pikachu is still in the air he slides when he lands instead
    // of staying in the spot where he landed as dk does."
    //
    // `throw_pre` matches DK's exactly -- SITUATION_NONE, KINETIC_TYPE_UNIQ,
    // GROUND_CORRECT_KEEP, CLIFF_CHECK_NONE, the three THROW keep flags -- so the settings were
    // never the problem. What this loop was missing is what DK's does every frame it is NOT at
    // the end of the animation. `ThrowFF_main` shifts to a loop that is one call to a static,
    // `FUN_7100021af0`, which the status dump does not contain and `tools/decomp.sh donkey
    // 0x7100021af0` does:
    //
    //     if situation != GROUND {
    //         GroundModule::correct(GROUND_CORRECT_KIND_AIR)
    //         KineticModule::change_kinetic(FIGHTER_KINETIC_TYPE_AIR_STOP)
    //     } else {
    //         GroundModule::correct(GROUND_CORRECT_KIND_GROUND)
    //         KineticModule::change_kinetic(FIGHTER_KINETIC_TYPE_GROUND_STOP)
    //     }
    //
    // `*_STOP` is the whole answer: it is the kinetic with no momentum in it. Landing mid-throw
    // switched nothing here, so Pikachu kept the `UNIQ` kinetic and the horizontal speed he
    // carried into the throw, and slid on it. DK swaps to GROUND_STOP on the frame he touches
    // down and stops dead.
    // GUARDED ON `is_changing`, AND ON THE SITUATION HAVING ACTUALLY CHANGED.
    //
    // The first cut of this ran the swap every frame off the CURRENT situation, which fixed the
    // slide and was not what `FUN_7100021af0` does. Reading further into it:
    //
    //     if !StatusModule::is_changing() {
    //         if globalTable[0x17] == GROUND && globalTable[0x16] == AIR   -> <took off>
    //         if globalTable[0x17] == GROUND                               -> <...>
    //         if globalTable[0x16] == GROUND                               -> <...>
    //     }
    //
    // `[0x17]` is the PREVIOUS situation and `[0x16]` the current, so the branch that swaps the
    // kinetic is a TRANSITION, not a state -- it fires on the frame the situation flips and not
    // on the hundred frames either side of it. And the whole dispatch sits behind `is_changing`,
    // so nothing touches the kinetics on a frame where a status change is already pending.
    //
    // Calling `change_kinetic` to the type it is already set to every frame probably costs
    // nothing, and `GroundModule::correct` every frame probably does not either -- but "probably"
    // is what this project keeps paying for, and the source is right here.
    //
    // CORRECTED 2026-10-20 from the disassembly (donkey 0x7100021d8c..): the test is
    // `is_changing() == true`, not false. On the throw's FIRST frame he sets the kinetic for the
    // situation he is in -- so every cargo throw starts on GROUND_STOP or AIR_STOP, not on the
    // UNIQ `throw_pre` leaves it in (which is why ThrowFLw's SET_SPEED_EX ran under UNIQ). After
    // that he swaps only on ground -> AIR, and on not-ground -> GROUND.
    let now = fighter.global_table[0x16].get_i32();
    let was = fighter.global_table[0x17].get_i32();
    let to_ground = if StatusModule::is_changing(boma) {
        if now == *SITUATION_KIND_GROUND { Some(true) } else { Some(false) }
    } else if was == *SITUATION_KIND_GROUND && now == *SITUATION_KIND_AIR {
        Some(false)
    } else if was != *SITUATION_KIND_GROUND && now == *SITUATION_KIND_GROUND {
        Some(true)
    } else {
        None
    };
    match to_ground {
        Some(true) => {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_GROUND));
            KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_GROUND_STOP);
        }
        Some(false) => {
            GroundModule::correct(boma, GroundCorrectKind(*GROUND_CORRECT_KIND_AIR));
            KineticModule::change_kinetic(boma, *FIGHTER_KINETIC_TYPE_AIR_STOP);
        }
        None => {}
    }
    0.into()
}

/// `ThrowFF_exit` / `ThrowFB_exit` / `ThrowFHi_exit` / `ThrowFLw_exit`, donkey -- all four are the
/// same folded function and its entire body is one call:
///
///     CatchModule::catch_cut(boma, false, false)
///
/// THIS IS "AFTER ONE CARGO THROW I CAN'T GRAB THE OPPONENT AGAIN UNTIL AN L+R+A RESET."
///
/// `enter_carry` records a capture and links both ends, which is what makes the carry work at all.
/// Nothing undid it. `shoulder_exit` clears `ignore_catching` on the way into a throw, and the
/// throw then ran to completion with the engine still holding a capture record naming Pikachu as
/// the master of a fighter he had already thrown -- so the next catch had nowhere to go. The
/// engine's own answer is this one line on the way OUT of the throw, and it was the only carry
/// status without an `Exit` registered.
///
/// Registered on the four throws rather than called from `throw_loop`, for the reason
/// `carry_change`'s comment already gives about `leave_carry`: an exit line runs when the engine
/// ends the status too, and getting hit out of a cargo throw is exactly that case.
/// THE THROW PATH WAS THE ONE THAT NEVER UNLINKED, and the playtest bisected it for me: the
/// regrab works after the victim mashes out and not after a throw. The mash-out goes through
/// `cut_capture`, which unlinks; this went through a bare `catch_cut`, which does not.
/// THE WHOLE TEARDOWN LIVES HERE NOW, and the reason is the same one `carry_change`'s comment
/// gives about `leave_carry`: the loop above can be left by the engine -- getting hit out of a
/// throw was already measured doing exactly that -- and an exit line runs either way. It used to
/// be split between here and `throw_loop`'s `is_end` branch, so an interrupted throw kept the
/// victim on the books until the hold ceiling fired.
///
/// `drop_capture` runs BEFORE `forget`, because it needs to know who the victim was to clear the
/// engine's stale capture record off them.
unsafe extern "C" fn throw_exit(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    // `false`: DK reaches the carry out of an ORDINARY GRAB, so the capture is the engine's and
    // its teardown is `catch_cut` and nothing else -- `ThrowFF_exit` is literally that one line.
    // Forcing CAPTURE_CUT here was interrupting the throw. See `crate::victim::drop_capture`.
    crate::victim::drop_capture(entry, "throw over");
    crate::victim::forget(entry, "throw over");
    VICTIM[entry] = *BATTLE_OBJECT_ID_INVALID as u32;
    apply_lift_param(boma, entry, false);
    0.into()
}

unsafe extern "C" fn throw_ff_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_main(fighter, "throw_f_f")
}
unsafe extern "C" fn throw_fb_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_main(fighter, "throw_f_b")
}
unsafe extern "C" fn throw_fhi_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_main(fighter, "throw_f_hi")
}
unsafe extern "C" fn throw_flw_main(fighter: &mut L2CFighterCommon) -> L2CValue {
    throw_main(fighter, "throw_f_lw")
}

// ------------------------------------------------------------------------------------------
// THE CheckDamage LINE, WHICH IS HOW DK DECIDES WHETHER THE CARRY SURVIVES A HIT.
//
// This port registered NO CheckDamage line at all -- the largest single gap `the-native-audit.md`
// found. DK registers ONE function on exactly ten statuses:
//
//     disasm lua2cpp_donkey.nro --statusmap 0x7100000480 | grep CHECK_DAMAGE
//     0x71000041d0  FIGHTER_DONKEY_STATUS_KIND_SHOULDER_START   ..._FUNC_CHECK_DAMAGE
//     0x71000041d0  FIGHTER_DONKEY_STATUS_KIND_SHOULDER_WAIT    ..._FUNC_CHECK_DAMAGE
//     0x71000041d0  ... and WALK, TURN, JUMP_SQUAT, JUMP_SQUAT_B, JUMP, FALL, LANDING, PASS
//
// One address for all ten, which is why all ten `check_dmg.c` files are byte-identical
// (md5 e43d7438) -- the same shared-body shape as his `exit`. SHOULDER_END is deliberately not
// among them; the statusmap gives it only PRE/MAIN/END, so neither does this.
//
// WHY THIS NEEDED A DISASSEMBLY AND NOT JUST THE DECOMPILATION. Ghidra collapses every
// `lib::L2CValue` comparison operator into one name, `operator_`, so the decompiled body reads
//
//     lib::L2CValue::L2CValue(aLStack64,_DAMAGE_LEVEL_FLY);
//     uVar5 = lib::L2CValue::operator_(aLStack96,aLStack64);
//     if ((uVar5 & 1) == 0) { ...drop the item...; return false; } else { return true; }
//
// and `operator_` there could be `==`, `!=`, `<` or `<=`. Each reading inverts the move: the item
// and the carry would break on weak hits instead of launching ones. ADR 0005 forbids a fix
// without evidence, so nothing was written until the PLT stub's MANGLED name settled it:
//
//     0x7100004508  ldr w1, [x22, #0x1274]        ; ~lua_const DAMAGE_LEVEL_FLY
//     0x710000451c  bl _ZNK3lib8L2CValueltERKS0_  ; operator<  ->  w0 = (level < FLY)
//     0x710000452c  tbz w21, #0x0, $+0x14         ; NOT less -> the ItemModule path below
//     0x7100004530  mov w1, #0x1                  ; less     -> return true
//
// So the item drops when the level IS FLY, and the ladder's three earlier comparisons are `lt`
// too, which is what makes it monotonic. The four DAMAGE_LEVEL constants are identified by their
// const-table offsets -- 0xa8c, 0xa9c, 0xaa0, 0x1274 -- through `vendor/ssbu-status/lua_dict.txt`,
// which is built independently of the decompiler.
//
// WHAT THE RETURN VALUE MEANS TO THE ENGINE IS NOT MODELLED HERE, AND DOES NOT NEED TO BE. This
// reproduces DK's answer for DK's inputs, so whatever the engine does with it is by construction
// what it does for him. That is ADR 0006 working: transcribe the source's tree, do not
// reimplement its consequences.
//
// The 90.0 is read out of the NRO rather than out of the decompiler's rendering of it:
//
//     0x7100004574  adrp x8, $+0x12f000
//     0x7100004578  ldr s0, [x8, #0x694]      ; -> 0x7100133694
//     od -A x -t f4 -j 0x133694 -N 4 lua2cpp_donkey.nro   ->   90
//
// EVERYTHING IT READS IS GLOBAL, so none of it is a foreign fighter's namespace: `damage_level1`
// / `_2` / `_3` hang off the `battle_object` param object, which every fighter reads the same
// way, and LINK_NO_CAPTURE is the link this module already builds on both ends in `enter_carry`.

extern "C" {
    /// `app::DamageTransactorImpl::calc_reaction_frame(float)`, CALLED rather than reimplemented.
    ///
    /// It is exported from `main` -- `_ZN3app20DamageTransactorImpl19calc_reaction_frameEf` at
    /// 0x404ec0, 98 bytes -- and `lua2cpp_donkey.nro` reaches it through a PLT stub at 0x71001209f0,
    /// so DK's call and this one land on the same code. skyline-smash ships no binding for it, hence
    /// the declaration.
    ///
    /// IT IS STATIC, which the disassembly says even though the mangling cannot: the first thing it
    /// does is `mov v8.16b, v0.16b` to preserve the incoming float, and the `x0` it works through is
    /// a singleton fetched from a GOT slot, not an incoming `this`. It looks up two global params by
    /// hash40 (0x10eb42a0a3 and 0x10e33b9cd2), multiplies the argument by them and clamps with
    /// `fcmp s8, s0; fcsel s0, s0, s8, mi` -- exactly the kind of thing that must not be retyped by
    /// hand here, because neither of those two hashes is in any label list this project has.
    #[link_name = "\u{1}_ZN3app20DamageTransactorImpl19calc_reaction_frameEf"]
    fn calc_reaction_frame(reaction: f32) -> f32;
}

/// `damage_info["owner_object_id_"]` -- who owns the hitbox that connected.
///
/// The literal is the one in the binary, at the `operator[](Hash40)` on 0x7100004280, and
/// `tools/luaconst --hashdict` names it: the top byte 0x10 says a 16-character string, and
/// `owner_object_id_` is 16 characters with crc32 0xd723eebb. The trailing underscore is
/// Nintendo's C++ member-name convention -- the L2C damage table is keyed by the struct's own
/// field names, which is also why it is not in ParamLabels.csv.
const DAMAGE_OWNER_OBJECT_ID: u64 = 0x10d723eebb;
/// `damage_info["reaction_max_"]`, the value fed to `calc_reaction_frame`. 13 characters, crc32
/// 0xc56470f9, same convention.
const DAMAGE_REACTION_MAX: u64 = 0xdc56470f9;

/// DK's shared carry `check_dmg`, on all ten of his carry statuses.
///
/// The param hashes are `battle_object` 0xd8ddb421d, `damage_level1` 0xd14025cb6, `damage_level2`
/// 0xd8d0b0d0c and `damage_level3` 0xdfa0c3d9a, all confirmed in
/// `vendor/refs/param-labels/ParamLabels.csv`.
/// One line the FIRST time this runs in a given status, and it is the whole point of the line.
///
/// `sv_get_status_func` told the selftest that none of the ten CheckDamage registrations had taken.
/// That reading cannot be trusted: the same probe reported SHOULDER_JUMP_SQUAT_B (0x203) and
/// SHOULDER_JUMP (0x204) absent in a log that contains eleven transitions THROUGH them, so the
/// statuses were dispatching while the table said they did not exist.
///
/// This function was silent, so its absence from that log proved nothing either. Now it is not.
/// If the registration took, one line appears the first time Pikachu is hit while carrying; if it
/// did not, the line never appears. Unlike asking the table, that cannot lie -- the evidence IS
/// the function having run.
static mut CHECK_DMG_LOGGED: [i32; 8] = [-1; 8];

unsafe extern "C" fn shoulder_check_damage(
    fighter: &mut L2CFighterCommon,
    damage_info: &L2CValue,
) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    let status = StatusModule::status_kind(boma);
    if entry < 8 && CHECK_DMG_LOGGED[entry] != status {
        CHECK_DMG_LOGGED[entry] = status;
        crate::telemetry::sink::diag(format!(
            "[rat] CARRY p{entry} check_dmg RAN in {} -- the CheckDamage line IS installed",
            crate::telemetry::probe::st(status)
        ));
    }

    // `if (L2CValue(is_linked) == L2CValue(false))` -- nobody on the shoulder, nothing to defend.
    if !LinkModule::is_linked(boma, *LINK_NO_CAPTURE) {
        return false.into();
    }

    // Damage from the fighter being carried is not the carry being broken.
    if damage_info[DAMAGE_OWNER_OBJECT_ID].get_u32()
        == LinkModule::get_node_object_id(boma, *LINK_NO_CAPTURE) as u32
    {
        return false.into();
    }

    let reaction = calc_reaction_frame(damage_info[DAMAGE_REACTION_MAX].get_f32());
    let level = if reaction
        < WorkModule::get_param_float(boma, hash40("battle_object"), hash40("damage_level1"))
    {
        *DAMAGE_LEVEL_1
    } else if reaction
        < WorkModule::get_param_float(boma, hash40("battle_object"), hash40("damage_level2"))
    {
        *DAMAGE_LEVEL_2
    } else if reaction
        < WorkModule::get_param_float(boma, hash40("battle_object"), hash40("damage_level3"))
    {
        *DAMAGE_LEVEL_3
    } else {
        *DAMAGE_LEVEL_FLY
    };

    if level < *DAMAGE_LEVEL_FLY {
        return true.into();
    }
    if ItemModule::is_have_item(boma, 0) {
        ItemModule::drop_item(boma, 90.0, 0.0, 0);
    }
    false.into()
}

/// Called from ../cargo when the grab lands, to hand the carry over.
pub unsafe fn begin(fighter: &mut L2CFighterCommon, victim: u32) {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    VICTIM[entry] = victim;
    CARRY_FRAMES[entry] = 0;
    // OURS NOW. The engine releases them when its own THROW ends, so nothing downstream may ask
    // it whether the carry is still live -- see `still_held` and crate::victim.
    crate::victim::hold(entry, victim);
    crate::victim::untrace(entry);
    apply_lift_param(boma, entry, true);
    StatusModule::change_status_request_from_script(
        boma, RAT_STATUS_KIND_SHOULDER_START, false
    );
}

pub fn install() {
    // `Init` AND `Exit` ARE REGISTERED NOW, which is where DK's carry actually lives. See
    // `docs/the-carry.md`: his eleven carry statuses share one `EXIT_STATUS` and his lift setup is
    // an `INIT_STATUS`, and this module previously had ELEVEN `Main` and TEN `Pre` hooks and none
    // of these. The bodies were already right; only their line was wrong.
    crate::charaslot::agent("pikachu")
        .status(Init, RAT_STATUS_KIND_SHOULDER_START,   shoulder_start_init)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_START,   shoulder_start_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_START,   shoulder_start_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_START,   shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_WAIT,    shoulder_wait_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_WAIT,    shoulder_wait_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_WAIT,    shoulder_exit)
        .status(Init, RAT_STATUS_KIND_SHOULDER_WALK,    shoulder_walk_init)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_WALK,    shoulder_walk_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_WALK,    shoulder_walk_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_WALK,    shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_TURN,    shoulder_turn_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_TURN,    shoulder_turn_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_TURN,    shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_FALL,    shoulder_fall_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_FALL,    shoulder_fall_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_FALL,    shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_LANDING, shoulder_landing_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_LANDING, shoulder_landing_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_LANDING, shoulder_exit)
        .status(Exec, RAT_STATUS_KIND_SHOULDER_WALK,    shoulder_walk_exec)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT,   shoulder_jump_squat_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT,   shoulder_jump_squat_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT,   shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B, shoulder_jump_squat_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B, shoulder_jump_squat_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B, shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_JUMP,    shoulder_jump_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_JUMP,    shoulder_jump_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_JUMP,    shoulder_exit)
        .status(Pre,  RAT_STATUS_KIND_SHOULDER_PASS,    shoulder_pass_pre)
        .status(Main, RAT_STATUS_KIND_SHOULDER_PASS,    shoulder_pass_main)
        .status(Exit, RAT_STATUS_KIND_SHOULDER_PASS,    shoulder_exit)
        // DK's ONE SHARED check_dmg, ON HIS TEN. SHOULDER_END is not among them because it is
        // not among his -- see the statusmap quoted above `shoulder_check_damage`.
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_START,      shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_WAIT,       shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_WALK,       shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_TURN,       shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT, shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B, shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_JUMP,       shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_FALL,       shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_LANDING,    shoulder_check_damage)
        .status(CheckDamage, RAT_STATUS_KIND_SHOULDER_PASS,       shoulder_check_damage)
        .status(Init, RAT_STATUS_KIND_THROW_F_F, throw_init)
        .status(Pre,  RAT_STATUS_KIND_THROW_F_F,  throw_ff_pre)
        .status(Main, RAT_STATUS_KIND_THROW_F_F,  throw_ff_main)
        .status(Exit, RAT_STATUS_KIND_THROW_F_F,  throw_exit)
        .status(Init, RAT_STATUS_KIND_THROW_F_B, throw_init)
        .status(Pre,  RAT_STATUS_KIND_THROW_F_B,  throw_fb_pre)
        .status(Main, RAT_STATUS_KIND_THROW_F_B,  throw_fb_main)
        .status(Exit, RAT_STATUS_KIND_THROW_F_B,  throw_exit)
        .status(Init, RAT_STATUS_KIND_THROW_F_HI, throw_init)
        .status(Pre,  RAT_STATUS_KIND_THROW_F_HI, throw_fhi_pre)
        .status(Main, RAT_STATUS_KIND_THROW_F_HI, throw_fhi_main)
        .status(Exit, RAT_STATUS_KIND_THROW_F_HI, throw_exit)
        .status(Init, RAT_STATUS_KIND_THROW_F_LW, throw_init)
        .status(Pre,  RAT_STATUS_KIND_THROW_F_LW, throw_flw_pre)
        .status(Main, RAT_STATUS_KIND_THROW_F_LW, throw_flw_main)
        .status(Exit, RAT_STATUS_KIND_THROW_F_LW, throw_exit)
        .install();
}

/// DK'S OWN LIFT PARAMETERS, APPLIED BY DK'S OWN FUNCTION.
///
/// `donkey param_lifting_walk` is three 1.1x multipliers -- walk accel, walk accel add, walk speed
/// max -- and the header used to list them as NOT MODELLED with a reason that was entirely about
/// the difficulty of applying them by hand: applied once they are wiped by the next status change
/// that re-initialises the control energy from params, and applied every frame they compound, and
/// 1.1 per frame is Pikachu off the stage inside a second.
///
/// That problem is DK's too, and `main` exports his answer to it:
///
///     app::FighterSpecializer_Donkey::apply_lift_param(FighterModuleAccessor&, bool)
///
/// A `FighterModuleAccessor` is a `BattleObjectModuleAccessor` as its only member, so Pikachu's
/// accessor is one. The bool is on/off -- the only sensible reading of a one-argument setter whose
/// name is "apply", and it is called with `true` entering the carry and `false` leaving it.
///
/// IT WAS TRIED, IT WAS MEASURED, AND IT IS A NO-OP -- SO THE CALL IS GONE.
///
/// The note above argued the worst case was "it multiplies a param object Pikachu does not have,
/// which is a no-op, and the log says whether his walk speed changed". The log said:
///
///     [rat] SHOULDER p0 apply_lift_param(true); walk_speed_max 1.5750 -> 1.5750
///
/// Unchanged. So the call did nothing and removing it costs nothing -- `donkey
/// param_lifting_walk`'s three 1.1x multipliers are back to NOT MODELLED, which is where the
/// header had them and is the honest state.
///
/// AND THE ARGUMENT FOR TRYING IT HAD A HOLE THAT COST A PLAYTEST ELSEWHERE. It admitted two
/// outcomes, "works" or "no-op", and missed the third: a foreign fighter's native helper carries
/// that fighter's per-fighter ENUMERATIONS inside itself, so it can do something entirely
/// different on the host. `FighterSpecializer_Gaogaen::generate_rope` was justified the same way
/// in `whip/mod.rs` and it spawned a THUNDER JOLT, because Incineroar's rope index is Pikachu's
/// DENGEKIDAMA. `tools/check-status.sh` now refuses the whole `FighterSpecializer_<foreign>`
/// namespace in hand-written code rather than judging these one at a time.
///
/// The measurement is kept because it is the evidence, and because a future round that wants these
/// multipliers should start from "the native helper does nothing here" rather than re-deriving it.
unsafe fn apply_lift_param(boma: *mut BattleObjectModuleAccessor, entry: usize, on: bool) {
    let before = WorkModule::get_param_float(boma, smash::hash40("walk_speed_max"), 0);
    let after = WorkModule::get_param_float(boma, smash::hash40("walk_speed_max"), 0);
    crate::telemetry::sink::crumb(format!(
        "[rat] SHOULDER p{entry} apply_lift_param({on}); walk_speed_max {before:.4} -> {after:.4}"
    ));
}

/// Change status, unless this frame has already changed status too many times.
///
/// EVERY TRANSITION IN THE CARRY GOES THROUGH HERE. The carry has ten statuses that can reach
/// each other and a line callback that can re-enter it, and it froze the game with 7965 status
/// changes in a single frame. The specific cause is fixed in ../cargo, but the shape is available
/// to any pair of states whose conditions disagree by one frame -- and a freeze is the worst
/// failure this project can produce: no crash report, no log flush, no input, only a power cycle.
///
/// So the budget in `crate::victim` bounds it. Refusing a transition leaves the fighter in the
/// current status for the rest of the frame, which is always a legal state, and the log says once
/// that it happened.

// ---------------------------------------------------------------------------------------------
// DK'S OWN CARRY PROTOCOL, WHICH THIS PORT WAS NOT SPEAKING.
//
// Every status here reproduces DK's kinetics and motions, and the victim still slid off his
// shoulder with a tumble animation and then fell. The reason is not in the statuses at all -- it
// is five calls in `ShoulderStart_init` and `ShoulderStart_exit`, decompiled from
// lua2cpp_donkey.nro, that are the entire conversation between the carrier and the carried:
//
//   init:  LinkModule::send_event_nodes(boma, LINK_NO_CAPTURE, hash40("shoulder"), 0)
//          CaptureModule::set_ignore_catching(boma, true)          [via MA_MSC_SET_IGNORE_CATCHING]
//          HitModule::set_invincible_frame_global(boma,
//              get_param_int(boma, "common", "throw_invincible_frame"), false, 0)
//
//   exit:  motion = hash40("invalid")
//          if next is THROW_F_F/_B/_HI/_LW  -> motion = that throw's own motion name
//          elif next is one of the eleven carry statuses -> nothing at all
//          else -> CatchModule::catch_cut(boma, false, false); set_ignore_catching(boma, false)
//          if motion != "invalid" -> WorkModule::set_int64(boma, motion,
//                                        FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND)
//                                    set_ignore_catching(boma, false)
//
// EVERY HASH IN THAT IS CONFIRMED, not inferred: 0x8af9b3d1d is hash40("shoulder"), 0x7fb997a80
// is hash40("invalid"), and 0x9c72950bb / 0x9c04494a2 / 0xa249b58ab / 0xabaf8a0cc are
// hash40("throw_f_f"/"throw_f_b"/"throw_f_hi"/"throw_f_lw") -- the same four names this module
// already passes to `throw_main`.
//
// WHAT EACH ONE BUYS.
//
// "shoulder" is how the victim is TOLD. `CaptureWait_Loop` in lua2cpp_common.nro reads a motion
// out of work and hands it to `CaptureModule::motion`; until something names the carry, they keep
// the pose the grab gave them, which is why the playtest saw "a spinning arms animation that looks
// like an animation that would happen when mario is falling".
//
// `set_ignore_catching(true)` stops the carry being interrupted by another catch.
//
// `throw_invincible_frame` off "common" is real invincibility DK has during the lift and this port
// did not -- and it is a COMMON param, so it reads correctly off Pikachu with no help from
// src/params.
//
// `catch_cut` on the way out is the release. Leaving a carry for WAIT without it leaves the
// engine's catch bookkeeping believing the grab is still live.
// ---------------------------------------------------------------------------------------------

/// The eleven statuses DK treats as "still carrying" -- ours are ten, since his four
/// carry-jump statuses are not reproduced (see ../status.rs).
fn still_carrying(status: i32) -> bool {
    status == RAT_STATUS_KIND_SHOULDER_START
        || status == RAT_STATUS_KIND_SHOULDER_WAIT
        || status == RAT_STATUS_KIND_SHOULDER_WALK
        || status == RAT_STATUS_KIND_SHOULDER_TURN
        || status == RAT_STATUS_KIND_SHOULDER_FALL
        || status == RAT_STATUS_KIND_SHOULDER_LANDING
}

/// The victim's thrown motion for each of the four cargo throws, exactly DK's mapping.
fn throw_motion(status: i32) -> Option<&'static str> {
    if status == RAT_STATUS_KIND_THROW_F_F {
        Some("throw_f_f")
    } else if status == RAT_STATUS_KIND_THROW_F_B {
        Some("throw_f_b")
    } else if status == RAT_STATUS_KIND_THROW_F_HI {
        Some("throw_f_hi")
    } else if status == RAT_STATUS_KIND_THROW_F_LW {
        Some("throw_f_lw")
    } else {
        None
    }
}

/// `ShoulderStart_init`, call for call.
/// DK's `SHOULDER_START` `INIT_STATUS`, donkey `0x71000083e0`, as an `Init` line rather than a call
/// from `Main`.
///
/// `INIT_STATUS` RUNS BEFORE `PRE`. Running this from `Main` put the carry's setup two status
/// functions later than the engine expects it -- `IGNORE_CATCHING` and the lift invincibility were
/// not in place while `pre` and the engine's own status entry ran. That ordering is not something
/// this port gets to choose.
unsafe extern "C" fn shoulder_start_init(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    // ADOPT THE ENGINE'S OWN GRAB, BECAUSE NOTHING OF OURS PUT US HERE ANY MORE.
    //
    // `retarget_forward_throw` points `globalTable[0x45]` at this status, so `CatchCont` brings
    // Pikachu straight in from the catch -- and then `VICTIM`, the hold and the lift param, all
    // of which the old outside-the-engine interception used to set on the way past, have nobody
    // to set them. The engine still knows who is being held, which is the point of arriving this
    // way, so this asks it.
    //
    // `capture_object_id` first and `LAST_CAPTURED` second: the live answer when there is one,
    // and the id latched every frame of the grab when the engine has already moved on.
    // THE TEST IS WHETHER THE HOLD EXISTS, NOT WHETHER `VICTIM` HAPPENS TO HOLD AN ID.
    //
    // This read `!plausible(VICTIM[entry])` and that is the "mario instantly moves out of the
    // grab" from the first playtest of the native entry. `VICTIM` is STALE after a carry -- only
    // `throw_exit` clears it, and the mash-out path does not -- so the first cargo grab of a
    // session adopted correctly and every one after it saw a plausible id left over from the
    // last victim, skipped the whole block, and never called `victim::hold`. `still_held` reads
    // `victim::held`, which reads `HELD_ID`, which the previous release had cleared:
    //
    //   SHOULDER p0 victim 0x10000 is still in the engine's capture and naming us as master
    //   SHOULDER p0 apply_lift_param(false)          <- the `!still_held` bail, on frame ONE
    //   RAT_SHOULDER_START(0x1f7) 1f -> WAIT(0x0)
    //
    // The engine's own capture was fine the whole time; our bookkeeping said otherwise. `held`
    // is the thing `still_held` asks, so it is the thing this has to establish.
    if crate::victim::held(entry).is_none() {
        let live = CatchModule::capture_object_id(boma, false) as u32;
        let them = if crate::victim::plausible(live) {
            live
        } else {
            super::cargo::last_captured(entry)
        };
        if crate::victim::boma(them).is_some() {
            VICTIM[entry] = them;
            CARRY_FRAMES[entry] = 0;
            crate::victim::hold(entry, them);
            crate::victim::untrace(entry);
            apply_lift_param(boma, entry, true);
            crate::telemetry::sink::diag(format!(
                "[rat] SHOULDER p{entry} adopted the engine's grab on {them:#x} -- CatchCont \
                 brought us here, so the capture was never cut and none of it is ours to rebuild"
            ));
        } else {
            crate::telemetry::sink::diag(format!(
                "[rat] SHOULDER p{entry} entered with NO victim the engine will name \
                 (live={live:#x}) -- the carry is about to run empty"
            ));
        }
    }
    enter_carry(boma, entry);
    0.into()
}

/// THE REASON THIS FUNCTION HAS TO REBUILD ANYTHING IS ONE FRAME OF `THROW`, AND DK NEVER
/// SPENDS IT.
///
/// Native DK, traced (pt27), going from the grab into the carry:
///
///     DONKEY0 status CATCH_WAIT(0x39) -> 58(0x3a) -> 490(0x1ea)  SHOULDER_START
///     DONKEY0 st=0x3a  CatchModule::set_catch(0x50000000)        <- clearing
///     DONKEY0 st=0x1ea LinkModule::send_event_nodes(link=0, event=0x8af9b3d1d, 0)
///     mario1  st=0xc5  ControlModule::start_clatter(139, 0, 10, ...)
///
/// He NEVER ENTERS `THROW`, and he never calls `CaptureModule::capture`. The "shoulder" link
/// event alone carries the victim from the grab into SHOULDERED_DONKEY.
///
/// This port, three times in the same log:
///
///     pika0  status 60(0x3c) -> THROW(0x40)
///     pika0  st=0x40  CatchModule::catch_cut(false, false)        <- the engine tears the grab down
///     mario1 st=0x44  CaptureModule::capture(captor=0x0, ...)     <- and we rebuild it by hand
///     pika0  status THROW(0x40) -> 503(0x1f7)
///
/// `pikachu_throw_main`'s comment says "Pikachu's own throw never runs, so nothing is released".
/// It runs. The interception is on THROW's MAIN and `catch_cut` happens on the way IN, before
/// Main is reached -- so the engine's grab is already gone, the victim is already in
/// CAPTURE_CUT(0x44), and the block below has to build a replacement capture that (measured, in
/// pt26) nothing this port can call will undo. Every symptom after that point is downstream:
/// the leaked record, the blocked regrab, and the deferred-cut ladder in `crate::victim`.
///
/// THE REAL FIX IS TO NOT SPEND THAT FRAME -- to leave the grab for SHOULDER_START the way DK
/// does, out of the catch status, so the engine's own capture survives into the carry and the
/// engine's own teardown ends it. That is a change to WHERE the handoff happens, not to what it
/// does, and it wants its own round with the crash budget that a status-entry change deserves.
unsafe fn enter_carry(boma: *mut BattleObjectModuleAccessor, entry: usize) {
    MASHED_OUT[entry] = false;
    // ESTABLISH THE CAPTURE BEFORE SENDING THE EVENT, because the log said there was nothing to
    // send it to:
    //
    //     SHOULDER p0 carry start: NOTHING on LINK_NO_CAPTURE, so the native event is not sent
    //
    // Same failure the whip had, and the same fix -- see `whip/catch.rs`. The carry needs FOUR
    // things true before the victim's own status can do its job, and this had none of them:
    //
    //   1. the capture recorded, with us as master        `CaptureModule::capture`
    //   2. the link, on BOTH ends                          `LinkModule::link` twice
    //   3. the victim in the right status                  `CAPTURE_WAIT`, forced
    //   4. the captor's params answerable                  `src/params`, already true
    //
    // Then `L2CFighterCommon::status_CaptureWait` (common 0x71000b1150) takes over and does what
    // no port-side code should: `start_clatter_motion_rate`, the model constraint, and the escape
    // to `CAPTURE_CUT` via the `FIGHTER_STATUS_TRANSITION_TERM_ID_CAPTURE_CUT` term that
    // `CaptureWaitCommon` (0x71000b1980) tests every frame.
    //
    // `docs/the-recording.md` is the acceptance test for this: the real carry shows
    // `mario1 CaptureModule::motion(hash40("capture_pulled"))` then `capture_wait` every frame,
    // both logged against the VICTIM. Those are not calls to copy -- they are what the victim's
    // own status does once it is actually running.
    let them = VICTIM[entry];
    if let Some(vboma) = crate::victim::boma(them) {
        if !LinkModule::is_linked(boma, *LINK_NO_CAPTURE) {
            let me = (*boma).battle_object_id;
            CaptureModule::capture(vboma, me, *STATUS_KIND_NONE, true, 0);
            // Both ends: `Link(this, no, id)` writes only the CALLER's slot -- Ghidra on
            // main + 0x47f120. One call leaves the victim with no parent and every branch of
            // their status gated behind `is_link` does nothing.
            LinkModule::link(boma, *LINK_NO_CAPTURE, them);
            LinkModule::link(vboma, *LINK_NO_CAPTURE, me);
            // CAPTURE_WAIT, AND I BROKE THE ONE RULE THE RECORDING HAS BY CHANGING IT.
            //
            // I replaced this with FIGHTER_STATUS_KIND_SHOULDERED_DONKEY_START and it CRASHED the
            // game before the victim reached the shoulder: a Data Abort on MainThread at
            // main + 0x484da4, `ldr x8, [x25]` with x25 null, followed by `ldr x8, [x8, #0x3c8]`
            // and `blr x8` -- a virtual call through a null object inside the engine's path for
            // that status. Round 3's note called requesting those statuses "the leading suspect
            // for the freeze" and I overturned it on the strength of a status NAME and a read of
            // its script, which is generic. The script being generic does not make the engine's
            // path for it generic.
            //
            // AND THE ANSWER WAS ALREADY WRITTEN DOWN. `docs/the-recording.md` shows what the real
            // cargo does to its victim:
            //
            //     mario1  CaptureModule::motion(hash40("capture_pulled"), 0)
            //     mario1  CaptureModule::motion(hash40("capture_wait"), 0)   every frame carried
            //
            // `capture_wait` is CAPTURE_WAIT's motion. The victim of a real cargo carry is in
            // CAPTURE_WAIT, which is also why this module's own comment describes the cargo as "an
            // ordinary capture that was re-caught rather than released". That page states its own
            // precedence -- "where this page and any reasoning elsewhere in the repo disagree,
            // this page wins" -- and I disagreed with it from a symbol name.
            //
            // WHAT THE SHOULDERED_DONKEY FAMILY IS FOR IS STILL UNKNOWN, and the interesting part
            // is that reading it told me nothing useful. `status_ShoulderedDonkeyStart`
            // (0x710025b0b0) reads the VICTIM's own param_motion and changes motion;
            // `status_ShoulderedDonkey` (0x710025bf50) plays `shouldered_donkey`, starts the
            // clatter, sets a constraint offset and calls `CameraModule::set_being_carried`;
            // `exec_fix_pos_counter` (0x710025b680) decays the mash timer off the CARRIER's
            // situation kind. Nothing in any of it mentions Donkey Kong, every id it touches is a
            // `FIGHTER_STATUS_` common one, and 0xC5/0xC6 are common status kinds. By every static
            // measure it looked safe, and it crashed on the first frame.
            //
            // That is the lesson worth keeping: a status's SCRIPT being generic says nothing about
            // the engine's path into it. Left alone until something measures it rather than reads
            // it.
            crate::victim::request_status(
                vboma,
                *FIGHTER_STATUS_KIND_CAPTURE_WAIT,
                "cargo carry start",
            );
            crate::telemetry::sink::diag(format!(
                "[rat] SHOULDER p{entry} established capture on {them:#x}: is_capture={} \
                 their_is_link={} their_st={:#x}",
                CaptureModule::is_capture(vboma),
                LinkModule::is_link(vboma, *LINK_NO_CAPTURE),
                StatusModule::status_kind(vboma)
            ));
        }
    }

    if linked_victim(boma, entry, "carry start") {
        LinkModule::send_event_nodes(boma, *LINK_NO_CAPTURE, Hash40::new("shoulder"), 0);
    }
    CaptureModule::set_ignore_catching(boma, true);
    // "common" is every fighter's own param object, so this is Pikachu's number and not
    // Donkey Kong's -- which is correct: it is how long HE is invincible for while lifting.
    let frames = WorkModule::get_param_int(boma, hash40("common"), hash40("throw_invincible_frame"));
    HitModule::set_invincible_frame_global(boma, frames, false, 0);
    crate::telemetry::sink::diag(format!(
        "[rat] SHOULDER p{entry} carry protocol: sent \"shoulder\" to LINK_NO_CAPTURE, \
         ignore_catching on, {frames}f invincible"
    ));
}

/// `ShoulderStart_exit`, call for call, for a transition to `next`.
unsafe fn leave_carry(boma: *mut BattleObjectModuleAccessor, entry: usize, next: i32) {
    if let Some(motion) = throw_motion(next) {
        WorkModule::set_int64(
            boma,
            Hash40::new(motion).hash as u64,
            *FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND,
        );
        CaptureModule::set_ignore_catching(boma, false);
        crate::telemetry::sink::diag(format!(
            "[rat] SHOULDER p{entry} carry protocol: throwing, victim motion {motion}"
        ));
        return;
    }
    if still_carrying(next) {
        return;
    }
    // `catch_cut` and `set_ignore_catching(false)` are DK's two lines here; the unlink is ours to
    // undo because the link was ours to make. See `crate::victim::drop_capture`.
    crate::victim::drop_capture(entry, "carry released");
}

/// `carry_change` for the transitions DK makes with `change_status(kind, TRUE)`.
///
/// THE SECOND ARGUMENT TO `change_status` IS NOT ALWAYS FALSE, AND THIS PORT PASSED FALSE FOR ALL
/// OF THEM. Its meaning is not established here -- `L2CFighterBase::change_status` (common
/// 0x710000a1e0) does nothing but forward it to whatever callable sits in `globalTable[0x10]`, so
/// the semantics are in the engine and out of reach of this repo's tooling. skyline-smash calls
/// it `arg2` and so does this comment.
///
/// What IS established is every value DK passes, read off his binary one `mov w1` at a time:
///
///     ShoulderWait  -> PASS true   TURN true   WALK true   FALL false
///     ShoulderWalk  -> PASS true   WAIT true   FALL false
///     ShoulderTurn  -> FALL false  WAIT false
///     ShoulderFall  -> LANDING false
///     ShoulderLand  -> FALL false  WAIT false
///     ShoulderJump  -> FALL false
///     JumpSquat     -> JUMP false  FALL false
///     jump helper   -> JUMP_SQUAT true   JUMP_SQUAT_B true
///     throw helper  -> THROW_F_F/_B/_HI/_LW true
///
/// The pattern that falls out is that `true` goes with a transition the PLAYER asked for this
/// frame -- a stick crossing a threshold, a button -- and `false` with one the world or the
/// animation forced: a situation change, a motion ending. Walk -> Wait is `true` because the stick
/// dropping below `walk_stick_x` is still an input; Turn -> Wait is `false` because it is the turn
/// animation finishing. That reading is a guess and the values are not: the values are copied.
///
/// The port's own substituted transitions -- `victim lost -> WAIT` and the end of a throw -- have
/// no counterpart in DK and keep `false`.
unsafe fn carry_change_input(
    fighter: &mut L2CFighterCommon,
    entry: usize,
    next: i32,
    why: &str,
) -> L2CValue {
    if !crate::victim::allow_shift(entry, why) {
        return 0.into();
    }
    fighter.change_status(next.into(), true.into());
    1.into()
}

unsafe fn carry_change(fighter: &mut L2CFighterCommon, entry: usize, next: i32, why: &str) -> L2CValue {
    if !crate::victim::allow_shift(entry, why) {
        return 0.into();
    }
    let next = if MASHED_OUT[entry] {
        MASHED_OUT[entry] = false;
        *FIGHTER_STATUS_KIND_CATCH_CUT
    } else {
        next
    };
    // `leave_carry` USED TO BE CALLED HERE, and the reasoning for that was wrong in one specific
    // way. The old comment said: "DK does this in the status EXIT line, which smashline supports --
    // but every one of these transitions already funnels through here, and one place that knows
    // both the old and the new status is easier to keep honest than ten registered exits."
    //
    // "Every one of these transitions" is only true of the transitions THE PORT DRIVES. Getting
    // hit, being grabbed, dying, falling off the stage -- the engine changes status without ever
    // passing through `carry_change`, and the teardown then never ran at all: the victim stayed
    // attached and `CATCH_WAIT_WORK_INT_MOTION_KIND` was never written. DK's `EXIT_STATUS` at
    // `0x7100004df0` runs on EVERY exit, which is the entire reason it is an exit line and not a
    // call at the top of each transition.
    //
    // It is now registered as `Exit` on all six statuses (see `install`), so it covers this
    // transition too -- calling it here as well would run the teardown twice.
    fighter.change_status(next.into(), false.into());
    1.into()
}

/// DK's shared `SHOULDER_*` `EXIT_STATUS`, gaogaen -- no, donkey `0x7100004df0`, registered on all
/// eleven of his carry statuses and now on all six of ours.
///
/// IT DECIDES BY THE STATUS BEING ENTERED, read from `global_table[0xb]`:
///
///   * one of the four `THROW_F_*` -> write that throw's motion into
///     `FIGHTER_STATUS_CATCH_WAIT_WORK_INT_MOTION_KIND`, which is the work id the port's own
///     `pikachu_throw_main` already reads back
///   * another `SHOULDER_*` -> do nothing; the carry continues and there is nothing to tear down
///   * anything else -> the carry is being lost, so write `invalid`
///
/// `leave_carry` already reproduced this body call for call. All that was wrong was where it ran.
unsafe extern "C" fn shoulder_exit(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let entry = entry_of(boma);
    // `global_table[0xb]` is the incoming status. `specialhi` already reads it this way.
    let next = fighter.global_table[0xb].get_i32();
    if is_carry_status(next) {
        // Still carrying: DK's helper jumps straight past the teardown for this case -- but not
        // past his throw branch. Into a cargo throw his exit writes the throw's motion into
        // CATCH_WAIT_WORK_INT_MOTION_KIND and clears ignore_catching, and `leave_carry` has
        // always transcribed that; this early return was skipping it (2026-10-20, DK donor
        // audit), so ignore_catching stayed on until `throw_exit`.
        if throw_motion(next).is_some() {
            leave_carry(boma, entry, next);
        }
        return 0.into();
    }
    leave_carry(boma, entry, next);
    0.into()
}

/// The statuses that mean "still carrying", so `shoulder_exit` can tell a carry-to-carry
/// transition from losing the carry. DK tests all eleven of his, in the order his exit lists them;
/// this is now all ten of ours plus the four throws he also allows through.
/// Is this one of the statuses in which Pikachu is holding somebody on his shoulder?
///
/// THE FOUR THROWS COUNT, AND LEAVING THEM OUT WAS THE BACK THROW BUG. `shoulder_exit` releases
/// the victim unless the NEXT status is a carry, so with `THROW_F_*` missing from this list the
/// release fired on the way INTO the throw -- "pikachu just immediately lets go of the opponent
/// and runs in that direction". A cargo throw is the last frame of the carry, not the first frame
/// after it; the victim has to still be held when the throw's own script runs, and `throw_exit` is
/// what finally cuts them loose (DK's `ThrowFF_exit` is literally that one `catch_cut` line).
///
/// ONE LIST, because there were two: `in_throw_context` kept its own copy that DID list the
/// four throws while this one did not -- the exact drift `tools/check-lists.sh` exists for. That
/// copy is gone; `in_throw_context` calls this.
fn is_carry_status(kind: i32) -> bool {
    kind == RAT_STATUS_KIND_SHOULDER_START
        || kind == RAT_STATUS_KIND_SHOULDER_WAIT
        || kind == RAT_STATUS_KIND_SHOULDER_WALK
        || kind == RAT_STATUS_KIND_SHOULDER_TURN
        || kind == RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT
        || kind == RAT_STATUS_KIND_SHOULDER_JUMP_SQUAT_B
        || kind == RAT_STATUS_KIND_SHOULDER_JUMP
        || kind == RAT_STATUS_KIND_SHOULDER_FALL
        || kind == RAT_STATUS_KIND_SHOULDER_LANDING
        || kind == RAT_STATUS_KIND_SHOULDER_PASS
        || kind == RAT_STATUS_KIND_THROW_F_F
        || kind == RAT_STATUS_KIND_THROW_F_B
        || kind == RAT_STATUS_KIND_THROW_F_HI
        || kind == RAT_STATUS_KIND_THROW_F_LW
}

/// Is there actually a fighter on the capture link, and says so once per carry.
///
/// THIS GUARD IS A DEVIATION FROM THE SOURCE, ON PURPOSE, AND IT COST A CRASH. Donkey Kong's
/// `ShoulderStart_init` and `ThrowF*_init` send their events with no check at all, because for him
/// the link is guaranteed: he only ever reaches those statuses out of a catch that connected. This
/// port reaches them out of a hand-detected grab, and the measurement says the link is not there:
///
///   [rat] VICTIM p0 cargo: status=0x44 captured=false master=0x50000000 clatter=65.0
///
/// `captured=false`, `master=BATTLE_OBJECT_ID_INVALID`, and status 0x44 is CAPTURE_CUT.
///
/// `LinkModule::send_event_nodes_throw` with nothing on the link is what crashed the throw -- a
/// Data Abort at fault address 0 on MainThread, no plugin frame in the backtrace, faulting at
/// `cross2 + 0x3e614c`:
///
///     ldrh w9,  [x28, #0x28]
///     ldr  x10, [x19, #0x18]      <- the array base, null
///     madd x9, x9, x22, x10       <- x22 = 0x2d0, the stride
///     ldrb w8,  [x28, #0x2a]
///     add  x8, x9, x8, lsl #3
///     ldr  x0, [x8, #0x30]        <- the fault
///
/// an engine table indexed off a null base. The event is delivered by walking the link's nodes,
/// and there were none.
///
/// ADR 0004 is exactly this rule: engine code may not be handed something it assumes the source
/// fighter has. The precondition Donkey Kong gets for free has to be checked here.
unsafe fn linked_victim(boma: *mut BattleObjectModuleAccessor, entry: usize, who: &str) -> bool {
    let linked = LinkModule::is_linked(boma, *LINK_NO_CAPTURE);
    if !linked {
        crate::telemetry::sink::crumb(format!(
            "[rat] SHOULDER p{entry} {who}: NOTHING on LINK_NO_CAPTURE, so the native event is \
             not sent -- the engine is not holding this victim for us"
        ));
    }
    linked
}

/// Point the engine's own forward throw at the carry, the way Donkey Kong's points at his.
///
/// THIS IS THE EXACT MECHANISM, READ OUT OF THE GAME RATHER THAN INFERRED, and it is the reason
/// `lua2cpp_common.nro` was decompiled in full. `L2CFighterCommon::CatchCont` (common
/// `0x71000ca4d0`) is what a fighter in a catch status runs every frame to decide whether a throw
/// was input, and its four branches end like this:
///
///     globalTable[0x21] & FIGHTER_PAD_CMD_CAT2_FLAG_THROW_B   -> change_status(globalTable[0x46])
///     globalTable[0x21] & FIGHTER_PAD_CMD_CAT2_FLAG_THROW_HI  -> change_status(globalTable[0x47])
///     globalTable[0x21] & FIGHTER_PAD_CMD_CAT2_FLAG_THROW_LW  -> change_status(globalTable[0x48])
///     globalTable[0x21] & FIGHTER_PAD_CMD_CAT2_FLAG_THROW_F   -> change_status(globalTable[0x45])
///
/// **The destination is not a constant. It is a slot.** `0x45` through `0x48` are the four throw
/// statuses, per fighter, and Donkey Kong's `0x45` holds `SHOULDER_START`. That is the whole of
/// how he reaches the carry without passing through `THROW`, and why he never has to re-establish
/// anything: the engine's grab is untouched because nothing tore it down.
///
/// WHAT THIS REPLACES. Five rounds of intercepting the throw from the outside:
///
///   * `motion == throw_f && is_end` -- fired after Pikachu's throw had completed
///   * `pikachu_throw_main`, on THROW's Main -- `catch_cut` runs on the way IN, before Main
///   * `pikachu_catch_wait_main`, on CATCH_WAIT's Main -- and MAIN RUNS ONCE, AT STATUS ENTRY,
///     before the player has pressed anything. `CatchCont` is reached from the status's main
///     LOOP, every frame. That is why pt29 has zero interceptions and two throws.
///
/// Each of those was a way of racing the engine to a decision the engine was always going to
/// make. This does not race it: it tells the engine the answer.
///
/// SET EVERY FRAME rather than once. The table is the fighter's own and
/// `sub_set_fighter_common_table` repopulates it, so a single write at boot is a write that
/// something else may undo at a moment nothing observes. One assignment per frame cannot drift.
/// ON A PIKACHU ONLY, AND LEAVING THAT OUT CRASHED SOMEBODY ELSE'S GAME.
///
/// This runs from `telemetry::pikachu_telemetry`, which is a `Main` LINE callback -- and that
/// callback is installed on `SOURCE_AGENTS` as well as on Pikachu, so the real Donkey Kong,
/// Incineroar, Game & Watch and Piranha Plant all run it. With no guard, every frame of a native
/// DK match wrote `RAT_STATUS_KIND_SHOULDER_START` -- 0x1F7, a status kind that exists only on
/// THIS Pikachu -- into HIS `globalTable[0x45]`. His own SHOULDER_START is 0x1EA.
///
/// So native DK's forward cargo throw sent him to a status he has no scripts for. Playtest:
/// "I went to play native dk and the game crashed when I tried to cargo throw a mario", and the
/// log says it outright, two lines apart:
///
///     [rat] CARGO globalTable[0x45] now points the forward throw at SHOULDER_START (0x1f7)
///     [rat] TRACE DONKEY0 st=0x1f7 mot=0xa02480224 LinkModule::send_event_nodes_throw(...)
///
/// `DONKEY0 st=0x1f7`. The line that was meant to prove the mechanism works is the line that
/// proves it fired on the wrong fighter.
///
/// THE GENERAL RULE THIS BREAKS, worth stating because the per-frame hook has fifteen other calls
/// in it: everything else there is keyed by ENTRY and reads or writes only this plugin's own
/// statics, which are per-entry and therefore private to whoever is at that entry. This one wrote
/// into the ENGINE'S table. A shared callback may only touch shared state through a guard.

/// Is this fighter somewhere those four slots are the throw destinations?
///
/// `CATCH`(55) through `THROW`(64) is the engine's own contiguous catch family -- that is where
/// `CatchCont` reads the slots and so the only vanilla context where writing them means anything.
unsafe fn in_throw_context(boma: *mut BattleObjectModuleAccessor) -> bool {
    let st = StatusModule::status_kind(boma);
    (st >= *FIGHTER_STATUS_KIND_CATCH && st <= *FIGHTER_STATUS_KIND_THROW)
        || is_carry_status(st)
}

/// What the engine's four THROW DESTINATION slots actually hold during a grab.
///
/// THE HYPOTHESIS THIS EXISTS TO TEST, and the first one that explains the reported symptom.
/// `globalTable[0x45]` is the forward-throw destination and `retarget_forward_throw` points it at
/// SHOULDER_START; `[0x46]`, `[0x47]` and `[0x48]` are back, up and down, and this module USED to
/// write all three until they were removed on 2026-10-17 for zeroing a GOT slot and crashing the
/// game on air damage. Removing them was right. What was never checked is what they hold now.
///
/// If `[0x46]` is 0, then back+A in an ordinary grab is `change_status(0)` -- which is WAIT. The
/// capture measured on 2026-10-18 has four grabs out of six running
/// `CATCH_WAIT -> WAIT` after ten to twenty frames with no THROW status anywhere, and the playtest
/// describes it from the other side as "3%, immediately drop the opponent and run left".
///
/// Printed once per grab rather than per frame: these slots are set up when the status is entered,
/// so one reading per CATCH_WAIT says everything a hundred would.
static mut DEST_LOGGED: [bool; 8] = [false; 8];

pub unsafe fn log_throw_destinations(fighter: &mut L2CFighterCommon) {
    if !CARRY_PROBE {
        return;
    }
    let boma = fighter.module_accessor;
    let st = StatusModule::status_kind(boma);
    let entry = entry_of(boma);
    if st != *FIGHTER_STATUS_KIND_CATCH_WAIT {
        DEST_LOGGED[entry] = false;
        return;
    }
    if DEST_LOGGED[entry] {
        return;
    }
    DEST_LOGGED[entry] = true;
    crate::telemetry::sink::diag(format!(
        "[rat] CATCHDEST p{entry} throw destinations: f=[0x45]={:#x} b=[0x46]={:#x}          hi=[0x47]={:#x} lw=[0x48]={:#x}  (THROW={:#x}, SHOULDER_START={:#x}; a ZERO is a          change_status(0) straight to WAIT, which is the dropped grab)",
        fighter.global_table[0x45].get_i32(),
        fighter.global_table[0x46].get_i32(),
        fighter.global_table[0x47].get_i32(),
        fighter.global_table[0x48].get_i32(),
        *FIGHTER_STATUS_KIND_THROW,
        RAT_STATUS_KIND_SHOULDER_START,
    ));
}

/// The size of one value in the ENGINE's table storage -- NOT `size_of::<L2CValue>()`.
///
/// THIS IS THE ROOT CAUSE OF THE DROPPED BACK THROW AND OF THE AIR-DAMAGE CRASH BEFORE IT, and it
/// is one fact about smash-rs: its `L2CValue` is
///
///     #[repr(C)] struct L2CValue { val_type: u32, unk1: u32, inner: u64-union, unk2: u8 }
///
/// which pads to TWENTY-FOUR bytes. `unk2` is commented "for enforcing X8 AArch64 struct
/// behavior": it exists to push the struct past 16 bytes so AArch64 passes and returns it
/// indirectly, matching the C++ ABI for a type with a destructor. It is a calling-convention hack,
/// and the engine's own L2CValue is the first SIXTEEN bytes of it. Tables store values at a
/// 16-byte stride.
///
/// So `fighter.global_table[0x45] = L2CValue::new_int(x)` -- which `index_int_mut` correctly
/// points at slot 0x45 -- then writes 24 bytes there, and the last eight land on the type field of
/// slot 0x46. Measured 2026-10-18 on all eight grabs of a session:
///
///     f=[0x45]=0x1f7  b=[0x46]=0x0  hi=[0x47]=0x40  lw=[0x48]=0x40
///
/// `global_fighter_init` sets all four to FIGHTER_STATUS_KIND_THROW (0x40). This plugin writes
/// only 0x45. The one slot after it is the one that is zero, and the engine's own `CatchCont`
/// reads it for the back throw -- `change_status(globalTable[0x46])`, line 141 of its decomp --
/// so back+A in a grab was `change_status(0)`, which is WAIT: "3%, immediately drop the opponent
/// and run left". The earlier crash is the same overrun three slots further on, when this module
/// still wrote 0x46..0x48 and the last write ran off the end of the table into a GOT pointer.
const ENGINE_SLOT_BYTES: usize = 16;

/// Writes one value into an engine table slot WITHOUT touching the next one.
///
/// Copies exactly `ENGINE_SLOT_BYTES`, which is the engine's own layout, instead of letting Rust
/// assign a 24-byte struct into a 16-byte slot. Use this for EVERY write into a table the engine
/// owns; gate 4p fails on a plain `table[i] = L2CValue` anywhere in the plugin.
unsafe fn set_table_slot(slot: &mut L2CValue, value: L2CValue) {
    std::ptr::copy_nonoverlapping(
        &value as *const L2CValue as *const u8,
        slot as *mut L2CValue as *mut u8,
        ENGINE_SLOT_BYTES,
    );
}

pub unsafe fn retarget_forward_throw(fighter: &mut L2CFighterCommon) {
    const CONT_THROW_F: i32 = 0x45;
    // SCOPED TO A CATCH OR CARRY. See `is_carry_status` -- running this in every status is what
    // crashed the game on being hit.
    if !in_throw_context(fighter.module_accessor) {
        return;
    }
    if smash::app::utility::get_kind(&mut *fighter.module_accessor) != *FIGHTER_KIND_PIKACHU {
        return;
    }
    if fighter.global_table[CONT_THROW_F].get_i32() != RAT_STATUS_KIND_SHOULDER_START {
        set_table_slot(
            &mut fighter.global_table[CONT_THROW_F],
            L2CValue::new_int(RAT_STATUS_KIND_SHOULDER_START as u64),
        );
        crate::telemetry::sink::diag(format!(
            "[rat] CARGO globalTable[0x45] now points the forward throw at SHOULDER_START \
             ({RAT_STATUS_KIND_SHOULDER_START:#x}) -- the engine's own CatchCont will make the \
             transition, so THROW is never entered and the grab is never cut"
        ));
    }
    // THE OTHER THREE SLOTS USED TO BE HELD TO `THROW` HERE. REMOVED 2026-10-17.
    //
    // WHAT IS ACTUALLY KNOWN, because the first version of this note overstated it.
    // `globalTable[0x45]` IS the forward-throw destination: handbook/grabs-and-victims.md records
    // DK's own code putting `SHOULDER_START` there, measured rather than inferred, and the write
    // above is kept for exactly that reason. That `[0x46..0x48]` are the b/hi/lw destinations was
    // an INFERENCE from `[0x45]`, by adjacency, and it was never checked against anything.
    //
    // THREE THINGS SAY THE INFERENCE WAS WRONG. `CatchCont` in vendor/decomp/common dispatches on
    // `FIGHTER_STATUS_TRANSITION_TERM_ID_CONT_THROW_F/B/HI/LW`, which are 0x1e00006b..0x1e00006e
    // -- transition terms, a different mechanism from a table slot, and the relationship between
    // the two is not established anywhere in this repo. The block never once printed the
    // "corrected" line it existed to produce. And the back throw it was written to fix never
    // worked: `telemetry::probe::throw_frame` logged four down-throws entering THROW and not one
    // back throw.
    //
    // WHAT IT COST. Writing ints into L2C slots nobody had identified killed the game on the NEXT
    // air-damage status after any cargo throw: an Instruction Abort at PC=0 out of
    // `ftStatusUniqProcessDamageAir_init + 0x580`. That address is a `BL` to the import stub at
    // 0x52f9f0, whose GOT slot 0x8010b0 had been zeroed -- and the symbol behind it,
    // `FighterStatusDamage__get_damage_stop_motion_intp_frame`, is DEFINED inside lua2cpp_common
    // (shndx 2, value 0x13cc0), so a null there is memory corruption and never a binding failure.
    // The delay between the throw and the crash is why this looked like a damage bug for a day.
    //
    // The back throw still needs doing, through the transition term, and belongs in BACKLOG.md.

}
