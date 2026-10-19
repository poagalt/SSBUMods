//! THE SECOND-FIGHT-LOAD HANG, FIXED AT THE ONE TEST THAT CAUSES IT.
//!
//! The hang: Rat of Doom, then another character, then Rat of Doom again, and the loading screen
//! never ends. telemetry/loadwatch caught it on 2026-10-19, repeated every five seconds until the
//! reboot:
//!
//!     LOADWATCH queued=0 | ... | master: rc=1 NOT-LOADED unload-pending | ...
//!
//! smashline loads a cloned weapon's donor module (Byleth's, for the bow) and spins on the main
//! thread until it is loaded, with no timeout (create_agent.rs:584/1081). The game's module thread
//! took the load command and did nothing with it, because of this test (13.0.5 main 0x22b67ac):
//!
//!     add   x8, x25, #0x133
//!     ldarb w8, [x8]
//!     tbnz  w8, #0, <loop top>        ; "unload pending": drop this load
//!
//! THE BYTE IS GARBAGE. The game sets +0x133 only in its unload (main 0x22b6fe8), only once the
//! refcount has reached 0, and in the same call takes the node out of the manager's tree. So a
//! module that is in the tree, held (refcount >= 1) and flagged is not a state the game makes. It
//! is smashline's: `load_fighter_module` builds the module as `Box::new(Module { .., isLoaded:
//! false })`, and skyline's `nn::ro::Module` ENDS at `isLoaded` (+0x132) -- +0x133 is struct
//! padding, never written, so it holds whatever the heap chunk held before. After another fighter's
//! match that is often his own freed module, flagged 1 by the game's unload just before it was
//! freed, and smashline's next module (same 0x138 bytes) lands on it. That is why the hang needs a
//! different character in between, and why it came and went: it depends on the allocator's reuse.
//!
//! So this clears the flag at that test for a module that is still held -- the one case the game's
//! own unload cannot produce -- and leaves every real unload alone. The five words at the site are
//! read before the hook goes in; on any other game version it is not installed and says so.
use skyline::hooks::InlineCtx;

const FLAG_TEST: usize = 0x22b67ac;
/// 13.0.5's words from FLAG_TEST: add x8, x25, #0x133 / ldarb w8, [x8] / tbnz w8, #0, -0x134 /
/// add x4, x25, #0x30 / add x0, sp, #0x20.
const SITE: [u32; 5] = [0x9104cf28, 0x08dffd08, 0x3707f668, 0x9100c324, 0x910083e0];

static mut CLEARED: u32 = 0;

unsafe fn module_name(module: *const u8) -> String {
    let name = module.add(0x30);
    let len = (0..32).position(|i| *name.add(i) == 0).unwrap_or(32);
    String::from_utf8_lossy(std::slice::from_raw_parts(name, len)).into_owned()
}

#[skyline::hook(offset = FLAG_TEST, inline)]
unsafe fn module_load_flag_test(ctx: &mut InlineCtx) {
    let module = ctx.registers[25].x() as *mut u8;
    if module.is_null() {
        return;
    }
    let flag = module.add(0x133);
    let refcount = *(module.add(0x134) as *const i32);
    if *flag != 0 && refcount >= 1 {
        *flag = 0;
        if CLEARED < 16 {
            CLEARED += 1;
            crate::telemetry::sink::diag(format!(
                "[rat] MODULEFLAG cleared a stale unload flag on '{}' (refcount {refcount}) -- smashline's \
                 uninitialised Module padding; without this the load is dropped and the fight load hangs",
                module_name(module)
            ));
        }
    }
}

pub fn install() {
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let code = (text + FLAG_TEST) as *const u32;
        let got: Vec<u32> = (0..SITE.len()).map(|i| *code.add(i)).collect();
        if got.as_slice() != SITE {
            crate::telemetry::sink::diag(format!(
                "[rat] MODULEFLAG not installed: main+{FLAG_TEST:#x} is {got:08x?}, 13.0.5 has {SITE:08x?}"
            ));
            return;
        }
        skyline::install_hook!(module_load_flag_test);
        crate::telemetry::sink::diag(format!(
            "[rat] MODULEFLAG armed at main+{FLAG_TEST:#x}: a held module's stale unload flag is cleared before the load test"
        ));
    }
}
