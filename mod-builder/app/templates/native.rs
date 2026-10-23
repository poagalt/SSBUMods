//! RUNNING A SOURCE FIGHTER'S OWN STATUS CODE ON THIS CHARACTER (mod-builder's native specials).
//!
//! A special with its own status machine (class 3) was the move the builder could not generate:
//! transcribing decompiled status code is "correct and still wrong" (mod-builder/PLAN.md, "the hard
//! class"). This does not transcribe it. It runs the source fighter's OWN compiled functions, out of
//! the source's own `lua2cpp_<source>.nro`, on this character -- the same code the game runs for the
//! source -- and translates only what is the source's and not the host's:
//!
//! * THE MODULE. A fighter's code module is loaded only while that fighter is in the match, so this
//!   loads it the way smashline does for a cloned weapon's donor (smashline's `utils.rs`
//!   `load_fighter_module`, credited, 13.0.5 offsets): the game's own dynamic module manager, its own
//!   map of modules, its own load command and event. The tree insert links the node and lets the
//!   game's own libc++ `__tree_balance_after_insert` balance it, as smash-rs's `Tree::insert` does.
//!   The new module's bytes are allocated zeroed, so the +0x133 "unload pending" byte that smashline's
//!   uninitialised padding left as garbage (the second-fight-load hang, pikachu-moveset
//!   src/moduleflag.rs) is 0 here from the start.
//!
//! * THE FUNCTIONS. Each status line is registered with smashline as an ordinary status script
//!   whose body calls the source's function at its offset in the module (mod-builder/app/needs.py
//!   reads the offsets out of the source's own status map). A line the HOST registers for the same
//!   status and the source does not is a no-op returning 0, which is what the source's status has
//!   there: Fox's SPECIAL_HI has init/exec/exec_stop/fix_camera, Mario's has pre/main/end only.
//!
//! * THE PARAMS. The source's code reads its numbers through `WorkModule::get_param_*` off the
//!   accessor it runs on -- this character's -- whose table is the host's. The hooks below answer
//!   the source's own values for the param objects its code names (mod-builder/app/needs.py), on
//!   this character's costumes only, exactly as Rat of Doom's `src/params` answers Incineroar's.
//!
//! * THE ARTICLES. Article ids are numbered per fighter like status kinds: Mario's Cappy is 5, and
//!   Fox's 5 is his Final Smash's Arwing shot -- which Mario's up-B, run on Fox, launched 30% of the
//!   time (its `cappy_prob`), leaving Fox grounded after one hit (first hardware test, 2026-10-21).
//!   So while a native status runs on this character, every ArticleModule call that takes an article
//!   id (native_articles.rs, generated from the bindings: 41 of them, less the phx::Vector3f ones)
//!   gets the source's CLONE for a source article that is cloned (crate::articles), and does
//!   nothing for one that is not (a cosmetic article, no hitbox in any script).
//!
//! * THE SCRIPTS. A native move's game/effect/sound/expression scripts are the source's own compiled
//!   ones too, out of the same module (needs.acmd_map reads where each is registered). The dumped
//!   text the builder otherwise ports cannot be trusted for structure: Mario's dumped up-B puts its
//!   frame-3 hits and its SA_SET(AIR) under the 30% CAPPY flag, and Fox, running Mario's status
//!   code with that script, stayed on the ground after one hit most of the time it was grounded
//!   (Ultimate Frame Data: those hits are every up-B's, frames 3-6). The compiled script has no such
//!   error. Each registered script is a wrapper `fn(agent, variadic)` that, given a variadic with no
//!   format, calls the body with the agent: so it is called that way, inside the script context
//!   smashline runs its own scripts in, where frame() and wait() work. The dumped port stays as the
//!   fallback for a script whose bones the host lacks, or when the module is not loaded.
//!
//! * THE INSTANCE WORK. Each fighter's instance-work arrays end at its own *_TERM, so a source slot
//!   past the host's end has no room on the host. Those slots (SHIM_* in the table: only ones no
//!   other status of the source touches, mod-builder/app/needs.py) live in a side table per player
//!   instead, behind every WorkModule accessor, cleared at each start.
//!
//! * THE FALLBACK. If the source module has not loaded, a line runs the host's own function for that
//!   status instead (smashline::original_status): the host's move, not a broken one.
use std::alloc::{alloc_zeroed, Layout};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use smash::app::{lua_bind::*, utility, BattleObjectModuleAccessor};
use smash::lib::{lua_const::*, L2CValue};
use smash::lua2cpp::L2CFighterCommon;

include!("native_table.rs");

// ---- the game's dynamic module manager (smashline utils.rs, 13.0.5) ----------------------------

#[repr(C)]
struct Node {
    left: *mut Node,
    right: *mut Node,
    parent: *mut Node,
    is_black: bool,
    _pad: [u8; 7],
    key: u64,
    value: *mut u8,
}

/// libc++ `std::map<Hash40, nn::ro::Module*>`: the leftmost node, the end node (whose left child is
/// the root, so the root's field IS the end node), the size.
#[repr(C)]
struct Map {
    begin: *mut Node,
    root: *mut Node,
    size: usize,
}

#[repr(C)]
struct Command {
    id: u32,
    arg: u64,
}

#[repr(C)]
struct Deque {
    start: *mut *mut Command,
    begin: *mut *mut Command,
    end: *mut *mut Command,
    end_cap: *mut *mut Command,
    start_index: usize,
    len: usize,
}

#[skyline::from_offset(0x22b59c0)]
fn extend_deque(deque: *mut Deque);

#[skyline::from_offset(0x353e330 + 0x5B0)]
fn get_search_path_index(index: &mut u32, bytes: *const u8);

#[skyline::from_offset(0x353e4e0 + 0x5B0)]
fn get_file_path_from_search_path(search_path: u32) -> u32;

#[skyline::from_offset(0x3540450 + 0x5B0)]
fn add_to_res_service(filesystem: *mut u64, file_path: u32);

extern "C" {
    #[link_name = "_ZN2nn2os11SignalEventEPNS0_9EventTypeE"]
    fn signal_event(event: u64);
    #[link_name = "_ZNSt3__127__tree_balance_after_insertIPNS_16__tree_node_baseIPvEEEEvT_S5_"]
    fn balance_after_insert(root: *mut Node, node: *mut Node);
}

unsafe fn text() -> *mut u8 {
    skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as *mut u8
}

unsafe fn manager() -> *mut u64 {
    **text().add(0x5327cd0).cast::<*mut *mut u64>()
}

unsafe fn load_file(name: &str) {
    let mut search_path = 0u32;
    let bytes = format!("{}\0", name);
    get_search_path_index(&mut search_path, bytes.as_ptr());
    let file_path = get_file_path_from_search_path(search_path);
    if file_path != 0xFFFFFF {
        add_to_res_service(*text().add(0x5332f20).cast::<*mut u64>(), file_path);
    }
}

unsafe fn find(map: *mut Map, key: u64) -> *mut Node {
    let mut n = (*map).root;
    while !n.is_null() {
        if key < (*n).key {
            n = (*n).left;
        } else if key > (*n).key {
            n = (*n).right;
        } else {
            return n;
        }
    }
    std::ptr::null_mut()
}

/// libc++'s `__find_equal` then `__insert_node_at`, the balancing left to the game's own libc++.
unsafe fn insert(map: *mut Map, key: u64, value: *mut u8) {
    let end_node = (&mut (*map).root) as *mut *mut Node as *mut Node;
    let mut parent = end_node;
    let mut slot: *mut *mut Node = &mut (*map).root;
    let mut n = (*map).root;
    while !n.is_null() {
        parent = n;
        if key < (*n).key {
            slot = &mut (*n).left;
            n = (*n).left;
        } else if key > (*n).key {
            slot = &mut (*n).right;
            n = (*n).right;
        } else {
            return;
        }
    }
    let node = Box::leak(Box::new(Node {
        left: std::ptr::null_mut(),
        right: std::ptr::null_mut(),
        parent,
        is_black: false,
        _pad: [0; 7],
        key,
        value,
    })) as *mut Node;
    *slot = node;
    if !(*(*map).begin).left.is_null() {
        (*map).begin = (*(*map).begin).left;
    }
    balance_after_insert((*map).root, *slot);
    (*map).size += 1;
}

/// The source's module, loaded (or its reference taken) through the game's own manager.
unsafe fn request_module(name: &str) -> *mut u8 {
    let manager = manager();
    let map = manager.add(0x38 / 8) as *mut Map;
    let key = smash::hash40(name);
    let found = find(map, key);
    if !found.is_null() {
        let module = (*found).value;
        *(module.add(0x134) as *mut i32) += 1;
        return module;
    }
    load_file(&format!("prebuilt:/nro/release/lua2cpp_{}.nro", name));
    // nn::ro::Module, 0x138 bytes: the name at +0x30, isLoaded at +0x132, the manager's refcount at
    // +0x134. Zeroed, so +0x133 (its "unload pending" test) starts clear.
    let module = alloc_zeroed(Layout::from_size_align(0x138, 8).unwrap());
    let n = name.len().min(0xff);
    std::ptr::copy_nonoverlapping(name.as_ptr(), module.add(0x30), n);
    *(module.add(0x134) as *mut i32) = 1;
    insert(map, key, module);
    let deque = &mut *(manager.add(0x80 / 8) as *mut Deque);
    let distance = if deque.end.offset_from(deque.start) != 0 {
        deque.end.offset_from(deque.start) * 0x100 - 1
    } else {
        0
    };
    let next_index = deque.start_index + deque.len;
    if next_index as isize == distance {
        extend_deque(deque);
    }
    *(*deque.start.add(next_index / 0x100)).add(next_index & 0xFF) = Command { id: 3, arg: module as u64 };
    deque.len += 1;
    signal_event(**(manager.add(0x50 / 8) as *const *const u64));
    module
}

unsafe fn module_base(module: *mut u8) -> u64 {
    if !*(module.add(0x132) as *const bool) {
        return 0;
    }
    let object = *(module as *const *const u8);
    if object.is_null() {
        return 0;
    }
    *(object.add(0x20) as *const u64)
}

/// The source's module base, loading it on first need: waits up to two seconds (smashline waits
/// without a limit), and 0 means "not loaded" -- the caller falls back to the host's own line.
pub unsafe fn base(source: usize) -> u64 {
    let s = &SOURCES[source];
    let b = s.base.load(Ordering::Acquire);
    if b != 0 {
        return b;
    }
    let module = request_module(s.name);
    let start = Instant::now();
    loop {
        let b = module_base(module);
        if b != 0 {
            s.base.store(b, Ordering::Release);
            return b;
        }
        if start.elapsed() > Duration::from_secs(2) {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// On each of this character's starts: take the source modules again and read their bases afresh,
/// so the first special does not pay for the load and no base outlives its module. A reference per
/// start is what smashline takes for a weapon's donor, once per use; the game may drop its own at a
/// match's end, and a base cached across that would point at freed code.
///
/// One line per start goes to sd:/ultimate/mod-builder/<crate>-native.log -- during the loading
/// screen, never in play (the game thread does not touch the card mid-match: the whip lag) -- so a
/// test that goes wrong still says whether the source module loaded, where, and how fast.
pub unsafe extern "C" fn on_start(_fighter: &mut L2CFighterCommon) {
    // A start (a match's, or a respawn's) is in no source's code.
    if INSIDE == _fighter.module_accessor as usize {
        INSIDE = 0;
    }
    clear_side(_fighter);
    install_commands(_fighter);
    let mut line = String::new();
    for (i, s) in SOURCES.iter().enumerate() {
        s.base.store(0, Ordering::Release);
        let t = Instant::now();
        let b = base(i);
        line += &format!("{}={} ({} ms) ", s.name, if b != 0 { format!("0x{:x}", b) } else { "NOT LOADED".to_string() }, t.elapsed().as_millis());
    }
    crate::cardlog::line(LOG_PATH, format!("start: {}", line));
}

/// The source's function at `offset`, or None when its module is not loaded.
pub unsafe fn function(source: usize, offset: usize) -> Option<unsafe extern "C" fn(&mut L2CFighterCommon) -> L2CValue> {
    let b = base(source);
    if b == 0 {
        return None;
    }
    Some(std::mem::transmute::<usize, unsafe extern "C" fn(&mut L2CFighterCommon) -> L2CValue>(b as usize + offset))
}

/// A line function taking one L2CValue (CheckDamage, NotifyEventGimmick), as the source registered it.
pub unsafe fn function1(source: usize, offset: usize) -> Option<unsafe extern "C" fn(&mut L2CFighterCommon, &L2CValue) -> L2CValue> {
    let b = base(source);
    if b == 0 {
        return None;
    }
    Some(std::mem::transmute::<usize, unsafe extern "C" fn(&mut L2CFighterCommon, &L2CValue) -> L2CValue>(b as usize + offset))
}

/// A line function taking two (CheckAttack, OnChangeLr, LeaveStop).
pub unsafe fn function2(source: usize, offset: usize) -> Option<unsafe extern "C" fn(&mut L2CFighterCommon, &L2CValue, &L2CValue) -> L2CValue> {
    let b = base(source);
    if b == 0 {
        return None;
    }
    Some(std::mem::transmute::<usize, unsafe extern "C" fn(&mut L2CFighterCommon, &L2CValue, &L2CValue) -> L2CValue>(b as usize + offset))
}

/// The source's compiled script at `offset`, called as the engine calls a registered script, or
/// false when its module is not loaded (the caller then runs the dumped port).
///
/// NOT INSIDE THE SOURCE'S CONTEXT. A game script does not return at frame() or wait(): it is
/// suspended there and resumed on a later frame, and a status that ends first abandons it. Marking
/// the fighter as inside the source here left the mark set for good: every request after Meta
/// Knight's loop was cut short by a ledge grab read as his ("metaknight asks ... RUN"), and after one
/// of Ridley's scripts was abandoned Mythra's request for her 0x1E7 was taken as Ridley's and entered
/// Fox's FINAL_READY (Helper Test move log, 2026-10-22). The script runs while the fighter is in the
/// source's status, and that status is what says whose numbering applies (context).
pub unsafe fn script(source: usize, offset: usize, agent: &mut smash::lua2cpp::L2CAgentBase) -> bool {
    let b = base(source);
    if b == 0 {
        return false;
    }
    let f = std::mem::transmute::<usize, unsafe extern "C" fn(&mut smash::lua2cpp::L2CAgentBase, *mut u64)>(b as usize + offset);
    // lib::utility::Variadic with no format: the wrapper skips its argument push and runs the body.
    let mut variadic = [0u64; 8];
    f(agent, variadic.as_mut_ptr());
    true
}

/// Source `source`'s status function, called with its own status numbering in view (`REMAP`).
pub unsafe fn run(fighter: &mut L2CFighterCommon, source: usize, f: unsafe extern "C" fn(&mut L2CFighterCommon) -> L2CValue) -> L2CValue {
    run_with(fighter, source, |fighter| f(fighter))
}

/// The same for a line of any signature: `call` makes the call.
pub unsafe fn run_with(fighter: &mut L2CFighterCommon, source: usize, call: impl FnOnce(&mut L2CFighterCommon) -> L2CValue) -> L2CValue {
    let outer = (INSIDE, SOURCE);
    INSIDE = fighter.module_accessor as usize;
    SOURCE = source;
    let swapped = if REMAP.is_empty() { None } else { Some(present_source(fighter)) };
    let r = call(fighter);
    if let Some(saved) = swapped {
        restore(fighter, saved);
    }
    (INSIDE, SOURCE) = outer;
    r
}

/// The resets a source's override of a COMMON status makes to its own instance work, which the
/// host's line of that status does not make: Wolf's Landing main clears his reflector-landing flag
/// and then runs common's Landing, and Fox's Landing knows nothing of Wolf's flag. Made on this
/// character before the host's own line runs (the generator registers the line), inside the
/// source's context, so a slot kept in the side table is the one reset. (source, op, id, value):
/// op 0 off_flag, 1 on_flag, 2 set_int, 3 set_float (mod-builder/app/needs.py, reset_ops).
pub unsafe fn resets(fighter: &mut L2CFighterCommon, ops: &[(usize, u8, i32, f32)]) {
    let boma = fighter.module_accessor;
    if !ours(boma) {
        return;
    }
    let outer = (INSIDE, SOURCE);
    INSIDE = boma as usize;
    for (source, op, id, value) in ops {
        SOURCE = *source;
        match op {
            0 => WorkModule::off_flag(boma, *id),
            1 => WorkModule::on_flag(boma, *id),
            2 => WorkModule::set_int(boma, *value as i32, *id),
            _ => WorkModule::set_float(boma, *value, *id),
        }
    }
    (INSIDE, SOURCE) = outer;
}

// ---- status numbering: the source's own, while its code runs (REMAP) ---------------------------
//
// STATUS KINDS ARE NUMBERED PER FIGHTER FROM THE SAME BASE, so a source's own status can land on one
// the host still uses (Incineroar's side-B 0x1E1 is Fox's up-B). The generator then installs it at a
// free number instead (`REMAP`: (the source's number, the number here)), and while the source's
// code runs it sees its own numbering at every boundary it uses:
//   * requests: `fighter.change_status` reaches StatusModule::change_status_request_from_script
//     through common's change_status_common (6,302 call sites in the fighter modules), and
//     change_status_request / _force / set_status_kind_interrupt directly;
//   * reads: StatusModule::status_kind / prev_status_kind / status_kind_next / _interrupt;
//   * the inline reads of globalTable[0xb] (the status kind, the NEXT one inside an end line) and
//     [0xa] (the previous), which no hook sees: 409 fighter status functions compare those with
//     their own kinds. They are swapped for the call and put back after.
// Within the source's functions and statuses only (`context`). Outside them the host's code sees the
// real numbers. The one exposure left: the host's own per-frame code asking `status_kind` while this
// fighter is in a remapped status sees the source's number, which can equal one of the host's own.
// A host status whose number equals one of the source's remapped ones is shown to the source as
// ALIAS + number, so its comparisons cannot mistake it for its own.

/// The fighter whose source code is running, or 0, and which source (an index into SOURCES): REMAP is
/// per source, because two sources can number their own statuses alike.
static mut INSIDE: usize = 0;
static mut SOURCE: usize = 0;
/// For in_native: the real status, never translated.
static mut RAW: bool = false;
const ALIAS: i32 = 0x4000;

/// Whose numbering this fighter's status calls are in right now: Some(source) inside one of the
/// source's functions called through `run`/`script`, AND while the fighter is in one of the
/// source's statuses at all -- because a status's main usually just registers its main loop, and
/// the engine then calls that loop every frame directly, where no wrapper is. None otherwise.
unsafe fn context(boma: *mut BattleObjectModuleAccessor) -> Option<usize> {
    if RAW || REMAP.is_empty() || !ours(boma) {
        return None;
    }
    // The status first: while the fighter is in a source's status, that source's numbering, whatever
    // else ran last. The mark only for the source's lines on statuses that are not its own (its
    // resets on the host's common lines).
    RAW = true;
    let k = StatusModule::status_kind(boma);
    RAW = false;
    if let Some((_, src)) = NATIVE_SOURCE.iter().find(|(h, _)| *h == k) {
        return Some(*src);
    }
    if INSIDE == boma as usize {
        return Some(SOURCE);
    }
    None
}

/// Source `source`'s (its number, the number here) pairs.
fn moved(source: usize) -> impl Iterator<Item = (i32, i32)> {
    REMAP.iter().filter(move |r| r.0 == source).map(|r| (r.1, r.2))
}

/// The number source `source`'s code should see for a status here.
fn to_source(source: usize, kind: i32) -> i32 {
    if let Some((s, _)) = moved(source).find(|(_, h)| *h == kind) {
        return s;
    }
    if moved(source).any(|(s, _)| s == kind) {
        return ALIAS + kind;
    }
    kind
}

/// The status here that a number from source `source`'s code means.
fn to_here(source: usize, kind: i32) -> i32 {
    if let Some((_, h)) = moved(source).find(|(s, _)| *s == kind) {
        return h;
    }
    if kind >= ALIAS && moved(source).any(|(s, _)| s == kind - ALIAS) {
        return kind - ALIAS;
    }
    kind
}

const GT_STATUS_KIND: i32 = 0xb;
const GT_PREV_STATUS_KIND: i32 = 0xa;
/// The pad's command flags this frame (CMD_CAT4), and the command checker the common statuses call
/// (CHECK_SPECIAL_COMMAND), as every fighter with inputs uses them (SSBU Mod Workshop, episode 45).
const GT_CMD_CAT4: i32 = 0x23;
const GT_CHECK_SPECIAL_COMMAND: i32 = 0x3c;

/// One input version a native port brings (generate: needs.COMMANDS, in COMMANDS).
pub struct InputCommand {
    pub cat4: i32,
    pub term: i32,
    /// A second term that also lets it in (Kazuya's 623 family: side OR down special), 0 for none.
    pub term2: i32,
    /// The status it enters, at its number here (after any remapping).
    pub kind: i32,
    /// The source's checker takes it in the air too.
    pub air: bool,
    /// The source's checker also asks sub_transition_term_id_cont_disguise (Kazuya's does not).
    pub disguise: bool,
}

/// THE INPUTS, AS THE SOURCE ENABLES THEM: its agent init turns on
/// FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND, without which the pad never reports a command,
/// and stores its checker at global_table[0x3C]. Ours goes there instead, for this character only
/// (on_start runs for its costumes). `.assign` writes the slot through the engine's own operator=;
/// an L2CValue is not the slot's size (see set_slot).
unsafe fn install_commands(fighter: &mut L2CFighterCommon) {
    if COMMANDS.is_empty() {
        return;
    }
    WorkModule::on_flag(fighter.module_accessor, *FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND);
    fighter.global_table[GT_CHECK_SPECIAL_COMMAND].assign(&L2CValue::Ptr(check_special_command as *const () as _));
}

/// THE FLAG, EVERY FRAME: modders found setting it once at the start did not hold on every body
/// (Bayonetta, in smashline 2), and only a per-frame set did (discord-research-2026-10-22.md).
pub unsafe extern "C" fn commands_frame(fighter: &mut L2CFighterCommon) {
    if !COMMANDS.is_empty() {
        WorkModule::on_flag(fighter.module_accessor, *FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND);
    }
}

/// The sources' checkers, branch for branch (needs.COMMANDS): the flag in this frame's cat4, the
/// transition term enabled, sub_transition_term_id_cont_disguise, then change_status(kind, true) and
/// true. The first that matches wins, in the sources' own order (Ryu tests 41236 before 236).
unsafe extern "C" fn check_special_command(fighter: &mut L2CFighterCommon) -> L2CValue {
    let cat4 = fighter.global_table[GT_CMD_CAT4].get_i32();
    let air = StatusModule::situation_kind(fighter.module_accessor) == *SITUATION_KIND_AIR;
    for c in COMMANDS.iter() {
        if cat4 & c.cat4 == 0 || (air && !c.air) {
            continue;
        }
        let enabled = WorkModule::is_enable_transition_term(fighter.module_accessor, c.term)
            || (c.term2 != 0 && WorkModule::is_enable_transition_term(fighter.module_accessor, c.term2));
        if !enabled {
            continue;
        }
        if c.disguise && !fighter.sub_transition_term_id_cont_disguise(cat4.into()).get_bool() {
            continue;
        }
        fighter.change_status(c.kind.into(), true.into());
        return true.into();
    }
    false.into()
}

/// The engine's table slot is 16 bytes; a smash-rs L2CValue is 24 (memory: globaltable write scope),
/// so only the slot's own 16 are written.
unsafe fn set_slot(slot: &mut L2CValue, value: i32) {
    let v: L2CValue = value.into();
    std::ptr::copy_nonoverlapping(&v as *const L2CValue as *const u8, slot as *mut L2CValue as *mut u8, 16);
}

/// (the real values, the ones shown) of the two slots.
unsafe fn present_source(fighter: &mut L2CFighterCommon) -> ([i32; 2], [i32; 2]) {
    let saved = [fighter.global_table[GT_STATUS_KIND].get_i32(), fighter.global_table[GT_PREV_STATUS_KIND].get_i32()];
    let mut shown = saved;
    for (i, idx) in [GT_STATUS_KIND, GT_PREV_STATUS_KIND].iter().enumerate() {
        shown[i] = to_source(SOURCE, saved[i]);
        if shown[i] != saved[i] {
            set_slot(&mut fighter.global_table[*idx], shown[i]);
        }
    }
    (saved, shown)
}

/// Each slot back to its real value -- only where it still holds what was shown: a status change
/// forced inside the call writes the new status there, and that write is the engine's to keep.
unsafe fn restore(fighter: &mut L2CFighterCommon, (saved, shown): ([i32; 2], [i32; 2])) {
    for (i, idx) in [GT_STATUS_KIND, GT_PREV_STATUS_KIND].iter().enumerate() {
        if shown[i] != saved[i] && fighter.global_table[*idx].get_i32() == shown[i] {
            set_slot(&mut fighter.global_table[*idx], saved[i]);
        }
    }
}

// THE READS ANSWER IN THE SOURCE'S NUMBERING ONLY TO THE SOURCE'S OWN CODE. Common's status system
// asks the same functions every frame: sys_line_status_shift_control reads status_kind_interrupt
// for the status being entered and installs THAT number's lines. While Fox was still in Meta
// Knight's SPECIAL_HI it was answered in his numbering, 0x1E8 for the loop installed at 0x1EB, and
// it installed Fox's FINAL_SCENE01 lines: the init crashed in FighterSpecializer_Fox::
// final_scene01_init (Remap Test, crash report 01792716889, 2026-10-22). Mythra's neutral special
// got Fox's FINAL_READY lines the same way ("activates Fox's Final Smash"). So a read is translated
// only when its return address is in the source module's code; requests still are whoever makes
// them, because their numbers come from the source.

/// The return address of the hook's caller: the first thing a hook does, before any call of its
/// own replaces x30 (skyline's replace hooks are entered by a branch, so x30 is the caller's).
macro_rules! caller {
    () => {{
        let lr: u64;
        core::arch::asm!("mov {}, x30", out(reg) lr, options(nomem, nostack, preserves_flags));
        lr
    }};
}

/// The source whose numbering a read from `lr` should get: the context's, when `lr` is in that
/// source's own code.
unsafe fn read_context(boma: *mut BattleObjectModuleAccessor, lr: u64) -> Option<usize> {
    let src = context(boma)?;
    let b = SOURCES[src].base.load(Ordering::Acquire);
    if b != 0 && lr >= b && lr < b + SOURCES[src].text {
        Some(src)
    } else {
        None
    }
}

#[skyline::hook(replace = StatusModule::status_kind)]
unsafe fn fb_status_kind(boma: *mut BattleObjectModuleAccessor) -> i32 {
    let lr = caller!();
    let k = original!()(boma);
    match read_context(boma, lr) { Some(src) => to_source(src, k), None => k }
}

#[skyline::hook(replace = StatusModule::prev_status_kind)]
unsafe fn fb_prev_status_kind(boma: *mut BattleObjectModuleAccessor, n: u32) -> i32 {
    let lr = caller!();
    let k = original!()(boma, n);
    match read_context(boma, lr) { Some(src) => to_source(src, k), None => k }
}

#[skyline::hook(replace = StatusModule::status_kind_next)]
unsafe fn fb_status_kind_next(boma: *mut BattleObjectModuleAccessor) -> i32 {
    let lr = caller!();
    let k = original!()(boma);
    match read_context(boma, lr) { Some(src) => to_source(src, k), None => k }
}

#[skyline::hook(replace = StatusModule::status_kind_interrupt)]
unsafe fn fb_status_kind_interrupt(boma: *mut BattleObjectModuleAccessor) -> u64 {
    let lr = caller!();
    let k = original!()(boma);
    match read_context(boma, lr) { Some(src) => to_source(src, k as i32) as u64, None => k }
}

/// The status a request from the source's code means here, the first REMAP_LOG_MAX translations
/// logged (LOG_PATH): the evidence, after a hardware test, that the source's requests were seen.
static mut REMAP_LOGGED: usize = 0;
const REMAP_LOG_MAX: usize = 16;

unsafe fn request_here(boma: *mut BattleObjectModuleAccessor, kind: i32, via: &str) -> i32 {
    let Some(src) = context(boma) else { return kind };
    let k = to_here(src, kind);
    if k != kind && REMAP_LOGGED < REMAP_LOG_MAX {
        REMAP_LOGGED += 1;
        crate::cardlog::line(LOG_PATH, format!("remap: {} {} 0x{:x} -> 0x{:x}", SOURCES[src].name, via, kind, k));
    }
    // Every one, in the move log beside the status changes it causes (templates/movelog.rs).
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    crate::movelog::note(format!("p{} {} asks {} {:#x}: {:#x} here", entry, SOURCES[src].name, via, kind, k));
    k
}

#[skyline::hook(replace = StatusModule::change_status_request_from_script)]
unsafe fn fb_change_status_request_from_script(boma: *mut BattleObjectModuleAccessor, kind: i32, arg: bool) -> u64 {
    let k = request_here(boma, kind, "change_status_request_from_script");
    original!()(boma, k, arg)
}

#[skyline::hook(replace = StatusModule::change_status_request)]
unsafe fn fb_change_status_request(boma: *mut BattleObjectModuleAccessor, kind: i32, arg: bool) -> u64 {
    let k = request_here(boma, kind, "change_status_request");
    original!()(boma, k, arg)
}

#[skyline::hook(replace = StatusModule::change_status_force)]
unsafe fn fb_change_status_force(boma: *mut BattleObjectModuleAccessor, kind: i32, arg: bool) -> u64 {
    let k = request_here(boma, kind, "change_status_force");
    original!()(boma, k, arg)
}

#[skyline::hook(replace = StatusModule::set_status_kind_interrupt)]
unsafe fn fb_set_status_kind_interrupt(boma: *mut BattleObjectModuleAccessor, kind: i32) {
    let k = request_here(boma, kind, "set_status_kind_interrupt");
    original!()(boma, k)
}

/// A line the source's status does not have.
pub unsafe extern "C" fn blank(_fighter: &mut L2CFighterCommon) -> L2CValue {
    0.into()
}

/// The same, for the lines that take arguments (smashline's markers): CheckDamage and
/// NotifyEventGimmick one L2CValue, CheckAttack, OnChangeLr and LeaveStop two.
pub unsafe extern "C" fn blank1(_fighter: &mut L2CFighterCommon, _a: &L2CValue) -> L2CValue {
    0.into()
}

pub unsafe extern "C" fn blank2(_fighter: &mut L2CFighterCommon, _a: &L2CValue, _b: &L2CValue) -> L2CValue {
    0.into()
}

// ---- the source's params, on this character only -----------------------------------------------

unsafe fn ours(boma: *mut BattleObjectModuleAccessor) -> bool {
    if boma.is_null() || utility::get_category(&mut *boma) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return false;
    }
    if utility::get_kind(&mut *boma) != HOST_KIND {
        return false;
    }
    let colour = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_COLOR);
    colour >= 0 && crate::COSTUMES.contains(&(colour as usize))
}

fn param(object: u64, key: u64) -> Option<f64> {
    PARAMS.iter().find(|p| p.0 == object && p.1 == key).map(|p| p.2)
}

#[skyline::hook(replace = WorkModule::get_param_int)]
unsafe fn fb_get_param_int(boma: *mut BattleObjectModuleAccessor, object: u64, key: u64) -> i32 {
    if let Some(v) = param(object, key) {
        if ours(boma) {
            return v as i32;
        }
    }
    original!()(boma, object, key)
}

#[skyline::hook(replace = WorkModule::get_param_float)]
unsafe fn fb_get_param_float(boma: *mut BattleObjectModuleAccessor, object: u64, key: u64) -> f32 {
    if let Some(v) = param(object, key) {
        if ours(boma) {
            return v as f32;
        }
    }
    original!()(boma, object, key)
}

// ---- the host's articles, out of the source's reach -------------------------------------------

unsafe fn in_native(boma: *mut BattleObjectModuleAccessor) -> bool {
    if !ours(boma) {
        return false;
    }
    // The real status: NATIVE_KINDS holds the numbers here, which the status_kind hook would show
    // the source's code in its own numbering.
    RAW = true;
    let k = StatusModule::status_kind(boma);
    RAW = false;
    NATIVE_KINDS.contains(&k)
}

/// The item an article id makes instead, inside a native status (NATIVE_ITEMS: Link's bomb is an
/// item, ITEM_KIND_LINKBOMB), or None. The guard then makes and holds it through ItemModule.
pub unsafe fn item(boma: *mut BattleObjectModuleAccessor, article: i32) -> Option<i32> {
    if NATIVE_ITEMS.is_empty() || !in_native(boma) {
        return None;
    }
    // Per source, as articles are numbered: whose status this is.
    RAW = true;
    let k = StatusModule::status_kind(boma);
    RAW = false;
    let source = NATIVE_SOURCE.iter().find(|(h, _)| *h == k).map(|(_, s)| *s)?;
    NATIVE_ITEMS.iter().find(|(s, a, _)| *s == source && *a == article).map(|(_, _, kind)| *kind)
}

/// An article call made with `article`: None outside a native status (the call is the host's own and
/// passes through); inside one, Some(the clone's id) for a source article that is cloned
/// (crate::articles), Some(None) for one that is not -- which then does nothing.
pub unsafe fn article(boma: *mut BattleObjectModuleAccessor, article: i32) -> Option<Option<i32>> {
    if !in_native(boma) {
        return None;
    }
    let r = NATIVE_ARTICLES.iter().find(|(src, _)| *src == article).and_then(|(_, n)| clone_id(*n));
    // A source's article the guard keeps it from: once per article a boot, in the move log.
    if r.is_none() && (0..64).contains(&article) && DECLINED & (1u64 << article) == 0 {
        DECLINED |= 1u64 << article;
        crate::movelog::note(format!("the source's code asked for its article {:#x}: nothing made (not cloned here)", article));
    }
    Some(r)
}

static mut DECLINED: u64 = 0;

#[path = "native_articles.rs"]
mod articles_guard;

// ---- instance work past the host's arrays ------------------------------------------------------

static mut SIDE_INT: [[i64; 32]; 8] = [[0; 32]; 8];
static mut SIDE_FLOAT: [[f32; 32]; 8] = [[0.0; 32]; 8];
static mut SIDE_FLAG: [[bool; 32]; 8] = [[false; 32]; 8];

/// The side slot for a shimmed id on this character, or None (the real array answers).
unsafe fn side(boma: *mut BattleObjectModuleAccessor, ids: &[i32], id: i32) -> Option<(usize, usize)> {
    let i = ids.iter().position(|x| *x == id)?;
    if i >= 32 || !ours(boma) {
        return None;
    }
    // An id the HOST also uses, for its own meaning (SHIM_CTX), is the source's only inside the
    // source's code and statuses; everywhere else the host's slot answers.
    if SHIM_CTX.contains(&id) && INSIDE != boma as usize && !in_native(boma) {
        return None;
    }
    let entry = WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if !(0..8).contains(&entry) {
        return None;
    }
    Some((entry as usize, i))
}

unsafe fn clear_side(fighter: &mut L2CFighterCommon) {
    let entry = WorkModule::get_int(fighter.module_accessor, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID);
    if (0..8).contains(&entry) {
        SIDE_INT[entry as usize] = [0; 32];
        SIDE_FLOAT[entry as usize] = [0.0; 32];
        SIDE_FLAG[entry as usize] = [false; 32];
    }
}

macro_rules! int_op {
    ($name:ident, $f:path, ($($arg:ident: $ty:ty),*), |$slot:ident| $body:expr) => {
        #[skyline::hook(replace = $f)]
        unsafe fn $name(boma: *mut BattleObjectModuleAccessor, $($arg: $ty,)* id: i32) {
            if let Some((e, i)) = side(boma, SHIM_INT, id) {
                let $slot = &mut SIDE_INT[e][i];
                $body;
                return;
            }
            original!()(boma, $($arg,)* id)
        }
    };
}

#[skyline::hook(replace = WorkModule::get_int)]
unsafe fn fb_get_int(boma: *mut BattleObjectModuleAccessor, id: i32) -> i32 {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        return SIDE_INT[e][i] as i32;
    }
    original!()(boma, id)
}

#[skyline::hook(replace = WorkModule::get_int64)]
unsafe fn fb_get_int64(boma: *mut BattleObjectModuleAccessor, id: i32) -> u64 {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        return SIDE_INT[e][i] as u64;
    }
    original!()(boma, id)
}

#[skyline::hook(replace = WorkModule::count_down_int)]
unsafe fn fb_count_down_int(boma: *mut BattleObjectModuleAccessor, floor: i32, id: i32) -> bool {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        let s = &mut SIDE_INT[e][i];
        if *s > floor as i64 {
            *s -= 1;
        }
        return *s <= floor as i64;
    }
    original!()(boma, floor, id)
}

int_op!(fb_set_int, WorkModule::set_int, (v: i32), |s| *s = v as i64);
int_op!(fb_set_int64, WorkModule::set_int64, (v: u64), |s| *s = v as i64);
int_op!(fb_add_int, WorkModule::add_int, (v: i32), |s| *s += v as i64);
int_op!(fb_sub_int, WorkModule::sub_int, (v: i32), |s| *s -= v as i64);
int_op!(fb_mul_int, WorkModule::mul_int, (v: i32), |s| *s *= v as i64);
int_op!(fb_div_int, WorkModule::div_int, (v: i32), |s| if v != 0 { *s /= v as i64 });
int_op!(fb_inc_int, WorkModule::inc_int, (), |s| *s += 1);
int_op!(fb_dec_int, WorkModule::dec_int, (), |s| *s -= 1);

macro_rules! float_op {
    ($name:ident, $f:path, ($($arg:ident: $ty:ty),*), |$slot:ident| $body:expr) => {
        #[skyline::hook(replace = $f)]
        unsafe fn $name(boma: *mut BattleObjectModuleAccessor, $($arg: $ty,)* id: i32) {
            if let Some((e, i)) = side(boma, SHIM_FLOAT, id) {
                let $slot = &mut SIDE_FLOAT[e][i];
                $body;
                return;
            }
            original!()(boma, $($arg,)* id)
        }
    };
}

#[skyline::hook(replace = WorkModule::get_float)]
unsafe fn fb_get_float(boma: *mut BattleObjectModuleAccessor, id: i32) -> f32 {
    if let Some((e, i)) = side(boma, SHIM_FLOAT, id) {
        return SIDE_FLOAT[e][i];
    }
    original!()(boma, id)
}

float_op!(fb_set_float, WorkModule::set_float, (v: f32), |s| *s = v);
float_op!(fb_add_float, WorkModule::add_float, (v: f32), |s| *s += v);
float_op!(fb_sub_float, WorkModule::sub_float, (v: f32), |s| *s -= v);
float_op!(fb_mul_float, WorkModule::mul_float, (v: f32), |s| *s *= v);
float_op!(fb_div_float, WorkModule::div_float, (v: f32), |s| if v != 0.0 { *s /= v });

#[skyline::hook(replace = WorkModule::is_flag)]
unsafe fn fb_is_flag(boma: *mut BattleObjectModuleAccessor, id: i32) -> bool {
    if let Some((e, i)) = side(boma, SHIM_FLAG, id) {
        return SIDE_FLAG[e][i];
    }
    original!()(boma, id)
}

macro_rules! flag_op {
    ($name:ident, $f:path, ($($arg:ident: $ty:ty),*), |$slot:ident| $body:expr) => {
        #[skyline::hook(replace = $f)]
        unsafe fn $name(boma: *mut BattleObjectModuleAccessor, $($arg: $ty,)* id: i32) {
            if let Some((e, i)) = side(boma, SHIM_FLAG, id) {
                let $slot = &mut SIDE_FLAG[e][i];
                $body;
                return;
            }
            original!()(boma, $($arg,)* id)
        }
    };
}

flag_op!(fb_on_flag, WorkModule::on_flag, (), |s| *s = true);
flag_op!(fb_off_flag, WorkModule::off_flag, (), |s| *s = false);
flag_op!(fb_turn_off_flag, WorkModule::turn_off_flag, (), |s| *s = false);
flag_op!(fb_set_flag, WorkModule::set_flag, (v: bool), |s| *s = v);

pub fn install() {
    if !REMAP.is_empty() {
        skyline::install_hooks!(fb_status_kind, fb_prev_status_kind, fb_status_kind_next, fb_status_kind_interrupt,
                                fb_change_status_request_from_script, fb_change_status_request, fb_change_status_force,
                                fb_set_status_kind_interrupt);
    }
    if !PARAMS.is_empty() {
        skyline::install_hooks!(fb_get_param_int, fb_get_param_float);
    }
    articles_guard::install();
    if !SHIM_INT.is_empty() {
        skyline::install_hooks!(fb_get_int, fb_get_int64, fb_count_down_int, fb_set_int, fb_set_int64, fb_add_int, fb_sub_int, fb_mul_int, fb_div_int, fb_inc_int, fb_dec_int);
    }
    if !SHIM_FLOAT.is_empty() {
        skyline::install_hooks!(fb_get_float, fb_set_float, fb_add_float, fb_sub_float, fb_mul_float, fb_div_float);
    }
    if !SHIM_FLAG.is_empty() {
        skyline::install_hooks!(fb_is_flag, fb_on_flag, fb_off_flag, fb_turn_off_flag, fb_set_flag);
    }
}
