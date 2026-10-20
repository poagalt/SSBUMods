// Playtest telemetry, written to TWO places so neither has to be arranged in advance.
//
//     cargo skyline listen --ip <console-ip>      live, needs attaching before the thing happens
//     <sd>/rat-telemetry.log                       after the fact, over FTP -- see sink.rs
//
// The old note here said the TCP log works "exactly when FTP does not". That was wrong, and
// believing it cost a lot of back and forth: sys-ftpd runs as a boot sysmodule and serves the card
// whatever the console is doing. The file is therefore the primary channel -- a session can be
// played with nobody watching and read afterwards.
//
// Every line is prefixed `[rat]` so it can be grepped out of the very chatty Skyline log,
// and motion/status kinds are logged as raw hash40 values. Resolve them locally with
// `tools/motion-patch/target/release/h40.exe <name>` rather than shipping a dictionary.
//
// The high-value field here is `end` (MotionModule::end_frame): the driving animation's true
// length. Endlag on a ported move is bounded by that, not by the FAF in motion_list, and
// measuring it settles what was otherwise a guess. `faf` is what we patched it to.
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

pub mod sink;
mod motions;
pub mod selftest;
pub mod probe;
pub mod statusnames;
mod buildstamp;
pub mod exedump;
// Serves main's mapped regions over TCP -- the sink exedump could not use. See memserve.rs.
pub mod memserve;
// Records what the engine does when a REAL fighter holds a victim -- see enginetrace.rs.
pub mod enginetrace;
pub mod moves;
/// Which line callback is in flight when the air-damage status faults. See the module doc.
pub mod damageprobe;
pub mod jabprobe;
/// Where a hung fight load is waiting: the game's module manager, read once a second.
pub mod loadwatch;
/// Where smashline's donor-module references are taken and given back.
pub mod leakwatch;

pub const ENABLED: bool = true;

// Every telemetry line goes to BOTH the TCP log and the file on the card.
//
// The TCP log needs `cargo skyline listen` attached at the moment the thing happens, which means
// coordinating with whoever is holding the controller. The file does not -- sys-ftpd serves it
// regardless of what the console is running, so a session can be played now and read later. Same
// text either way, so nothing has to be re-derived from a different format.
macro_rules! rat {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        println!("{}", line);
        crate::telemetry::sink::log(line);
    }};
}

// One slot per player, indexed by entry id.
static mut LAST_MOTION: [u64; 8] = [0; 8];
static mut LAST_STATUS: [i32; 8] = [-1; 8];
static mut MOTION_START: [f32; 8] = [0.0; 8];
static mut START_X: [f32; 8] = [0.0; 8];
// Vertical travel, and the highest point reached during a motion.
//
// A dropped-in animation supplies the SOURCE fighter's `Rot` standing height -- around 11 model
// units against Pikachu's 5.22 -- so his body is DRAWN about 5.7 world units higher during these
// moves. Playtest read that as the aerials "carrying pikachu higher/lower depending on the jump
// height of the character the attack came from". None of the aerial motions has the `move` flag
// and their Trans tracks are flat, so the animation cannot be moving him; his trajectory should
// be pure physics. This logs it instead of arguing it: compare peak_y for a short hop with an
// aerial against a short hop without one.
static mut START_Y: [f32; 8] = [0.0; 8];
static mut PEAK_Y: [f32; 8] = [0.0; 8];
/// THE INTANGIBILITY THE ENGINE ACTUALLY APPLIED, per motion: the first and last motion frame on
/// which `HitModule::get_total_status` was not normal, and the last such value. Logged on the
/// motion's "ended after" line as `xlu=a-b (s)`, so a window can be read against the source's
/// `xlu_start`/`xlu_end` -- which `mlparity` proves the motion list carries, but not that the
/// engine honours on Pikachu. "make sure that moves like g&w up b have the appropriate
/// invincibility frames" (2026-10-20): this is the measurement.
static mut XLU_FIRST: [f32; 8] = [-1.0; 8];
static mut XLU_LAST: [f32; 8] = [-1.0; 8];
static mut XLU_KIND: [u64; 8] = [0; 8];

static mut DUMPED_PARAMS: [bool; 8] = [false; 8];
/// The victim a SOURCE fighter is holding, latched -- see `trace_source_victim`.
static mut NATIVE_VICTIM: [u32; 8] = [0; 8];
/// One IDFORMAT line per player is enough; the answer does not change during a match.
static mut LOGGED_CAPTURE_ID: [bool; 8] = [false; 8];
/// Last damage value logged, so a change can be reported as an event rather than polled for.
static mut LAST_LOGGED_DAMAGE: [f32; 8] = [0.0; 8];

// Reads the attribute values the game is actually using, so "are the stat changes working?"
// becomes a measurement rather than a guess. fighter_param.prcxml edits are invisible otherwise:
// if ARCropolis fails to apply the patch, everything still runs, just with vanilla numbers.
unsafe fn dump_params(boma: *mut smash::app::BattleObjectModuleAccessor, entry: usize) {
    let p = |name: &str| -> f32 { WorkModule::get_param_float(boma, smash::hash40(name), 0) };
    println!(
        "[rat] p{} PARAMS weight={:.2} walk={:.3} dash={:.3} run={:.3}",
        entry, p("weight"), p("walk_speed_max"), p("dash_speed"), p("run_speed_max")
    );
    println!(
        "[rat] p{} PARAMS jump_y={:.2} mini_jump_y={:.2} jump_aerial_y={:.2} jump_initial_y={:.3}",
        entry, p("jump_y"), p("mini_jump_y"), p("jump_aerial_y"), p("jump_initial_y")
    );
    println!(
        "[rat] p{} PARAMS air_x={:.3} air_y={:.3} dive_y={:.3} grav={:.3} air_acc_mul={:.3} air_acc_add={:.3}",
        entry, p("air_speed_x_stable"), p("air_speed_y_stable"), p("dive_speed_y"),
        p("air_accel_y"), p("air_accel_x_mul"), p("air_accel_x_add")
    );
    println!(
        "[rat] p{} EXPECTED weight=135 walk=1.575 dash=2.42 run=2.464 jump_y=50.51 \
         mini=17.34 aerial=50.51 init=27.781 air_x=1.332 air_y=1.63 dive=3.097 grav=0.13",
        entry
    );
}


/// Short name for a fighter kind, so a trace line says who it is about.
///
/// Only the fighters this project touches. Anything else prints its raw kind, which is still
/// enough to tell two fighters apart in a log.
fn kind_tag(kind: i32) -> &'static str {
    unsafe {
        if kind == *FIGHTER_KIND_PIKACHU { "pika" }
        else if kind == *FIGHTER_KIND_GAOGAEN { "GAOGAEN" }
        else if kind == *FIGHTER_KIND_DONKEY { "DONKEY" }
        else if kind == *FIGHTER_KIND_GAMEWATCH { "GAMEWATCH" }
        else if kind == *FIGHTER_KIND_PACKUN { "PACKUN" }
        else { "other" }
    }
}

unsafe extern "C" fn pikachu_telemetry(fighter: &mut L2CFighterCommon) {
    if !ENABLED {
        return;
    }
    let boma = fighter.module_accessor;
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID) as usize;
    if entry >= 8 {
        return;
    }

    // IS THIS OUR FIGHTER? ASKED ONCE, AND EVERY ACTION BELOW IS GATED ON IT.
    //
    // THIS CALLBACK IS INSTALLED ON SOURCE_AGENTS TOO, which is deliberate -- tracing what the
    // real Donkey Kong does is the point -- and for a long time that meant a mod which changes
    // Pikachu ran fifteen calls per frame against Incineroar, Donkey Kong, Game & Watch and
    // Piranha Plant. One of them wrote into the engine's own table and crashed native DK's cargo
    // throw (see `specials::shoulder::retarget_forward_throw`). Guarding that ONE call fixed that
    // ONE bug and left the shape intact, so the shape is fixed here instead.
    //
    // TWO HAZARDS, and the second is not hypothetical. Every static in this plugin is indexed by
    // ENTRY -- the PLAYER SLOT -- not by object, and a slot outlives a fighter: pt37 has
    // `SELFTEST p0` for Pikachu and `DONKEY0` for Donkey Kong in the same log, because the user
    // changed character in slot 0. Nothing resets `crate::victim`'s state between matches, so
    // `CUT_ID[0]` armed by a Pikachu is still armed when a DK spawns into slot 0 -- and
    // `tick_deferred_cut` would look that stale battle-object id up and act on whatever now
    // answers to it. Same for `speciallw`'s PHASE and RATE, and `shoulder`'s VICTIM.
    //
    // So: READS AND LOG LINES RUN FOR EVERYONE, because that is what the source tracing is for.
    // Anything that MUTATES state -- ours or the engine's -- runs only for a Pikachu.
    let mine = smash::app::utility::get_kind(&mut *boma) == *FIGHTER_KIND_PIKACHU;

    if mine && !DUMPED_PARAMS[entry] {
        DUMPED_PARAMS[entry] = true;
        // A LOAD-CRASH BISECTION MARKER, flushed immediately. Fighter object init happens before
        // any status or ACMD runs, so if the plugin dies there this line never appears -- and its
        // ABSENCE next to the install-time lines is the diagnostic. Cheap: once per entry.
        sink::diag(format!("[rat] p{entry} pikachu object is alive; status/ACMD lines follow"));
        dump_params(boma, entry);
        // Ask the game what it actually loaded, once, while we have a live object to ask through.
        // `global_table[0xC]` is where smashline writes the extended status-kind count
        // (vendor/sl_create_agent.rs:738), so this is also the only way to confirm from inside the
        // running game that the seven new kinds registered rather than assuming they did.
        selftest::run(boma, entry, fighter.global_table[0xC].get_int() as i32);
        // The game's own code, if asked for. Off by default -- see exedump.rs.
        exedump::run(sink::prefix().as_str());
    }
    // The self-test's second pass, two seconds in. Which motions are missing has come back
    // differently from two loads of the same files, so asking once is not a measurement.
    // `trace_source_victim` is the one thing here that is FOR the other fighters -- it records
    // what the engine does to a victim held by a real Incineroar or DK -- so it is not gated.
    trace_source_victim(boma, entry);
    if mine {
        // The self-test's second pass, two seconds in. Which motions are missing has come back
        // differently from two loads of the same files, so asking once is not a measurement.
        selftest::tick(boma, entry);
        mirror_probe(boma, entry);
        // ONE PLACE THAT KNOWS A FRAME HAS PASSED. The per-frame status-change budget in
        // src/victim.rs is reset here, and only here: if a status cycle is running away the frame
        // never ends, so this never runs and the counter keeps climbing until it refuses. That is
        // what makes it a detector rather than a guess.
        crate::victim::new_frame(entry);
        crate::victim::tick_hold(entry);
        crate::victim::tick_deferred_cut(entry);
        // THE FORWARD THROW'S DESTINATION IS A SLOT IN THE GLOBAL TABLE, AND DK'S HOLDS THE CARRY.
        // This is the one assignment that makes the cargo native. See `specials::shoulder::retarget`.
        // BISECT STEP 5, 2026-10-17: gated INSIDE the callee, not here. tools/check-blastradius.sh
        // proves this call is inside the fighter-kind guard by its 8-space indent, so wrapping it
        // in an `if` here fails that gate for a structural reason that has nothing to do with the
        // experiment. See `RETARGET_THROW` in specials::shoulder.
        crate::specials::shoulder::retarget_forward_throw(fighter);
    }

    let motion = MotionModule::motion_kind(boma);
    let frame = MotionModule::frame(boma);
    let end = MotionModule::end_frame(boma);
    let status = StatusModule::status_kind(boma);
    // ONE LINE PER MOVE ATTEMPT, which is the index into everything else in this log. Ours only:
    // it matches against THIS moveset's 52 ported motions and latches per-entry state doing it, so
    // on a foreign fighter it would both mislabel and occupy the slot a later Pikachu wants.
    if mine {
        moves::tick(boma, entry, status);
    }
    let pos_x = PostureModule::pos_x(boma);
    let pos_y = PostureModule::pos_y(boma);

    // WHICH FIGHTER THIS LINE IS ABOUT. The same callback is installed on the source fighters now
    // (see SOURCE_AGENTS), so `p0` alone is ambiguous the moment an Incineroar is in the match --
    // and a trace of the real move mistaken for a trace of ours would be worse than no trace.
    let who = kind_tag(smash::app::utility::get_kind(&mut *boma));

    // DAMAGE EVENTS, FLUSHED, because the counter is defined by one. Tracing what Incineroar does
    // when Revenge absorbs a hit needs the exact frame it arrived on and how much it was, and the
    // per-motion lines cannot show that -- damage does not change the motion.
    let dmg = DamageModule::damage(boma, 0);
    if (dmg - LAST_LOGGED_DAMAGE[entry]).abs() > 0.01 {
        probe::event(format!(
            "[rat] {who}{entry} DAMAGE {:+.1} -> {dmg:.1}% on frame {frame:.0} of {motion:#012x}, \
             {}",
            dmg - LAST_LOGGED_DAMAGE[entry],
            probe::st_kind(status, mine)
        ));
        LAST_LOGGED_DAMAGE[entry] = dmg;
    }

    if motion != LAST_MOTION[entry] {
        // Report how long the motion we are leaving actually lasted, which is the number that
        // matters for perceived endlag, plus how far it carried him. `peak` is measured against
        // the height the motion started at, so a short hop's apex is directly comparable with
        // and without an aerial attack.
        if LAST_MOTION[entry] != 0 {
            let xlu = if XLU_FIRST[entry] < 0.0 {
                "none".to_string()
            } else {
                format!("{:.0}-{:.0} ({})", XLU_FIRST[entry], XLU_LAST[entry], XLU_KIND[entry])
            };
            rat!(
                "[rat] {}{} motion {:#012x} ended after {:.0}f, moved x {:+.2} y {:+.2} peak {:+.2} xlu={}",
                who, entry, LAST_MOTION[entry], MOTION_START[entry],
                pos_x - START_X[entry], pos_y - START_Y[entry], PEAK_Y[entry] - START_Y[entry], xlu
            );
        }
        XLU_FIRST[entry] = -1.0;
        XLU_LAST[entry] = -1.0;
        rat!(
            "[rat] {}{} motion {:#012x} start  end={:.0}  status={}  y={:.2}",
            who, entry, motion, end, status, pos_y
        );
        LAST_MOTION[entry] = motion;
        MOTION_START[entry] = 0.0;
        START_X[entry] = pos_x;
        START_Y[entry] = pos_y;
        PEAK_Y[entry] = pos_y;
    } else {
        MOTION_START[entry] = frame;
        if pos_y > PEAK_Y[entry] {
            PEAK_Y[entry] = pos_y;
        }
    }
    let hit = HitModule::get_total_status(boma, 0);
    if hit != 0 {
        if XLU_FIRST[entry] < 0.0 {
            XLU_FIRST[entry] = frame;
        }
        XLU_LAST[entry] = frame;
        XLU_KIND[entry] = hit;
    }

    // Status changes carry the motion frame they happened on. Leaving an attack status is the
    // frame you actually become actionable, which is the number that decides whether our
    // patched FAF is being honoured or whether the animation's length is governing instead.
    if status != LAST_STATUS[entry] {
        // FLUSHED IMMEDIATELY, AND WITH NAMES. Two lessons from the round that found the cargo
        // freeze, both of which cost time rather than being merely untidy:
        //
        // The buffer threw the crash away. Telemetry flushed every 120 frames, so a hard freeze
        // lost up to two seconds -- precisely the frames between entering the throw and dying in
        // it. Status changes are rare (a handful a second at most), so paying a file write for
        // each one is free, and it guarantees the last thing the fighter did survives a freeze.
        //
        // And `status 3 -> 477` needed a lookup table that lived in someone's head. It now reads
        // `DASH(0x3) -> SPECIAL_S(0x1dd)`, and the moveset's own kinds resolve by name too, so
        // seeing RAT_SPECIAL_S_SHOULDER in the log is direct evidence the grab connected.
        probe::event(format!(
            "[rat] {}{} status {} -> {} on frame {:.0} of {:#012x} (anim end {:.0})",
            who, entry, probe::st_kind(LAST_STATUS[entry], mine), probe::st_kind(status, mine),
            frame, motion, end
        ));
        LAST_STATUS[entry] = status;
    }

    // LEARNING THE BATTLE-OBJECT ID FORMAT FROM THE GAME, ONCE, DURING A GRAB THAT WORKS.
    //
    // Three separate features are blocked on the same missing fact: how to turn an entry id into
    // the battle object id that `sv_battle_object::module_accessor` wants. Revenge cannot freeze
    // the attacker, the whip cannot read whether its victim entered SWING_GAOGAEN_CATCHED, and
    // the cargo carry cannot check what its victim is doing. Each was left undone rather than
    // guessed, because a bad pointer handed to an engine function is how the cargo throw freezes.
    //
    // Pikachu's ORDINARY grab works and the engine fills in the id itself. So: on the first frame
    // of any catch status, log our own entry id next to the captured object's id. One line, no
    // pointer dereferenced that the engine did not already hand us, and it settles the format
    // from real data instead of from a guess. Round 2 already showed the invalid sentinel is
    // 0x50000000, so the answer is probably 0x50000000 | entry -- this confirms or refutes it.
    if !LOGGED_CAPTURE_ID[entry]
        && (status == *FIGHTER_STATUS_KIND_CATCH
            || status == *FIGHTER_STATUS_KIND_CATCH_WAIT
            || status == *FIGHTER_STATUS_KIND_CATCH_PULL)
    {
        let cap = CatchModule::capture_object_id(boma, false);
        if cap != *BATTLE_OBJECT_ID_INVALID as u64 {
            LOGGED_CAPTURE_ID[entry] = true;
            probe::event(format!(
                "[rat] IDFORMAT p{entry} captured object id = {cap:#x} while I am entry {entry}; \
                 invalid sentinel is {:#x}. If the victim is p1 this says 0x5000000n.",
                *BATTLE_OBJECT_ID_INVALID
            ));
        }
    }

    // THE BACK THROW PROBE. Only ours -- a native Ness in the same match has a working back
    // throw and logging his would double every line while answering nothing. See
    // `probe::throw_frame` for what the two lines separate and for the static findings that
    // make a runtime probe the only remaining step.
    if mine {
        probe::throw_frame(entry, boma, status, frame, end);
    }

    // One flush check per frame; the sink itself decides when to actually write.
    sink::tick();
}

/// The fighters this moveset ports from. The same telemetry installs on each of them.
///
/// TRACING THE REAL MOVE IS THE ONLY GROUND TRUTH LEFT, and not having it is why Revenge has been
/// wrong three times.
///
/// Everything this project can read offline has been read. The ACMD dumps have the animation
/// commands and nothing else; the status logic that actually implements a counter, a command grab
/// or a cargo carry is C++ in the game binary and appears in no dump. vl.prc gives the constants
/// but not what consumes them. HewDraw Remix reimplements fighters in Rust and for Incineroar's
/// Revenge it overrides only the `Pre` -- it lets the game run the counter, so it has no answer
/// either. Public frame data gives windows, not mechanics.
///
/// So the remaining source of truth is the game itself, running. Install the same per-frame
/// telemetry on Incineroar, Donkey Kong, Game & Watch and Piranha Plant, play the real move, and
/// the log records exactly what the engine does: every status it passes through in order, the
/// motion and frame of each, what it does to speed, and when damage lands. Then our Pikachu doing
/// the same move produces the same shape of log, and the two can be diffed line for line.
///
/// That turns "implement it faithfully" from a reading exercise into a comparison. It is also
/// free: no extra console work, no dumping, no disassembly -- just play Incineroar for a minute.
///
/// OFF BY DEFAULT, AND THE REASON IS A COST, NOT A PROVEN BUG. READ THE WHOLE NOTE.
///
/// I CLAIMED THIS HUNG THE FIGHT LOAD AND THAT WAS WRONG. The claim rested on one control: build
/// 2e8065d (2026-09-10), which loaded fine and has no "source tracing armed" line. It genuinely
/// predates `SOURCE_AGENTS` -- but it is 139 commits back, and `work/pt2.log` through
/// `work/pt39.log` are about forty playtests that print the tracing line AND go on to print
/// `object is alive`. Source tracing has shipped through every one of them. It is not sufficient
/// to hang anything, and the real regression was in the asset delta that landed after pt39.
///
/// WHAT IS STILL TRUE is the cost, which is why the gate stays. This comment used to end "costs
/// nothing when they are not in the match, since the callback only runs for fighters that exist".
/// The callback, yes. REGISTERING THE AGENT IS NOT FREE: it happens at fight-load time and makes
/// smashline create an agent for a fighter this mod does not own, which reaches
/// `vendor/sl_create_agent.rs:582` and `:1079`:
///
///     crate::utils::load_fighter_module(fighter_id);
///     while !crate::utils::is_fighter_module_loaded(fighter_id) {
///         std::thread::sleep(Duration::from_millis(1));
///     }
///
/// An unbounded wait with no timeout and no bail, entered once per foreign agent at load. The
/// skyline log of a hung boot does show a foreign module moving inside that window --
///
///     [NRO hook] Loaded pikachu. BindFlag: Lazy
///     [NRO hook] Unloaded gaogaen.
///     [NRO hook] Loaded mario. BindFlag: Lazy
///
/// -- with no Incineroar in the match, so the load/unload is ours. That is a real hazard and worth
/// not paying for by default. It is NOT evidence that it hung: the same lines would appear in the
/// forty sessions that worked, and no full skyline stream from a successful post-tracing boot
/// exists to compare against. Do not promote the hazard to a diagnosis again without one.
///
/// So it is OFF because a foreign-agent registration is a cost with a known sharp edge and this
/// mod has no standing need for it, and it goes on only for a session deliberately measuring a
/// source fighter -- one variable, with a playtest that expects to be thrown away.
/// `enginetrace::ENABLED` is off for the same class of reason.
const SOURCE_TRACING: bool = false;

const SOURCE_AGENTS: &[&str] = &["gaogaen", "donkey", "gamewatch", "packun"];

/// `install()` split for the 2026-10-17 bisect: the per-frame callback and the memserve thread are
/// separate suspects and have to be switchable independently. `enginetrace` is not a parameter --
/// its own `ENABLED` is false and its installer early-returns.
pub fn install_selective(frame: bool, memserve_on: bool) {
    sink::diag(format!("[rat] telemetry installed; plugin BUILD {}", buildstamp::BUILD));
    loadwatch::install();
    leakwatch::install();
    if memserve_on {
        memserve::install();
    }
    if frame {
        crate::charaslot::agent("pikachu")
            .on_line(Main, pikachu_telemetry)
            .install();
    }
    // THE LIVE INSTALLER HAD NO TRACING BLOCK. Only `install()` below did, and lib.rs has called
    // this one since the 10-17 bisect, so SOURCE_TRACING had been a dead switch since then.
    if frame && SOURCE_TRACING {
        install_source_tracing();
    }
}

fn install_source_tracing() {
    for name in SOURCE_AGENTS {
        Agent::new(*name)
            .on_line(Main, pikachu_telemetry)
            .install();
    }
    sink::diag(format!(
        "[rat] source tracing armed on {} -- play one of them and the log records what the \
         REAL move does, frame by frame, to diff against ours. It registers a foreign agent at \
         fight load; see the note on SOURCE_TRACING",
        SOURCE_AGENTS.join(", ")
    ));
}

pub fn install() {
    // First thing written each boot, so the log always starts with a known marker and a missing
    // file means the sink itself failed rather than the plugin not loading.
    sink::diag(format!("[rat] telemetry installed; plugin BUILD {}", buildstamp::BUILD));
    loadwatch::install();
    leakwatch::install();
    // Armed before any agent, because the calls worth recording happen inside the engine and not
    // inside a status script this plugin owns.
    enginetrace::install();
    // Its own thread, so a blocking Accept never touches the game thread.
    memserve::install();
    crate::charaslot::agent("pikachu")
        .on_line(Main, pikachu_telemetry)
        .install();

    if SOURCE_TRACING {
        install_source_tracing();
    }
}

/// THE ONE MEASUREMENT THE WHIP'S TIMING CANNOT BE DERIVED WITHOUT, and it needs one minute of
/// native Incineroar rather than another disassembly.
///
/// What is known from the game's files: the victim is thrown at
/// `special_s_through_target_speed` = 11.2, continues past the rope at `_speed_over_rope` = 1.6,
/// comes back at `_return_speed` = 2.8, and the leg is bounded by `_cancel_frame` = 30. What is
/// NOT in any file is how long the ROPE holds them -- how many frames of stretch before it snaps
/// them back -- because that belongs to the rope article, and this port has no rope.
///
/// The port currently passes through `SWING_GAOGAEN_ATTACH_ROPE` in one frame, which is defensible
/// (its `Main` has no `change_status`, so it cannot time itself) and is measurably too short: the
/// playtest reports "the timing needed to get the ideal lariat is way too fast" and "it seems like
/// you're missing pieces of animation for the bounce against the rope". Native Incineroar's throw
/// status runs 52 frames against our 33.
///
/// Subtracting one from the other gives 19 and that is exactly the kind of number this project
/// does not get to invent. So this records the real thing instead. It runs ONLY for a source
/// fighter -- Incineroar, Donkey Kong, Game & Watch, Piranha Plant -- never for our Pikachu, so it
/// costs nothing in an ordinary session and produces, per frame of a native Alolan Whip:
///
///   * the victim's status and its frame, so each leg's length is read off rather than inferred
///   * their x relative to the captor, so the rope's distance and both speeds are measurable
///   * the captor's own status frame, to line the two up
///
/// One native whip in the log settles the stretch duration, the rope distance and the width of the
/// lariat window together.
unsafe fn trace_source_victim(boma: *mut smash::app::BattleObjectModuleAccessor, entry: usize) {
    // Never for us. `SOURCE_AGENTS` installs this same callback on the source fighters, and the
    // only thing that tells the two apart at runtime is the fighter kind.
    if utility::get_kind(&mut *boma) == *FIGHTER_KIND_PIKACHU {
        return;
    }
    let st = StatusModule::status_kind(boma);
    // Gaogaen's six side-B statuses are 0x1dd (common SPECIAL_S) and 0x1e0..0x1e5 in HIS table.
    // Written as a range rather than by name because the names are his and must not be linked
    // against -- see tools/check-status.sh.
    if st != *FIGHTER_STATUS_KIND_SPECIAL_S && !(0x1e0..=0x1e5).contains(&st) {
        return;
    }
    // LATCHED, BECAUSE THE ENGINE UNLINKS THE VICTIM THE MOMENT IT THROWS THEM -- AND THAT BLIND
    // SPOT MADE ME READ THE LAST RECORDING BACKWARDS.
    //
    // Resolving the victim through LINK_NO_CAPTURE every frame means this stops logging for the
    // whole flight: `status_SwingGaogaenThrown`'s first act is `LinkModule::unlink(link=0)`, which
    // the recording shows plainly. So twelve native whips produced a trace that went
    // CATCHED -> follow-up with nothing in between, and I concluded the victim never left CATCHED
    // and the rope flight was a rare branch. The playtest says otherwise and is right: "every time
    // I hit alolan whip with native incin the opponent flies into the ropes -- it's what rebounds
    // them from traveling away from incineroar back towards incineroar for the lariat timing."
    //
    // The missing frames are exactly the ones worth having. Latching the id while the link exists
    // and keeping it for the rest of the move records the flight, the rope, the rebound and the
    // window, which is the whole measurement.
    let linked = LinkModule::get_node_object_id(boma, *LINK_NO_CAPTURE) as u32;
    if crate::victim::boma(linked).is_some() {
        NATIVE_VICTIM[entry] = linked;
    }
    let them = NATIVE_VICTIM[entry];
    let Some(vboma) = crate::victim::boma(them) else {
        return;
    };
    // THE FOUR FLAGS, WHICH ARE THE WHOLE REMAINING QUESTION ABOUT THE LARIAT.
    //
    // The three areas resolve, from Incineroar's own prc, to VERTICAL TRIPWIRES ON `top`:
    //
    //     special_s_lariat_node     = top   size 2   x1,y1 = -24,12   x2,y2 = -24,2
    //     special_s_lariat_end_node = top   size 2   x1,y1 = -10,12   x2,y2 = -10,2
    //     special_s_failure_node    = top   size 2   x1,y1 =  -6,12   x2,y2 =  -6,2
    //
    // x1 == x2 in all three, so each is a line at a fixed x spanning knee-to-head height with a
    // radius of 2 -- which makes the port's scalar comparison nearly right and leaves one thing
    // unexplained. In twelve recorded native whips the victim's offset never went below -5.46, so
    // NONE of those three lines was ever crossed; and Incineroar still reached SPECIAL_S_LARIAT
    // twice, SPECIAL_S_SHOULDER twice and SPECIAL_S_FAILURE three times. The flags were raised by
    // something other than the geometry this port computes.
    //
    // The leading candidate is whose `top` the lines hang off: anchored to the VICTIM's root
    // instead of the captor's, "x = -24" is a line 24 units behind the VICTIM, which the captor
    // sweeps across during the swing -- and the numbers would then work out for exactly the
    // positions the recording shows. That is a guess, and guessing at this is how the last three
    // rounds went, so the flags are logged instead.
    //
    // Reading them off the SOURCE fighter is safe and is the point: on Incineroar these ids are
    // his own, in range, and mean what they say.
    let flag = |id: i32| -> u8 { WorkModule::is_flag(boma, id) as u8 };
    sink::diag(format!(
        "[rat] NATIVE p{entry} captor st={st:#x} f={:.0} | victim {them:#x} st={:#x} f={:.0} \
         off={:.2} vy={:.2} clatter={:.0} | rope={}{} area L={} Lend={} F={} sh={}",
        MotionModule::frame(boma),
        StatusModule::status_kind(vboma),
        MotionModule::frame(vboma),
        (PostureModule::pos_x(vboma) - PostureModule::pos_x(boma)) * PostureModule::lr(boma),
        PostureModule::pos_y(vboma) - PostureModule::pos_y(boma),
        ControlModule::get_clatter_time(vboma, 0),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_THROW_ROPE_END),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_AREA),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_LARIAT_END_AREA),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_FAILURE_AREA),
        flag(*FIGHTER_GAOGAEN_STATUS_SPECIAL_S_FLAG_SHOULDER),
    ));
}

/// THE PROBE WAS READING THE WRONG BONE, WHICH IS WHY IT NEVER SETTLED ANYTHING.
///
/// The complaint is visual -- "Chrom sword doesn't appear in pikachu's correct hand when jabbing
/// to the left" -- and the MESH and the HITBOXES ride DIFFERENT BONES:
///
///     weapon           mesh binds to (merge-weapons.sh TABLE)   hitboxes anchor to (ACMD)
///     chrom_sword      Sword                                    sword1
///     palutena_staff   Stick                                    stick
///
/// `merge-weapons.sh` grafts `Sword` from Chrom's SWORD MODEL skeleton; `add-bones.sh` separately
/// adds `Sword1`, which is where his BODY skeleton puts hitboxes. Both end up children of
/// Pikachu's `HaveR` and both exist in the shipped skeleton at once -- indices 77 and 79 -- with
/// DIFFERENT local rotations: `Sword` carries Chrom's authored blade orientation, `Sword1` a clean
/// 90-degree turn about Z. The old probe logged `sword1` and `stick`, so for Chrom it measured the
/// hitbox anchor and never once looked at the bone the visible Falchion is attached to.
///
/// Palutena's two happen to be the same bone, which is why her readings looked meaningful and his
/// did not.
///
/// WHAT ELSE WAS WRONG WITH IT. It fired ONCE per (move, facing) at whatever frame it happened to
/// catch, printed the frame as `{:.0}`, and both samples read `f=0`. Two samples at a frame that
/// may not even be the same frame is not a comparison, and `haver` reading identical across them
/// while the grafts differed was taken as evidence of a broken transform chain. It is at least as
/// well explained by the two samples being different sub-frame poses. `tools/reach`'s `hbtrace`
/// then measured `stick` at deviation 0.00 against Palutena's own skeleton across all 96 of her
/// n-air's hitbox-frames, which is the opposite conclusion, and it is the better instrument
/// because it compares against the source rather than against itself.
///
/// SO THIS SAMPLES EVERY FRAME AND BOTH FACINGS, and reports each graft bone RELATIVE TO ITS
/// PARENT `haver` in the fighter's own frame, all three axes, three decimals. In that frame a bone
/// that follows the hand reads the SAME both ways round and a bone that does not flips or
/// diverges -- and with a per-frame curve instead of one sample, a pose mismatch cannot be
/// mistaken for an asymmetry.
///
/// `haver` itself is logged relative to `top` as the control: it is a vanilla Pikachu bone and the
/// grafts' parent, so if IT diverges the graft is innocent.
const MIRROR_FRAMES: u32 = 24;

/// One bit per (move, facing, frame) so each combination logs once. Three moves and two facings
/// need 6 slots of MIRROR_FRAMES bits; a u64 per player holds 24 frames x 2 facings for one move
/// at a time, so this is indexed [player][move].
static mut MIRROR_SEEN: [[u64; 6]; 8] = [[0; 6]; 8];

unsafe fn mirror_probe(boma: *mut smash::app::BattleObjectModuleAccessor, entry: usize) {
    let motion = MotionModule::motion_kind(boma);
    // The two moves reported, plus Corrin's up-air -- newly grafted, rigid on `HaveR`, and the one
    // whose mesh needs no added bone at all, so it is the cleanest control of the three.
    // EVERY PORTED SWORD MOVE, INCLUDING THE ONES THAT WORK. The previous round sampled four and
    // left out `attack_air_b` -- Cloud's -- which is the only weapon the playtest has ever called
    // correct in BOTH facings. A broken sample is only interpretable next to a working one taken
    // by the same instrument on the same frame budget, so omitting it made the whole set mute.
    let which = if motion == hash40("attack_11") {
        0usize
    } else if motion == hash40("attack_air_n") {
        1
    } else if motion == hash40("attack_air_hi") {
        2
    } else if motion == hash40("attack_dash") {
        3
    } else if motion == hash40("attack_air_b") {
        4
    } else if motion == hash40("attack_s3_s") {
        5
    } else {
        return;
    };
    let frame = MotionModule::frame(boma);
    if frame < 0.0 {
        return;
    }
    let f = frame as u32;
    if f >= MIRROR_FRAMES {
        return;
    }
    let lr = PostureModule::lr(boma);
    let bit = 1u64 << (f + if lr < 0.0 { MIRROR_FRAMES } else { 0 });
    if MIRROR_SEEN[entry][which] & bit != 0 {
        return;
    }
    MIRROR_SEEN[entry][which] |= bit;

    let base = Vector3f {
        x: PostureModule::pos_x(boma),
        y: PostureModule::pos_y(boma),
        z: 0.0,
    };
    // `haver` is the reference for the grafts, so it is read first and once.
    let mut hv = Vector3f { x: -9999.0, y: -9999.0, z: 0.0 };
    crate::phxvec::joint_global_position(boma, Hash40::new("haver"), &mut hv, true);
    if hv.x < -9000.0 {
        return;
    }
    // Relative to `haver`, expressed in the fighter's own frame: multiplying the stage's
    // left-right axis by `lr` makes a bone that follows him read the same both ways round.
    let rel = |bone: &str| -> String {
        let mut p = Vector3f { x: -9999.0, y: -9999.0, z: 0.0 };
        crate::phxvec::joint_global_position(boma, Hash40::new(bone), &mut p, true);
        if p.x < -9000.0 {
            return format!("{bone}=absent");
        }
        format!(
            "{bone}=({:.3},{:.3},{:.3})",
            (p.x - hv.x) * lr,
            p.y - hv.y,
            p.z - hv.z
        )
    };
    // ORIENTATION, WHICH IS THE THING POSITION CANNOT DISTINGUISH.
    //
    // Every reading this project has taken of the facing bug has been a POSITION, and a position
    // cannot tell a 180-degree turn from a mirror. Both send the hand to the same place; only one
    // of them turns the blade inside out, and "the sword is in the wrong hand" is exactly what a
    // mirror looks like when a rotation was intended. `ModelModule::joint_global_rotation` is in
    // the binary's lua_bind surface (0x2057680) and reports the joint's global orientation, so the
    // distinction is one call away and has simply never been made.
    //
    // Logged RAW -- no `lr` applied. The whole question is what facing does to these numbers, so
    // pre-dividing by the answer would erase it. Compare a bone's two facings against each other:
    // a 180-degree turn about Y shows up as a ~180 shift in one component with the others fixed;
    // a mirror does not decompose that cleanly at all.
    let rot = |bone: &str| -> String {
        let mut r = Vector3f { x: -9999.0, y: -9999.0, z: 0.0 };
        crate::phxvec::joint_global_rotation(boma, Hash40::new(bone), &mut r, true);
        if r.x < -9000.0 {
            return format!("{bone}=absent");
        }
        format!("{bone}=({:.2},{:.2},{:.2})", r.x, r.y, r.z)
    };

    // `log`, NOT `diag`. `sink::diag` pays a file open and flush PER LINE, deliberately, because
    // it exists for install-time and load-time markers where a crash would otherwise lose the
    // buffer. The old probe fired at most six times in a session so the cost was irrelevant; this
    // one fires up to 24 frames x 2 facings x 4 moves, and an SD write per line during a move is
    // exactly the kind of hitch that would make the mod's performance differ from native. The
    // buffered path flushes every 8 frames on the normal tick and costs a String push under a
    // short lock.
    sink::log(format!(
        "[rat] MIRROR p{entry} {} lr={lr:.0} f={f} haver_from_top=({:.3},{:.3},{:.3}) {} {} {} {} {} {}",
        match which {
            0 => "attack_11(chrom,WRONG-L)",
            1 => "attack_air_n(palutena,WRONG-L)",
            2 => "attack_air_hi(corrin,OK)",
            3 => "attack_dash(mythra,WRONG-L)",
            4 => "attack_air_b(cloud,OK)",
            _ => "attack_s3_s(mythra,WRONG-L)",
        },
        (hv.x - base.x) * lr,
        hv.y - base.y,
        hv.z,
        // TWO CONTROLS FIRST, BECAUSE THE INSTRUMENT ITSELF IS NOW THE SUSPECT.
        //
        // The previous round produced readings that cannot be true: `haver` identical to three
        // decimals across all 24 frames of BOTH facings -- so the pose is provably the same --
        // while `sword` differed between facings in Y, which no facing can change. Worse, `sword`
        // and `sword1` reported byte-identical positions on every single line, and they cannot be
        // in the same place: Chrom's jab animation has a `Sword1` track and NO `Sword` track, and
        // `Sword`'s local translation is (0,0,0) under `HaveR`, so `Sword` must sit exactly AT
        // `haver` and read (0,0,0) here.
        //
        // Either the grafted bones misbehave at runtime, or `joint_global_position` does not fail
        // cleanly for a bone the runtime skeleton lacks and every grafted reading is noise. These
        // two discriminate, and until they are in the log nothing else in this line means anything:
        //
        //   handr  a VANILLA bone, `haver`'s own parent. A fixed offset by construction, so it
        //          must read identically in both facings. If it does not, the fault is in this
        //          probe's frame math and not in any graft.
        //   sword2 Chrom's blade tip. His animation DRIVES it, and this mod does not graft it, so
        //          it is definitely absent from the skeleton. It MUST print `absent`. A number
        //          here proves the API invents positions for missing bones, which would retract
        //          every grafted-bone conclusion this project has drawn from it -- including
        //          rebase.rs's original claim that the grafts are not in the transform chain.
        rel("handr"),
        rel("sword2"),
        // `sword` is Chrom's MESH bone and `sword1` his HITBOX bone -- both, so the two can be
        // compared directly instead of assumed to agree.
        rel("sword"),
        rel("sword1"),
        // `havel`, NOT `stick`. THIS IS THE MEASUREMENT THE PROBE HAS NEVER TAKEN, and it is the
        // one that decides where the remaining bug can possibly live.
        //
        // `stick` stopped being a bone. `add-bones.sh` repurposes Pikachu's OWN `HaveL` -- vanilla
        // index 17, present in the shipped skeleton since before this mod existed -- by reparenting
        // it under `HaveR` with Palutena's `Stick` bind transform, and `anim-dropin.sh` renames the
        // animation's `Stick` node onto it. So every line the last round printed for `stick` was a
        // read of a name no skeleton contains, which is to say noise, and Palutena's readings were
        // the ones that had previously "looked meaningful".
        //
        // WHY IT SETTLES SOMETHING. Palutena's staff is the only weapon bound to a bone Pikachu
        // already owned, and the playtest still calls it wrong facing left. If `havel` tracks
        // `handr`'s behaviour across both facings -- and `handr` is a fixed offset from `haver` by
        // construction, so it MUST -- then the skeleton is carrying the staff correctly and no
        // further skeleton work can fix any of these five. That moves the search entirely into the
        // mesh data, where George's mod is a working reference to diff against. If instead `havel`
        // diverges where `handr` does not, the reparent is the fault and it is a one-line fix.
        rel("havel"),
        rel("fusionsword1"),
    ));
    // SECOND LINE, SAME SAMPLE. Split from the first so the existing analysis of `MIRROR` lines
    // keeps working unchanged, and so one grep gets orientations without positions interleaved.
    //
    // The contrast to read, and which bone carries which weapon as of this build:
    //
    //   handr         vanilla, no weapon. The reference: a fixed offset from `haver`, so whatever
    //                 facing does to it is what facing does, full stop.
    //   haver         vanilla, and Corrin's Yato plus Mythra's baked sword both bind here. Both
    //                 correct in both facings -- Corrin always was, Mythra as of this build.
    //   havel         vanilla but REPARENTED under `haver` with Palutena's Stick bind transform.
    //                 Carries her staff, which is wrong facing left.
    //   sword         grafted. Carries Chrom's Falchion, wrong facing left before this build --
    //                 though his jab was also shipping 51 tracks for bones that do not exist, so
    //                 this reading and the visual may both change.
    //   sword1        grafted, and carries NOTHING now: Mythra's mesh was baked onto `haver`.
    //                 Kept because Chrom's jab animates it and `rebase.rs` reads that track, which
    //                 makes it the one grafted bone an animation drives with no mesh riding it --
    //                 a clean read of what a graft does, uncoupled from what a mesh looks like.
    //   fusionsword1  grafted. Carries Cloud's Buster Sword, correct in both facings.
    //
    // So `fusionsword1` and `sword` are the pair that matters: same construction, same parent,
    // opposite verdicts. If they differ here, the difference is the bug.
    sink::log(format!(
        "[rat] MIRRORROT p{entry} lr={lr:.0} f={f} w={which} {} {} {} {} {} {}",
        rot("handr"),
        rot("haver"),
        rot("havel"),
        rot("sword"),
        rot("sword1"),
        rot("fusionsword1"),
    ));
}
