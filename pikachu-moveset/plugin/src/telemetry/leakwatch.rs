//! WHERE SMASHLINE'S DONOR-MODULE REFERENCES GO, logged at both ends.
//!
//! loadwatch shows the counts never coming back for three of the six clones. For Cloud (fusion
//! sword): 3 at the first load, 1 after the match. For Game & Watch (parachute, rescue): 6, then 4,
//! then climbing (14 by the end of one session). Byleth, Piranha Plant and Incineroar go 4 to 0
//! every match. smashline (v1.6.8 create_agent.rs) takes a reference with `load_fighter_module`
//! each time a weapon agent's creator returns no agent and the weapon has a code dependency, then
//! asks the creator again:
//!
//!   * the STATUS path (:1062) gives the reference back at once (`unload_fighter_module`) if the
//!     second ask is still empty, and otherwise when that agent is deleted (`wrap_deleter`);
//!   * the GAME / EFFECT / SOUND path (:583) builds a blank agent with `additional_module = None`
//!     if the second ask is still empty -- so nothing ever gives that reference back.
//!
//! The suspect is that second path: a donor whose module has no agent for some category leaks one
//! reference per such category per object. This logs what the GAME's creators return, from
//! underneath smashline (this plugin's `main` runs before smashline's, so its hooks wrap these),
//! and every unload with its caller. So the log shows each NULL -> load -> NULL pair, and which code
//! gives each reference back.
//!
//! LOG-ONLY: every hook calls through unchanged. The creators' entries are smashline's own 13.0.5
//! offsets (0x33abee0/0x33acde0/0x33add40/0x33aeca0 + 0x5b0). The dump has smashline's trampolines
//! over their first 16 bytes, so what is checked is the two words after them, identical in all
//! four, and that nothing has hooked the entry yet. The unload is checked in full.
use skyline::hooks::InlineCtx;
use smash::app::BattleObject;
use smash::lib::lua_const::*;
use smash::phx::Hash40;

const STATUS_CREATE: usize = 0x33ac490;
const GAME_CREATE: usize = 0x33ad390;
const EFFECT_CREATE: usize = 0x33ae2f0;
const SOUND_CREATE: usize = 0x33af250;
const UNLOAD_BY_NAME: usize = 0x22b6f60;

/// Words 4 and 5 of every creator (stp x29, x30, [sp, #0x80] / add x29, sp, #0x80).
const CREATE_TAIL: [u32; 2] = [0xa9087bfd, 0x910203fd];
/// `ldr x17, #8`, the first word of a skyline trampoline.
const TRAMPOLINE: u32 = 0x58000051;
const UNLOAD_HEAD: [u32; 6] = [0xa9bd57f6, 0xa9014ff4, 0xa9027bfd, 0x910083fd, 0x91018013, 0xaa0003f4];

const MASK: u64 = 0xff_ffff_ffff;
const DONORS: &[&str] = &["cloud", "gamewatch", "master", "packun", "gaogaen"];

/// `smashline_clone_weapon`'s file offset in the v1.6.8 NRO, so an unload's caller can be turned
/// into a smashline offset and read in its disassembly.
const SMASHLINE_ANCHOR_OFFSET: usize = 0x20e84;
static mut SMASHLINE_ANCHOR: usize = 0;
static mut LINES: u32 = 0;
const MAX_LINES: u32 = 3000;

/// (weapon kind, article, donor) for the six clones.
fn clone_of(kind: i32) -> Option<(&'static str, &'static str)> {
    let table = [
        (*WEAPON_KIND_CLOUD_FUSIONSWORD, "fusionsword", "cloud"),
        (*WEAPON_KIND_GAMEWATCH_PARACHUTE, "parachute", "gamewatch"),
        (*WEAPON_KIND_GAMEWATCH_RESCUE, "rescue", "gamewatch"),
        (*WEAPON_KIND_MASTER_BOW, "bow", "master"),
        (*WEAPON_KIND_PACKUN_SPIKEBALL, "spikeball", "packun"),
        (*WEAPON_KIND_GAOGAEN_ROPE, "rope", "gaogaen"),
    ];
    table.iter().find(|(k, _, _)| *k == kind).map(|(_, a, d)| (*a, *d))
}

fn state_of(donor: &str) -> String {
    match crate::telemetry::loadwatch::module_now(donor) {
        Some((rc, loaded)) => format!("rc={rc} {}", if loaded { "loaded" } else { "NOT-LOADED" }),
        None => "no node (or manager busy)".to_string(),
    }
}

unsafe fn log(line: String) {
    if LINES < MAX_LINES {
        LINES += 1;
        crate::telemetry::sink::diag(line);
    }
}

unsafe fn on_create(category: &str, object: *mut BattleObject, agent: *mut u8) {
    if object.is_null() {
        return;
    }
    let kind = (*object).kind as i32;
    let Some((article, donor)) = clone_of(kind) else {
        return;
    };
    log(format!(
        "[rat] LEAKWATCH create {category:<6} {article:<11} obj={:#x} -> {} | {donor}: {}",
        (*object).battle_object_id,
        if agent.is_null() { "NULL" } else { "agent" },
        state_of(donor)
    ));
}

#[skyline::hook(offset = STATUS_CREATE)]
unsafe fn create_status(object: *mut BattleObject, boma: *mut u8, lua_state: *mut u8) -> *mut u8 {
    let agent = call_original!(object, boma, lua_state);
    on_create("status", object, agent);
    agent
}

#[skyline::hook(offset = GAME_CREATE)]
unsafe fn create_game(object: *mut BattleObject, boma: *mut u8, lua_state: *mut u8) -> *mut u8 {
    let agent = call_original!(object, boma, lua_state);
    on_create("game", object, agent);
    agent
}

#[skyline::hook(offset = EFFECT_CREATE)]
unsafe fn create_effect(object: *mut BattleObject, boma: *mut u8, lua_state: *mut u8) -> *mut u8 {
    let agent = call_original!(object, boma, lua_state);
    on_create("effect", object, agent);
    agent
}

#[skyline::hook(offset = SOUND_CREATE)]
unsafe fn create_sound(object: *mut BattleObject, boma: *mut u8, lua_state: *mut u8) -> *mut u8 {
    let agent = call_original!(object, boma, lua_state);
    on_create("sound", object, agent);
    agent
}

/// The game's unload-by-name, which smashline's `unload_fighter_module` calls: (manager, &Hash40).
/// Read before it runs, so the count is the one it is about to decrement.
#[skyline::hook(offset = UNLOAD_BY_NAME, inline)]
unsafe fn unload_by_name(ctx: &mut InlineCtx) {
    let name_ptr = ctx.registers[1].x() as *const u64;
    if name_ptr.is_null() {
        return;
    }
    let hash = *name_ptr & MASK;
    let Some(name) = DONORS.iter().find(|n| Hash40::new(n).hash & MASK == hash) else {
        return;
    };
    let lr = ctx.registers[30].x() as usize;
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
    let caller = if lr >= text && lr < text + 0x3a0_0000 {
        format!("game main+{:#x}", lr - text)
    } else if SMASHLINE_ANCHOR != 0 && lr >= SMASHLINE_ANCHOR - SMASHLINE_ANCHOR_OFFSET
        && lr < SMASHLINE_ANCHOR - SMASHLINE_ANCHOR_OFFSET + 0x4c000
    {
        format!("smashline+{:#x}", lr - (SMASHLINE_ANCHOR - SMASHLINE_ANCHOR_OFFSET))
    } else {
        format!("{lr:#x}")
    };
    log(format!("[rat] LEAKWATCH unload {name:<9} before: {} | from {caller}", state_of(name)));
}

pub fn install() {
    unsafe {
        let mut anchor: usize = 0;
        let symbol = "smashline_clone_weapon\0";
        if skyline::nn::ro::LookupSymbol(&mut anchor as *mut usize, symbol.as_ptr()) == 0 {
            SMASHLINE_ANCHOR = anchor;
        }
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let word = |at: usize| *((text + at) as *const u32);
        for at in [STATUS_CREATE, GAME_CREATE, EFFECT_CREATE, SOUND_CREATE] {
            if word(at) == TRAMPOLINE || word(at + 0x10) != CREATE_TAIL[0] || word(at + 0x14) != CREATE_TAIL[1] {
                crate::telemetry::sink::diag(format!(
                    "[rat] LEAKWATCH not installed: main+{at:#x} is {:08x} .. {:08x} {:08x} (already hooked, or not 13.0.5)",
                    word(at), word(at + 0x10), word(at + 0x14)
                ));
                return;
            }
        }
        if (0..UNLOAD_HEAD.len()).any(|i| word(UNLOAD_BY_NAME + 4 * i) != UNLOAD_HEAD[i]) {
            crate::telemetry::sink::diag(format!("[rat] LEAKWATCH not installed: main+{UNLOAD_BY_NAME:#x} is not 13.0.5's unload"));
            return;
        }
        skyline::install_hooks!(create_status, create_game, create_effect, create_sound, unload_by_name);
        crate::telemetry::sink::diag(format!(
            "[rat] LEAKWATCH armed: 4 weapon-agent creators and unload-by-name; smashline anchor {:#x}",
            SMASHLINE_ANCHOR
        ));
    }
}
