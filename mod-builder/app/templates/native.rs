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
//!   So while a native status runs on this character, no article call reaches the host's articles:
//!   generate_article and generate_article_enable make nothing, is_exist is false, remove_exist is a
//!   no-op. needs.py admits only moves whose articles are cosmetic (no hitbox in any script);
//!   a move whose article is the move waits for cloning (mod-builder/ANY-MOVE.md, stage 4).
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
    clear_side(_fighter);
    let mut line = String::new();
    for (i, s) in SOURCES.iter().enumerate() {
        s.base.store(0, Ordering::Release);
        let t = Instant::now();
        let b = base(i);
        line += &format!("{}={} ({} ms) ", s.name, if b != 0 { format!("0x{:x}", b) } else { "NOT LOADED".to_string() }, t.elapsed().as_millis());
    }
    let _ = std::fs::create_dir_all("sd:/ultimate/mod-builder");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(LOG_PATH) {
        use std::io::Write;
        let _ = writeln!(f, "start: {}", line);
    }
}

/// The source's function at `offset`, or None when its module is not loaded.
pub unsafe fn function(source: usize, offset: usize) -> Option<unsafe extern "C" fn(&mut L2CFighterCommon) -> L2CValue> {
    let b = base(source);
    if b == 0 {
        return None;
    }
    Some(std::mem::transmute::<usize, unsafe extern "C" fn(&mut L2CFighterCommon) -> L2CValue>(b as usize + offset))
}

/// The source's compiled script at `offset`, called as the engine calls a registered script, or
/// false when its module is not loaded (the caller then runs the dumped port).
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

/// A line the source's status does not have.
pub unsafe extern "C" fn blank(_fighter: &mut L2CFighterCommon) -> L2CValue {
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
unsafe fn get_param_int(boma: *mut BattleObjectModuleAccessor, object: u64, key: u64) -> i32 {
    if let Some(v) = param(object, key) {
        if ours(boma) {
            return v as i32;
        }
    }
    original!()(boma, object, key)
}

#[skyline::hook(replace = WorkModule::get_param_float)]
unsafe fn get_param_float(boma: *mut BattleObjectModuleAccessor, object: u64, key: u64) -> f32 {
    if let Some(v) = param(object, key) {
        if ours(boma) {
            return v as f32;
        }
    }
    original!()(boma, object, key)
}

// ---- the host's articles, out of the source's reach -------------------------------------------

unsafe fn in_native(boma: *mut BattleObjectModuleAccessor) -> bool {
    ours(boma) && NATIVE_KINDS.contains(&StatusModule::status_kind(boma))
}

#[skyline::hook(replace = ArticleModule::generate_article)]
unsafe fn generate_article(boma: *mut BattleObjectModuleAccessor, article: i32, arg3: bool, arg4: i32) -> u64 {
    if in_native(boma) {
        return *BATTLE_OBJECT_ID_INVALID as u64;
    }
    original!()(boma, article, arg3, arg4)
}

#[skyline::hook(replace = ArticleModule::generate_article_enable)]
unsafe fn generate_article_enable(boma: *mut BattleObjectModuleAccessor, article: i32, arg3: bool, arg4: i32) -> u64 {
    if in_native(boma) {
        return *BATTLE_OBJECT_ID_INVALID as u64;
    }
    original!()(boma, article, arg3, arg4)
}

#[skyline::hook(replace = ArticleModule::is_exist)]
unsafe fn is_exist(boma: *mut BattleObjectModuleAccessor, article: i32) -> bool {
    if in_native(boma) {
        return false;
    }
    original!()(boma, article)
}

#[skyline::hook(replace = ArticleModule::remove_exist)]
unsafe fn remove_exist(boma: *mut BattleObjectModuleAccessor, article: i32, target: smash::app::ArticleOperationTarget) -> u64 {
    if in_native(boma) {
        return 0;
    }
    original!()(boma, article, target)
}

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
unsafe fn get_int(boma: *mut BattleObjectModuleAccessor, id: i32) -> i32 {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        return SIDE_INT[e][i] as i32;
    }
    original!()(boma, id)
}

#[skyline::hook(replace = WorkModule::get_int64)]
unsafe fn get_int64(boma: *mut BattleObjectModuleAccessor, id: i32) -> u64 {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        return SIDE_INT[e][i] as u64;
    }
    original!()(boma, id)
}

#[skyline::hook(replace = WorkModule::count_down_int)]
unsafe fn count_down_int(boma: *mut BattleObjectModuleAccessor, floor: i32, id: i32) -> bool {
    if let Some((e, i)) = side(boma, SHIM_INT, id) {
        let s = &mut SIDE_INT[e][i];
        if *s > floor as i64 {
            *s -= 1;
        }
        return *s <= floor as i64;
    }
    original!()(boma, floor, id)
}

int_op!(set_int, WorkModule::set_int, (v: i32), |s| *s = v as i64);
int_op!(set_int64, WorkModule::set_int64, (v: u64), |s| *s = v as i64);
int_op!(add_int, WorkModule::add_int, (v: i32), |s| *s += v as i64);
int_op!(sub_int, WorkModule::sub_int, (v: i32), |s| *s -= v as i64);
int_op!(mul_int, WorkModule::mul_int, (v: i32), |s| *s *= v as i64);
int_op!(div_int, WorkModule::div_int, (v: i32), |s| if v != 0 { *s /= v as i64 });
int_op!(inc_int, WorkModule::inc_int, (), |s| *s += 1);
int_op!(dec_int, WorkModule::dec_int, (), |s| *s -= 1);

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
unsafe fn get_float(boma: *mut BattleObjectModuleAccessor, id: i32) -> f32 {
    if let Some((e, i)) = side(boma, SHIM_FLOAT, id) {
        return SIDE_FLOAT[e][i];
    }
    original!()(boma, id)
}

float_op!(set_float, WorkModule::set_float, (v: f32), |s| *s = v);
float_op!(add_float, WorkModule::add_float, (v: f32), |s| *s += v);
float_op!(sub_float, WorkModule::sub_float, (v: f32), |s| *s -= v);
float_op!(mul_float, WorkModule::mul_float, (v: f32), |s| *s *= v);
float_op!(div_float, WorkModule::div_float, (v: f32), |s| if v != 0.0 { *s /= v });

#[skyline::hook(replace = WorkModule::is_flag)]
unsafe fn is_flag(boma: *mut BattleObjectModuleAccessor, id: i32) -> bool {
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

flag_op!(on_flag, WorkModule::on_flag, (), |s| *s = true);
flag_op!(off_flag, WorkModule::off_flag, (), |s| *s = false);
flag_op!(turn_off_flag, WorkModule::turn_off_flag, (), |s| *s = false);
flag_op!(set_flag, WorkModule::set_flag, (v: bool), |s| *s = v);

pub fn install() {
    if !PARAMS.is_empty() {
        skyline::install_hooks!(get_param_int, get_param_float);
    }
    skyline::install_hooks!(generate_article, generate_article_enable, is_exist, remove_exist);
    if !SHIM_INT.is_empty() {
        skyline::install_hooks!(get_int, get_int64, count_down_int, set_int, set_int64, add_int, sub_int, mul_int, div_int, inc_int, dec_int);
    }
    if !SHIM_FLOAT.is_empty() {
        skyline::install_hooks!(get_float, set_float, add_float, sub_float, mul_float, div_float);
    }
    if !SHIM_FLAG.is_empty() {
        skyline::install_hooks!(is_flag, on_flag, off_flag, turn_off_flag, set_flag);
    }
}
