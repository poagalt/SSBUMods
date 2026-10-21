//! THE SMASH-CHARGE SCALE, FROM EACH SMASH'S DONOR (the user's call, 2026-10-20: "make smash
//! charge scale move-based").
//!
//! WHAT IT IS. `attack_4_hold_scale` is a per-fighter fighter_param value: Pikachu 0.8, and 1.0 for
//! Little Mac, Fox and Game & Watch (tools/prc-tool getparam on fighter_param.prc). The game reads
//! it ONCE, when the fighter is set up for a match (main 0x60b6b0, the read at 0x60c4f8), and
//! passes it to the PhysicsModule's setup routine -- PhysicsModule (boma + 0x80) vtable +0x38,
//! main 0x4a5630, called `(scale, true, true)`. That routine keeps the scale in v8 and hands it to
//! the smash-charge physics controller, `*(*(physics + 0x20) + 0x58)` -- the object
//! `PhysicsModule::stop_charge` (vtable +0x200, main 0x4a8d30) stops. So it scales the CHARGE
//! PHYSICS a smash's expression script starts with `physics(MA_MSC_CMD_PHYSICS_START_CHARGE, ..)`:
//! the body's tremble while a smash is held.
//!
//! WHY THIS IS THE SETUP READ AND NOT A PER-MOVE SWITCH. There is no per-move read to answer: the
//! value is applied once, per fighter. Re-running the setup routine at each smash would also re-run
//! its unconditional head, which re-applies Pikachu's other physics resources (main 0x4a5658..,
//! vtable +0x510 / +0x508) -- a reset of his ear and tail physics mid-move. So each smash's donor
//! value is listed below, the three must agree (they do: 1.0), and that value is what the Rat's
//! setup read returns. A future donor with a different value fails `install` loudly rather than
//! silently charging at the wrong scale.
//!
//! In practice: every Rat smash charges at 1.0 where Pikachu's charge at 0.8 -- 1.25 times his
//! tremble, which is the donors' own.
use smash::app::{lua_bind::*, BattleObjectModuleAccessor};
use smash::lib::lua_const::*;

/// The instruction after the read returns; s0 holds the value, x19 the fighter.
const SITE: usize = 0x60c4fc;
/// blr x8 (the read), ldr x8,[x22], ldr x8,[x8,#0x38], mov w1,#1 -- 0x60c4f8..0x60c504.
const SITE_WORDS: [u32; 4] = [0xd63f0100, 0xf94002c8, 0xf9401d08, 0x320003e1];
const PIKACHU_SCALE: f32 = 0.8;
/// Each smash, its donor, and the donor's attack_4_hold_scale.
const SMASHES: [(&str, &str, f32); 3] = [
    ("f-smash", "Little Mac", 1.0),
    ("u-smash", "Fox", 1.0),
    ("d-smash", "Game & Watch", 1.0),
];

static mut ENABLED: bool = false;
static mut SCALE: f32 = PIKACHU_SCALE;
static mut FIRED: bool = false;

#[skyline::hook(offset = SITE, inline)]
unsafe fn setup_read(ctx: &mut skyline::hooks::InlineCtx) {
    if !ENABLED {
        return;
    }
    // THE FIGHTER COMES FROM THE SETUP HOOK, NOT x19 (2026-10-20). This used to read the fighter
    // out of x19 and return quietly when no Pikachu was there; it never logged once in any match,
    // so x19 is not the fighter at this point. crate::stats hooks the setup's entry, where the
    // fighter is the argument, and keeps its boma for exactly this.
    let boma = crate::stats::SETTING_UP;
    if !FIRED {
        FIRED = true;
        crate::telemetry::sink::diag(format!("[rat] HOLDSCALE the setup read ran; setup boma {boma:p}"));
    }
    // Kind and colour from the setup hook too: neither get_kind nor the WorkModule colour is set yet.
    let (kind, colour) = crate::stats::SETTING_UP_WHO;
    if boma.is_null() || kind != *FIGHTER_KIND_PIKACHU {
        return;
    }
    let rat = colour >= 0 && crate::charaslot::RAT_COSTUMES.contains(&(colour as usize));
    let read = ctx.registers_f[0].s();
    let answer = SCALE;
    crate::telemetry::sink::diag(format!(
        "[rat] HOLDSCALE a Pikachu is set up: color {} rat={rat}; the game read attack_4_hold_scale = {read}{}",
        colour,
        if rat { format!(", answered {answer} (its smashes' donors')") } else { String::new() }
    ));
    if rat {
        ctx.registers_f[0].set_s(answer);
    }
}

pub fn install() {
    // THE FIGHTER COMES FROM crate::stats's setup hook, so without it this would install, run at
    // every setup and never apply (review, 2026-10-21). lib.rs installs stats first.
    if !crate::stats::installed() {
        crate::telemetry::sink::diag(
            "[rat] HOLDSCALE NOT INSTALLED: crate::stats is not installed, and its setup hook is where the fighter comes from".into(),
        );
        return;
    }
    let first = SMASHES[0].2;
    if SMASHES.iter().any(|s| s.2 != first) {
        crate::telemetry::sink::diag(format!(
            "[rat] HOLDSCALE NOT INSTALLED: the smashes' donors disagree ({SMASHES:?}), and the game \
             applies one charge scale per fighter at setup -- this needs a per-move switch now"
        ));
        return;
    }
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let words = std::slice::from_raw_parts((text + SITE - 4) as *const u32, 4);
        if words != SITE_WORDS {
            crate::telemetry::sink::diag(format!(
                "[rat] HOLDSCALE NOT INSTALLED: the setup read at {SITE:#x} reads {words:08x?}, not {SITE_WORDS:08x?}"
            ));
            return;
        }
        SCALE = first;
        ENABLED = true;
    }
    skyline::install_hook!(setup_read);
}
