// The one part of the whip that is NOT a transcription, and the reason why.
//
// ADR 0006 says the whip's statuses are transcribed from Incineroar's, and `mod.rs` does that for
// all six. This file is the exception, kept in its own file so the exception is visible rather
// than buried in a status function.
//
// INCINEROAR'S STATUS SCRIPTS DO NOT DETECT THE CATCH AT ALL. That is not a gap in the dump; it is
// a property of the code. `disasm --sym catch` over the whole gaogaen NRO finds five symbols and
// they are `sv_animcmd::CATCH`, `FT_CATCH_STOP`, `AttackModule__set_catch_only_all_impl` and two
// expression rumbles -- there is no `CatchModule__is_catch_impl` import anywhere in the module.
// `SpecialS` main clears `..._INT_BATTLE_OBJECT_ID_SWING_THROWN_FIGHTER` on entry and five later
// statuses read it back, and NOTHING IN THE NRO EVER WRITES IT.
//
// Reading the six `main_loop`s settled it from the other direction: not one of them looks for a
// victim or changes status on a catch. `0x71000239d0` (SPECIAL_S's loop) is the same generic
// skeleton as the follow-ups. So the transition from SPECIAL_S into SPECIAL_S_THROW is done by
// compiled C++ in `main`, keyed on the fighter kind, and it does not run for a Pikachu.
//
// `docs/the-recording.md` reached the same conclusion empirically: "Neither Donkey Kong nor
// Incineroar ever calls `CaptureModule::capture`." For them the engine establishes the capture from
// the catch collision and none of it passes through a hookable module function. There is therefore
// nothing to transcribe and nothing to route through -- `capture` is the only way in from a plugin,
// and it demonstrably works.
//
// So this file substitutes for exactly one thing: noticing the catch and starting the throw. Every
// consequence of the catch is still the engine's -- the victim's own status reads our
// `param_special_s`, starts the clatter, plays `capture_pulled` and then `capture_wait` every
// frame, and unlinks itself when told. None of that is reproduced here.
use {
    smash::{
        app::{lua_bind::*, *},
        lib::lua_const::*,
        lua2cpp::*,
    },
    super::state,
    crate::specials::status::*,
};

/// THE CATCH WINDOW, STRAIGHT OUT OF THE ACMD, so the port cannot catch at a time Incineroar
/// could not.
///
/// `vendor/SSBU-Dumped-Scripts/.../SpecialSStart.txt`:
///
///     frame 15  ATTACK id 0  (0 damage, size 5, angle 350, flinchless, no hitlag)
///     frame 16  ATTACK id 1  -- not a grab, and with no reaction it does not push either
///     frame 17  GrabModule::set_rebound(true)
///     frame 18  AttackModule::clear_all(); CATCH id 0; CATCH id 1
///     frame 35  grab!(GRAB_CLEAR_ALL); set_rebound(false)
///
/// So the grab is live for frames 18 to 35. (This used to call frames 15-16 "an ordinary 5% hit";
/// 5.0 is the SIZE, the damage is 0 and the box is flinchless.)
/// Looking for a victim outside that span would let the port grab where Incineroar merely hits.
const CATCH_FIRST_FRAME: f32 = 18.0;
const CATCH_LAST_FRAME: f32 = 35.0;

/// The union of the two CATCH capsules, in Pikachu's world space.
///
/// From the same ACMD, with every figure divided by Pikachu's 0.96 `scale` so it lands in the same
/// world space as his body:
///
///   id 0   size 4.166667   at (0, 8.333334, 2.0833335) .. (0, 8.333334, 8.333334)
///   id 1   size 1.5625001  at (0, 8.333334, 2.0833335) .. (0, 8.333334, 10.937501)
///
/// On `top`, Z is forward and Y is up. Their union reaches from 2.08 to 10.94 forward, with the
/// wide box covering 8.33 +/- 4.17 vertically.
const CATCH_REACH_Z: f32 = 10.937501;
const CATCH_TOP_Y: f32 = 8.333334 + 4.166667;

/// THE CATCH, AS INCINEROAR ACCEPTS IT.
///
/// When a CATCH box connects, `CaptureModule::capture` on the victim (main 0x3ede00) links them to
/// us, builds a link event -- hash40("capture") = 0x78bfea6e5, message 10 -- and sends it to the
/// captor. It completes the capture only if the captor's handler sets the record's byte +0x28. The
/// fighter's message-10 handler (main 0x635390) asks the captor's specializer first (slot 46) and
/// stops there if that answers 0. Incineroar's (main 0xaba3e0) does, in SPECIAL_S:
///
///     victim valid and holding nobody on their link 0 (is_linked)  else +0x28 = 0, refuse
///     we hold nobody on our link 0 (is_link)                       else +0x28 = 0, refuse
///     +0x30 = hash40("throw")       the node they are held on
///     +0x28 = 1                     accepted
///     change_status_request(SPECIAL_S_THROW, false)
///     SWING_THROWN_FIGHTER = the sender (+0x20)
///     link(0, sender)
///     return 0
///
/// A Pikachu's slot 46 accepts nothing in his SPECIAL_S, so the capture was refused and the port
/// made one by hand instead -- first by distance, then (10-19) one frame after the CATCH box found
/// them. This makes Incineroar's answer instead, in his place, so the capture is the engine's own:
/// same frame, held on our `throw` joint, and released the way his is (`whip_release_teardown`
/// skips `victim::drop_capture` for it -- handbook/grabs-and-victims.md: "Capture surgery is
/// correct for a hand-made capture and wrong for an engine-made one").
///
/// ONE STEP IS NOT HIS, AND THE FIRST PLAYTEST SAYS WHY (10-19). Making his
/// `change_status_request(SPECIAL_S_THROW)` here switched Pikachu's status AT ONCE, inside this
/// event: THROW's main, its first loop frame and its exit all ran before this function returned.
/// THROW's first act is his watchdog (`whip_victim_held`), and at that moment the victim was not yet
/// in SWING_GAOGAEN_CATCHED -- `CaptureModule::capture` sets their status after this handler
/// returns -- so THROW went straight to SPECIAL_S_END (Pikachu's shrug), and END's release keeps the
/// link by design, leaving the victim captured at our feet. So the transition is made from
/// `try_catch` instead, on the SPECIAL_S frame the victim is first seen in CATCHED, which is the
/// point the hand-made path always switched at. Everything else here is his.
///
/// The hand-made path (`take_captive`, `find_victim_in_range`) stays only for a game where this hook
/// does not verify.
const LINK_EVENT: usize = 0x635390;
const LINK_EVENT_HEAD: [u32; 6] = [0xfc180fec, 0x6d00abeb, 0xf90017fc, 0x6d01a3e9, 0xa90367fa, 0xa9045ff8];
/// hash40("capture").
const CAPTURE_EVENT: u64 = 0x7_8bfe_a6e5;
static mut NATIVE_CATCH: bool = false;

#[skyline::hook(offset = LINK_EVENT)]
unsafe fn fighter_link_event(fighter: *mut u8, event: *mut u8) -> u64 {
    if !fighter.is_null() && !event.is_null() && accept_capture(fighter, event) {
        // His slot answered 0, so the handler returns without its generic part.
        return 0;
    }
    if !fighter.is_null() && !event.is_null() {
        rope_events(fighter, event);
    }
    call_original!(fighter, event)
}

/// hash40s of the two rope-driven events his slot 46 (main 0xaba3e0) answers and the generic
/// handler has no case for.
const ROPE_REBOUND_TO_OWNER: u64 = 0x25_c84e_475a;
const VICTIM_CUT: u64 = 0x1e_3323_921b;

/// HIS SLOT 46'S ROPE BRANCHES (the rope build, 2026-10-20).
///
///   0x25c84e475a, from the rope's BEND at `bend_time`: in his whip statuses, open the three lariat
///   search shapes. Until this build the port opened them on its own measured release frame.
///   0x1e3323921b, from the victim cutting loose: in SPECIAL_S or THROW, if his next status is still
///   part of the whip, request CATCH_CUT on the ground or CATCH_JUMP in the air; and end the rope.
///   He also clears his two victim ints there; the port's THROW teardown does that on the way out.
unsafe fn rope_events(fighter: *mut u8, event: *mut u8) {
    let hash = *(event.add(0x10) as *const u64) & 0xff_ffff_ffff;
    if hash != ROPE_REBOUND_TO_OWNER && hash != VICTIM_CUT {
        return;
    }
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if boma.is_null()
        || utility::get_kind(&mut *boma) != *FIGHTER_KIND_PIKACHU
        || !crate::charaslot::is_rat_costume(boma)
    {
        return;
    }
    let entry = super::entry_of(boma);
    if hash == ROPE_REBOUND_TO_OWNER {
        // `place` applies his status gate itself.
        super::areas::place(boma);
        return;
    }
    let st = StatusModule::status_kind(boma);
    if st != *FIGHTER_STATUS_KIND_SPECIAL_S && st != RAT_STATUS_KIND_SPECIAL_S_THROW {
        return;
    }
    let next = StatusModule::status_kind_next(boma);
    let whip_next = next == *FIGHTER_STATUS_KIND_SPECIAL_S
        || next == RAT_STATUS_KIND_SPECIAL_S_THROW
        || next == RAT_STATUS_KIND_SPECIAL_S_SHOULDER
        || next == RAT_STATUS_KIND_SPECIAL_S_LARIAT
        || next == RAT_STATUS_KIND_SPECIAL_S_FAILURE
        || next == RAT_STATUS_KIND_SPECIAL_S_END;
    if whip_next {
        let to = if StatusModule::situation_kind(boma) == *SITUATION_KIND_GROUND {
            *FIGHTER_STATUS_KIND_CATCH_CUT
        } else {
            *FIGHTER_STATUS_KIND_CATCH_JUMP
        };
        StatusModule::change_status_request(boma, to, false);
    }
    super::rope_end(boma);
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} the victim cut loose in {st:#x} (next {next:#x}){} -- rope ended, as his slot 46 does",
        if whip_next { " -> CATCH_CUT / CATCH_JUMP" } else { "" }
    ));
}

/// Incineroar's SPECIAL_S branch of his capture answer. True when it answered (accept or refuse),
/// which is when the handler stops.
unsafe fn accept_capture(fighter: *mut u8, event: *mut u8) -> bool {
    if *(event.add(0x10) as *const u64) & 0xff_ffff_ffff != CAPTURE_EVENT {
        return false;
    }
    let boma = *(fighter.add(0x20) as *const *mut BattleObjectModuleAccessor);
    if boma.is_null()
        || utility::get_kind(&mut *boma) != *FIGHTER_KIND_PIKACHU
        || StatusModule::status_kind(boma) != *FIGHTER_STATUS_KIND_SPECIAL_S
        || !crate::charaslot::is_rat_costume(boma)
    {
        return false;
    }
    let entry = super::entry_of(boma);
    let them = *(event.add(0x20) as *const u32);
    let link = *LINK_NO_CAPTURE;
    let vb = crate::victim::boma(them);
    let fwd = vb.map_or("-".to_string(), |vb| format!(
        "{:.2}",
        (PostureModule::pos_x(vb) - PostureModule::pos_x(boma)) * PostureModule::lr(boma)
    ));
    let refused = match vb {
        Some(vb) => LinkModule::is_linked(vb, link),
        None => true,
    } || LinkModule::is_link(boma, link);
    if refused {
        *event.add(0x28) = 0;
    } else {
        *(event.add(0x30) as *mut u64) = smash::hash40("throw");
        *event.add(0x28) = 1;
        // NOT his change_status_request(SPECIAL_S_THROW) here -- see above; `try_catch` makes it.
        state::set_swing_thrown_fighter(entry, them);
        LinkModule::link(boma, link, them);
        state::set_capture_by_engine(entry, true);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} CATCH box connected with {them:#x} on motion frame {:.0} at fwd={fwd} -- {}",
        MotionModule::frame(boma),
        if refused { "refused, as his handler refuses" } else { "accepted, as his handler accepts: engine capture on throw; THROW once they are CATCHED" }
    ));
    true
}

pub fn install() {
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let code = (text + LINK_EVENT) as *const u32;
        let got: Vec<u32> = (0..LINK_EVENT_HEAD.len()).map(|i| *code.add(i)).collect();
        if got.as_slice() != LINK_EVENT_HEAD {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP native catch not installed: main+{LINK_EVENT:#x} is {got:08x?}, 13.0.5 has \
                 {LINK_EVENT_HEAD:08x?} -- the whip falls back to its hand-made catch"
            ));
            return;
        }
        skyline::install_hook!(fighter_link_event);
        NATIVE_CATCH = true;
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP native catch armed at main+{LINK_EVENT:#x}: the CATCH boxes' captures are accepted as Incineroar accepts them"
        ));
    }
}

/// The fighter the engine put in our grab, and how we know.
///
/// TWO SIGNALS, BECAUSE THE ENGINE GIVES HALF AN ANSWER. The capture link without the status means
/// it caught them but left them in their own status; the status without the link means it moved
/// them without recording a master. The port has to cope with either.
unsafe fn find_caught_victim(
    boma: *mut BattleObjectModuleAccessor,
) -> Option<(u32, *mut BattleObjectModuleAccessor)> {
    let me = (*boma).battle_object_id;
    for (id, vboma) in crate::victim::others(me) {
        let st = StatusModule::status_kind(vboma);
        // The macro's own target status, which is the reliable signal: `macros::CATCH` takes the
        // victim's status as an argument and this moveset's ACMD passes SWING_GAOGAEN_CATCHED.
        if st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED {
            return Some((id, vboma));
        }
        if CaptureModule::is_capture(vboma) && CaptureModule::catch_object_id(vboma) as u32 == me {
            // AND THIS TEST, ALONE, IS ALSO THE STALE-RECORD TEST -- WHICH IS WHY IT NEEDS THE
            // SECOND HALF.
            //
            // "The engine believes this fighter is captured and names us as the captor" is exactly
            // what an unreleased whip leaves behind, so before the release was fixed this adopted
            // a victim who was standing in an ordinary status and had not been caught at all. Five
            // times across pt21 and pt22, and the move collapsed on the spot every time:
            //
            //   WHIP p0 ENGINE caught 0x10000 -- adopting, no port-side claim
            //   VICTIM p0 whip: status=0x1f captured=true master=0x0
            //   MOVE p0 side-B whip: SPECIAL_S 17f -> RAT_SPECIAL_S_THROW 1f -> ..._END 45f -> WAIT
            //
            // 0x1f is not a whip status and not a capture status. That is the reported "after one
            // hit alolan whip the next attempted alolan whip stops short of the opponent no matter
            // what", and the root cause was the dead `End` line rather than anything here -- but a
            // test that cannot tell a fresh catch from a leaked record should not be the one
            // deciding, so it now has to agree with the victim's status too.
            //
            // REFUSING IS LOGGED, because a stale record reaching here again means the release
            // regressed and this is where it would be visible first.
            if st == *FIGHTER_STATUS_KIND_CAPTURE_WAIT
                || st == *FIGHTER_STATUS_KIND_CAPTURE_PULLED
                || st == *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED
            {
                return Some((id, vboma));
            }
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP {id:#x} is flagged captured by us but is in {} -- a leaked capture \
                 record, NOT adopting it as a catch",
                crate::telemetry::probe::st(st)
            ));
        }
    }
    None
}

/// Whoever is standing inside the catch capsules, ignoring whether the engine noticed.
///
/// THE LAST RESORT, AND IT IS ONLY REACHED IF THE ENGINE DECLINES THE CATCH ENTIRELY. A CATCH
/// collision belongs to the fighter that created it, and there is no guarantee the engine links one
/// created by a Pikachu running Incineroar's script -- the native handler checks the fighter kind.
/// If it does link, `find_caught_victim` sees it and this is never called.
///
/// It deliberately does NOT take someone another fighter is already holding, or anyone in a state a
/// grab could not take.
unsafe fn find_victim_in_range(
    boma: *mut BattleObjectModuleAccessor,
) -> Option<(u32, *mut BattleObjectModuleAccessor)> {
    let lr = PostureModule::lr(boma);
    let (mx, my) = (PostureModule::pos_x(boma), PostureModule::pos_y(boma));
    let mut best: Option<(f32, u32, *mut BattleObjectModuleAccessor)> = None;
    for (id, vboma) in crate::victim::others((*boma).battle_object_id) {
        if CaptureModule::is_capture(vboma) {
            continue;
        }
        let st = StatusModule::status_kind(vboma);
        if st == *FIGHTER_STATUS_KIND_DEAD
            || st == *FIGHTER_STATUS_KIND_REBIRTH
            || st == *FIGHTER_STATUS_KIND_ENTRY
        {
            continue;
        }
        let forward = (PostureModule::pos_x(vboma) - mx) * lr;
        let dy = PostureModule::pos_y(vboma) - my;
        if forward < 0.0 || forward > CATCH_REACH_Z || dy < -CATCH_TOP_Y || dy > CATCH_TOP_Y {
            continue;
        }
        if best.map(|(d, _, _)| forward < d).unwrap_or(true) {
            best = Some((forward, id, vboma));
        }
    }
    best.map(|(_, id, vboma)| (id, vboma))
}

/// Claims the victim, both halves.
///
/// THE LINK FIRST, WHICH IS WHAT WAS MISSING FOR SIX ROUNDS.
///
/// `CaptureModule::capture` sets the capture bookkeeping -- `is_capture` goes true and
/// `catch_object_id` names us -- and it does NOT create the link. The victim's own status finds its
/// captor with `LinkModule::get_parent_id(LINK_NO_CAPTURE)`, so without a link it cannot find us,
/// and `docs/the-recording.md` caught the consequence exactly:
///
///   ours:        mario1 ControlModule::start_clatter(0,  0, 0, -1, 0, false, false)
///   Incineroar:  mario1 ControlModule::start_clatter(85, 0, 5, -1, 0, false, false)
///
/// 85, 0 and 5 are `special_s_catch_clatter_frame`, `_damage_mul_frame_add` and `_dec_frame`, read
/// off the CAPTOR. Our victim read zeroes because the accessor it resolved for its parent was null,
/// took the fallback branch, and started a clatter of zero frames -- over on the frame it began.
/// `src/params` had been correct and unreachable the whole time.
///
/// Ghidra on `LinkModule::link` at main + 0x47f120 shows it splices the slot into TWO doubly linked
/// lists, one on the parent and one on the child, so a single call establishes both directions --
/// which is what `get_parent_id` on their side needs.
unsafe fn take_captive(
    fighter: &mut L2CFighterCommon,
    them: u32,
    vboma: *mut BattleObjectModuleAccessor,
) {
    let boma = fighter.module_accessor;
    let me = (*boma).battle_object_id;
    let entry = super::entry_of(boma);

    let linked_now = LinkModule::link(boma, *LINK_NO_CAPTURE, them) != 0;
    CaptureModule::capture(vboma, me, *STATUS_KIND_NONE, true, 0);

    // BOTH ENDS OF THE LINK, because one call only makes one end.
    //
    // The playtest that first reached this code reported:
    //
    //     caught 0x10000: is_capture=true master=0x0 (ours 0x0) link_now=true is_link=false
    //
    // The capture took and we are correctly the master, but the VICTIM had no parent link -- and
    // `docs/the-recording.md` records that every branch of their `SwingGaogaenCatched` status is
    // gated behind `is_link`, so their status ran none of it and they simply stood there.
    //
    // Ghidra on `LinkModule::link` at main + 0x47f120 says why. `Link(this, link_no, id)` writes
    // into the CALLER's own slot -- `slot.parent = this`, `slot.id = id` at `+0x30`/`+0x48` -- and
    // splices the caller's lists. It does not touch the object named by `id`. The comment in this
    // file used to say a single call "establishes both directions"; that was a misreading of the
    // list splicing, which threads two lists belonging to the CALLER, not one list on each side.
    //
    // For Incineroar the engine sets up both ends itself as part of the kind-keyed catch handler.
    // Since that handler is exactly what this file substitutes for, the port has to make the
    // victim's end too.
    let victim_linked = LinkModule::link(vboma, *LINK_NO_CAPTURE, me) != 0;

    crate::victim::request_status(
        vboma,
        *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED,
        "whip catch",
    );

    // THE ONE WRITE THE SOURCE NEVER MAKES. Every later whip status reads
    // `..._INT_BATTLE_OBJECT_ID_SWING_THROWN_FIGHTER`, and for Incineroar the engine fills it in.
    // Storing it here is what makes the transcribed statuses work unmodified -- `whip_victim_held`,
    // `victim_pos_x` and `whip_release` all read it back through `state`.
    state::set_swing_thrown_fighter(entry, them);

    crate::telemetry::sink::diag(format!(
        "[rat] WHIP p{entry} caught {them:#x}: is_capture={} master={:#x} (ours {me:#x}) \
         ours_link={linked_now} their_link={victim_linked} \
         their_is_link={} their_parent={:#x} their_st={:#x} their_dmg={:.1}",
        CaptureModule::is_capture(vboma),
        CaptureModule::catch_object_id(vboma) as u32,
        LinkModule::is_link(vboma, *LINK_NO_CAPTURE),
        LinkModule::get_parent_id(vboma, *LINK_NO_CAPTURE, false) as u32,
        StatusModule::status_kind(vboma),
        // THEIR DAMAGE, because the same playtest reported the victim taking 7.5% of electric
        // damage from something this move does not own -- the port's whip hitboxes are damage 0.0
        // with `collision_attr_normal`, and the whole ported plugin contains no electric hitbox at
        // all. Logging it at the catch gives a baseline to compare against the next frames, which
        // separates "the catch did it" from "they were already being hit by something else".
        DamageModule::damage(vboma, 0)
    ));
}

/// Looks for a catch this frame, and claims one if it finds it.
///
/// Returns true when the caller should transition into SPECIAL_S_THROW. Called from exactly one
/// place -- `special_s_main_loop` -- so the substitution has a single site.
pub unsafe fn try_catch(fighter: &mut L2CFighterCommon) -> bool {
    let boma = fighter.module_accessor;
    let entry = super::entry_of(boma);

    // THE ENGINE CATCHES NOW (`accept_capture` took its capture). Go to THROW on the first frame the
    // victim is in SWING_GAOGAEN_CATCHED, which the engine sets after the event; until then, wait.
    // Nothing below runs: the hand-made path is only for a game where that hook did not verify.
    if NATIVE_CATCH {
        if !state::capture_by_engine(entry) {
            return false;
        }
        let them = state::swing_thrown_fighter(entry);
        let st = crate::victim::boma(them).map(|vb| StatusModule::status_kind(vb));
        if st == Some(*FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED) {
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{entry} {them:#x} is CATCHED by the engine's capture on motion frame {:.0} -> THROW",
                MotionModule::frame(boma)
            ));
            return true;
        }
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} engine capture of {them:#x} accepted, victim still in {} on motion frame {:.0} -- waiting",
            st.map_or("(gone)".to_string(), |s| format!("{s:#x}")),
            MotionModule::frame(boma)
        ));
        return false;
    }

    // Already holding someone: the throw is running and this must not fire twice.
    if state::swing_thrown_fighter(entry) != *BATTLE_OBJECT_ID_INVALID as u32 {
        return false;
    }


    let frame = MotionModule::frame(boma);
    if frame < CATCH_FIRST_FRAME || frame > CATCH_LAST_FRAME {
        return false;
    }

    // THE ENGINE FIRST, AND IF IT CAUGHT THEM WE TOUCH NOTHING.
    //
    // This used to be `find_caught_victim(boma).or_else(|| find_victim_in_range(boma))` feeding a
    // single `take_captive`, which meant the port re-ran the whole claim -- `LinkModule::link`,
    // `CaptureModule::capture`, a forced status change -- ON TOP of a capture the engine had
    // already built correctly. That is a good way to break a working catch.
    //
    // And the engine's catch is NOT kind-keyed, which the earlier rounds of this move assumed it
    // was. `macros::CATCH(agent, id, bone, .., status, mask)` takes the victim's target status AS
    // AN ARGUMENT, so the handler is generic: the reason HewDraw Remix's Incineroar does nothing
    // special to put the victim in SWING_GAOGAEN_CATCHED is that the macro is sufficient. What is
    // kind-keyed is the captor's own SPECIAL_S -> SPECIAL_S_THROW transition, which is why
    // `special_s_main_loop` still has to ask.
    //
    // So: if the engine did it, adopt it and get out of the way. Only substitute when it declined.
    if let Some((them, _vboma)) = find_caught_victim(boma) {
        state::set_swing_thrown_fighter(entry, them);
        crate::telemetry::sink::diag(format!(
            "[rat] WHIP p{entry} ENGINE caught {them:#x} in {} -- adopting, no port-side claim",
            crate::telemetry::probe::st(StatusModule::status_kind(_vboma))
        ));
        return true;
    }

    let Some((them, vboma)) = find_victim_in_range(boma) else {
        // INSTRUMENTED, BECAUSE THE FIRST PLAYTEST OF THE REWRITE PRODUCED NO WHIP LINES AT ALL.
        // "Doesn't grab even at point blank" and "no log line" have several possible causes and
        // guessing between them is what the last two rounds of this move were made of: the loop
        // might not be running, the motion frame might never reach the window, `victim::others`
        // might be returning nothing, or the range test might be rejecting a fighter who is right
        // there. One line on three frames of the window distinguishes all four.
        if frame == CATCH_FIRST_FRAME || frame == 26.0 || frame == CATCH_LAST_FRAME {
            // WHY the candidate was rejected, not just that it was. The previous round of this
            // diagnostic reported `others=1 in_range=false` -- an opponent present and the range
            // test refusing them at point blank -- which narrows the cause to one of four
            // conditions in `find_victim_in_range` without saying which. Printing the operands
            // settles it: `forward` outside [0, 10.94] means geometry (and a NEGATIVE forward
            // means we are facing away, which is a different bug entirely), `dy` outside +/-12.5
            // means height, `cap=true` means a capture leaked from an earlier attempt and is
            // making them permanently ineligible, and an odd `vst` means they are in a state a
            // grab refuses.
            let lr = PostureModule::lr(boma);
            let (mx, my) = (PostureModule::pos_x(boma), PostureModule::pos_y(boma));
            let mut detail = String::new();
            for (id, vboma) in crate::victim::others((*boma).battle_object_id) {
                detail.push_str(&format!(
                    " [{id:#x} fwd={:.2} dy={:.2} cap={} vst={:#x}]",
                    (PostureModule::pos_x(vboma) - mx) * lr,
                    PostureModule::pos_y(vboma) - my,
                    CaptureModule::is_capture(vboma),
                    StatusModule::status_kind(vboma)
                ));
            }
            crate::telemetry::sink::diag(format!(
                "[rat] WHIP p{} f{frame} no catch: lr={lr} reach={CATCH_REACH_Z:.2} \
                 topy={CATCH_TOP_Y:.2}{detail}",
                super::entry_of(boma)
            ));
        }
        return false;
    };
    take_captive(fighter, them, vboma);
    true
}
