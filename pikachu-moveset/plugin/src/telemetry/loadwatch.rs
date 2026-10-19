//! WHERE A HUNG FIGHT LOAD IS WAITING, read off the game's own module manager once a second.
//!
//! THE HANG (2026-10-17, and back 2026-10-19): Rat of Doom, then any other character, then Rat of
//! Doom again, and the loading screen never ends -- no crash report, no error. The 10-19 skyline
//! capture puts it exactly: the second Rat load logs `Loaded master`, `Loaded packun`, the spikeball
//! object initialising, and then nothing, where the good load went on to `Loaded gaogaen` and the
//! rope. Those loads are smashline's: creating a cloned weapon's agent whose code lives in a donor's
//! lua2cpp module calls `load_fighter_module(donor)` and then
//!
//!     while !is_fighter_module_loaded(donor) { sleep(1ms) }      (smashline create_agent.rs:584/1081)
//!
//! with no timeout -- on the main thread. `load_fighter_module` only bumps the refcount when the
//! manager's tree already has a node, and sends a load command otherwise; the manager's own thread
//! then reads `lua2cpp_<donor>.nro` through the resource service and sets the module's `isLoaded`.
//! So a stuck load is one of: a node present with `isLoaded` false and no command pending, a
//! command the manager never runs, or a resource read that never finishes. This says which.
//!
//! IT SAID, ON ITS FIRST HUNG LOAD (2026-10-19): `master: rc=1 NOT-LOADED unload-pending`, queue
//! empty, unchanged until the reboot -- a held module whose load the manager dropped because of a
//! flag byte smashline never initialises. Fixed in ../moduleflag.rs; this stays as the witness.
//!
//! LOG-ONLY. It never writes the manager, takes its lock with `TryLockMutex` so it can never block
//! the game, and reports "busy" when the lock is held -- which, if it never clears, is itself the
//! answer. Lines only when the state changes, plus a heartbeat every five seconds while any donor
//! module is present but not loaded.
//!
//! LAYOUT, READ FROM THE GAME AND FROM SMASHLINE v1.6.7/1.6.8 (its src/utils.rs, identical in both, drives the same object):
//!   manager       `**(main + 0x5327cd0)` (13.0.5)
//!   +0x38/+0x40   std::map<Hash40, nn::ro::Module*>: begin node, root (the end node's left)
//!   +0x60         its mutex (main 0x22b6f70: `add x19, x0, #0x60` then lock)
//!   +0xa8         the command deque's length (main 0x22b7058)
//!   map node      +0x0 left, +0x8 right, +0x20 key (40-bit hash, masked as main 0x22b6f98 does),
//!                 +0x28 the Module
//!   Module        +0x132 isLoaded, +0x133 unload pending (main 0x22b6ff0), +0x134 refcount
use smash::phx::Hash40;

const MANAGER_AT: usize = 0x5327cd0;
const DONORS: &[&str] = &["cloud", "gamewatch", "master", "packun", "gaogaen"];
const MASK: u64 = 0xff_ffff_ffff;

/// The manager's per-module word for `name`: (refcount, isLoaded, unload pending), or None when
/// the tree has no node for it.
unsafe fn module_state(manager: *const u8, name: &str) -> Option<(i32, bool, bool)> {
    let want = Hash40::new(name).hash & MASK;
    let end = manager.add(0x40);
    let mut node = *(end as *const *const u8);
    let mut best = end;
    // A lower_bound walk, as the game's own lookup does; bounded, since this reads without
    // stopping the threads that own the tree.
    for _ in 0..64 {
        if node.is_null() {
            break;
        }
        let key = *(node.add(0x20) as *const u64) & MASK;
        if key < want {
            node = *(node.add(0x8) as *const *const u8);
        } else {
            best = node;
            node = *(node as *const *const u8);
        }
    }
    if best == end || (*(best.add(0x20) as *const u64) & MASK) != want {
        return None;
    }
    let module = *(best.add(0x28) as *const *const u8);
    if module.is_null() {
        return None;
    }
    Some((
        *(module.add(0x134) as *const i32),
        *module.add(0x132) != 0,
        *module.add(0x133) != 0,
    ))
}

unsafe fn snapshot() -> String {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as *const u8;
    let holder = *(text.add(MANAGER_AT) as *const *const *const u8);
    if holder.is_null() || (*holder).is_null() {
        return "no module manager yet".to_string();
    }
    let manager = *holder;
    let mutex = manager.add(0x60) as *mut skyline::nn::os::MutexType;
    if !skyline::nn::os::TryLockMutex(mutex) {
        return "manager busy (lock held)".to_string();
    }
    let queued = *(manager.add(0xa8) as *const usize);
    // THE QUEUE'S SHAPE, for the 10-19 free-path abort. The command deque is libc++'s: +0x80 the
    // map's allocation (`__first_`), +0x88 its live start (`__begin_`), +0xa0 the start index. The
    // game pushes and pops from +0x88 (main 0x22b6ff4, 0x22b6694); smashline <= 1.6.8's
    // `load_fighter_module` indexes from +0x80. They agree until the worker has popped 0x200
    // commands, frees the front block and moves +0x88 on (main 0x22b66b8): from then on `skew` is
    // non-zero and every load smashline queues lands in freed memory. This is the witness.
    let first = *(manager.add(0x80) as *const usize);
    let begin = *(manager.add(0x88) as *const usize);
    let start = *(manager.add(0xa0) as *const usize);
    let skew = begin.wrapping_sub(first) / 8;
    let mut parts = vec![format!(
        "queued={queued} start={start:#x} skew={skew}{}",
        if skew != 0 { " SKEWED" } else { "" }
    )];
    for name in DONORS {
        parts.push(match module_state(manager, name) {
            Some((rc, loaded, unloading)) => format!(
                "{name}: rc={rc} {}{}",
                if loaded { "loaded" } else { "NOT-LOADED" },
                if unloading { " unload-pending" } else { "" }
            ),
            None => format!("{name}: -"),
        });
    }
    skyline::nn::os::UnlockMutex(mutex);
    parts.join(" | ")
}

/// One module's (refcount, isLoaded) for another probe to log next to its own line, read under the
/// same `TryLockMutex`. None when there is no manager, the lock is held, or the tree has no node.
pub(crate) fn module_now(name: &str) -> Option<(i32, bool)> {
    unsafe {
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as *const u8;
        let holder = *(text.add(MANAGER_AT) as *const *const *const u8);
        if holder.is_null() || (*holder).is_null() {
            return None;
        }
        let manager = *holder;
        let mutex = manager.add(0x60) as *mut skyline::nn::os::MutexType;
        if !skyline::nn::os::TryLockMutex(mutex) {
            return None;
        }
        let state = module_state(manager, name).map(|(rc, loaded, _)| (rc, loaded));
        skyline::nn::os::UnlockMutex(mutex);
        state
    }
}

pub fn install() {
    std::thread::spawn(|| {
        let mut last = String::new();
        let mut since = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let now = unsafe { snapshot() };
            since += 1;
            let waiting = now.contains("NOT-LOADED") || now.contains("busy");
            if now != last || (waiting && since >= 5) {
                crate::telemetry::sink::diag(format!(
                    "[rat] LOADWATCH {}{now}",
                    if now == last { "still: " } else { "" }
                ));
                last = now;
                since = 0;
            }
        }
    });
}
