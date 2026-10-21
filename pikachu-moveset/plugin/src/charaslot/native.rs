//! Rat of Doom's roster row WITHOUT The CSK Collection: the slice of CSK this mod actually uses,
//! done here, against the one game version it was measured on.
//!
//! WHY THIS EXISTS. The second console updated itself to Smash 13.0.5 on 2026-10-18, and CSK 5.0.6
//! is a 13.0.4 build -- GameBanana labels it "Version 5.0.6 (13.0.4)" and nothing newer exists. It
//! finds 104 places in `main` as fixed 13.0.4 offsets (`getRegionAddress(0) + off`), and 13.0.5
//! moved the code under them: this file's whole region is +0x5b0 later, other regions shift by
//! other amounts, and `.data`/`.bss` by +0x1000. So every hook landed a few instructions off and
//! the game died on boot inside CSK's stage-table parse with no error screen.
//!
//! AN INVENTORY OF THE CARD (2026-10-19, over FTP) found exactly two things on it that need CSK:
//! this row, and two `victory.toml` one-slot victory themes. Every other `ui_chara_db.prcxml` uses
//! vanilla columns only and no other mod takes a slot past c07. So the answer to "port CSK" is
//! the row, not the plugin, and this is the row.
//!
//! WHAT CSK DOES FOR AN ADDED ROW, READ OUT OF ITS 5.0.6 BINARY (`work/rea/third-party/
//! csk-5.0.6.elf`), and where each piece went:
//!
//!   1. APPEND THE ROWS. CSK queues `add_chara_db_entry_info` / `add_chara_layout_db_entry_info` and
//!      merges them into the parsed databases from inline hooks in `load_prc_data`. Here: an
//!      ARCropolis file callback on each database file. No game address is involved, so this part
//!      is version-independent -- see `patch_database`.
//!   2. `src/extras/disable_save_no_check.rs`: two `ldrsw x8, [x16, #4]` -> `mov x8, #-1`, which
//!      make the row parser's `save_no` lookups take their "absent" branch. CSK always applies it
//!      and it is what lets an appended row survive validation. `PATCHES[0..2]`.
//!   3. Three CSS compares against 91 and 90 -- the select screen's roster loop bound -- widened to
//!      255 and 254. Without these an appended row is parsed and then never drawn. `PATCHES[2..5]`.
//!   4. `src/extras/redirection_mod.rs`, the colour redirect behind `color_start_index`: the CSS
//!      works in colours 0..color_num and the fight needs costume 120. Five function hooks, below.
//!   5. NOT TAKEN: CSK's `char_menu_initalize`, which rewinds the CSS's eight player slots from
//!      120 to 0 when the screen re-opens. It writes a `.bss` array CSK addresses by a fixed offset,
//!      and the relocated 13.0.5 address has no code reference to confirm it. The hooks below do not
//!      need it: for this row they map EVERY colour to a UI colour in range and every
//!      battle colour to a Rat costume, so a stale 120 left in the CSS cannot reach either side.
//!   Not needed offline: `get_disp_order_for_fighters` only hides added rows when an online flag is
//!   set, and `update_selected_fighter` is never installed by 5.0.6.
//!
//! THE ADDRESSES ARE CSK'S OWN, RELOCATED, AND EACH ONE WAS CHECKED against the 13.0.5 `main` in
//! `vendor/main/rat-main-text.bin` (dumped from the 13.0.5 dev console on 2026-09-11). The
//! relocation table is `game_reloc_13_0_5.rs` from github.com/PropaSmike/ssbu_clone_engine. Two
//! checks that did not depend on that table: `set_chara_cxx_index` relocates onto the function
//! that formats "c%02d_index" (found independently by its string reference), and both `save_no`
//! sites sit directly after a load of hash40("save_no").
//!
//! IT IS ALL OR NOTHING, AND IT IS SILENT WHEN IT IS NOTHING. `install` reads every word in
//! `SITES` before writing anything. One mismatch -- a different game version, or another plugin
//! already patching here -- and it changes nothing at all and logs which word differed. Rat of
//! Doom is then absent from the CSS, which is the same state as no CSK, minus the crash.
use std::io::Cursor;

use prc::hash40::Hash40;
use prc::{ParamKind, ParamList, ParamStruct};

use super::{NAME_ID, RAT_COSTUMES, UI_CHARA_PIKACHU, UI_CHARA_RATOFDOOM, UI_LAYOUT_PIKACHU_00, UI_LAYOUT_RATOFDOOM_00};

/// `ui/param/database/ui_chara_db.prc`.
const UI_CHARA_DB: u64 = 0x2100e411d9;
/// `ui/param/database/ui_layout_db.prc`.
const UI_LAYOUT_DB: u64 = 0x224a8bd413;

/// THE CALLBACK BUFFERS, and the sizes are a guess with a margin, not a measurement: neither file
/// has been extracted on this machine, and ARCropolis cannot report a size before its filesystem
/// is up, which is after `main`. ARCropolis itself gives any prcxml-patched file ten times its
/// vanilla size, so a few MiB is in line with what this file already costs on a card with prcxml
/// patches. `patch_database` logs the real sizes on first load -- tighten these from that line.
const UI_CHARA_DB_MAX: usize = 0x30_0000;
const UI_LAYOUT_DB_MAX: usize = 0x20_0000;

/// Field labels, by hash40.
const DB_ROOT: u64 = 0x72a5a6784;
const UI_CHARA_ID: u64 = 0xbd8f6a88e;
const UI_LAYOUT_ID: u64 = 0xcce91fb47;
const NAME_ID_FIELD: u64 = 0x771179cd6;
const COLOR_NUM: u64 = 0x90ce65ae1;
/// `characall_label_c00` .. `_c07` and `characall_label_article_c00` .. `_c07`, the announcer's
/// call per colour; and `is_article`, which decides whether the article form is used.
const CHARACALL_LABEL: [u64; 8] = [
    0x1337fc912e, 0x1340fba1b8, 0x13d9f2f002, 0x13aef5c094, 0x1330915537, 0x13479665a1, 0x13de9f341b, 0x13a998048d,
];
const CHARACALL_LABEL_ARTICLE: [u64; 8] = [
    0x1b8b13e500, 0x1bfc14d596, 0x1b651d842c, 0x1b121ab4ba, 0x1b8c7e2119, 0x1bfb79118f, 0x1b62704035, 0x1b157770a3,
];
const IS_ARTICLE: u64 = 0xa140688ae;
/// hash40("vc_narration_characall_ratofdoom") and its `_article` form: Rat of Doom's own calls,
/// appended to the global narration bank by tools/build-narration.py.
const CALL_CSS: u64 = super::narration_tones::CALLS[0].0;
const CALL_VICTORY: u64 = super::narration_tones::CALLS[1].0;

/// A ui_chara hash as the game passes it: the low 40 bits, under a tag byte.
const HASH_MASK: u64 = 0xff_ffff_ffff;

// 13.0.5 `main` offsets. The CSK name of each is in its doc line; the 13.0.4 offset it was
// relocated from is in brackets.
/// `unk_function` [0x1788260]: (object, player index) with the ui_chara at object+0x88.
const RECORD_PLAYER_CHARA: usize = 0x17880c0;
/// `pre_process_player_info` [0x66dcf0]: colour at +0x19, player index at +0xa7.
const PRE_PROCESS_PLAYER_INFO: usize = 0x66dcf0;
/// `set_chara_color_ui` [0x32384c0]: (ui_chara, colour, mode).
const SET_CHARA_COLOR_UI: usize = 0x3238a70;
/// `set_chara_nxx_index` [0x3262f90]: (database, ui_chara, colour) -> that colour's nNN_index.
const CHARA_NXX_INDEX: usize = 0x3263540;
/// `set_chara_cxx_index` [0x32648c0]: (database, ui_chara, colour) -> that colour's cNN_index.
const CHARA_CXX_INDEX: usize = 0x3264e70;
/// The announcer's label getter [0x3266830]: (database, want_article, ui_chara, colour) -> the
/// row's `characall_label[_article]_cNN`. See `narration_label`.
const NARRATION_LABEL: usize = 0x3266830;
/// The tag byte above a ui_chara hash; the 16 bits under it are the game's row-index hint.
const TAG_MASK: u64 = 0xff00_0000_0000_0000;

/// One instruction this module rewrites.
struct Patch {
    at: usize,
    now: u32,
    what: &'static str,
}

const PATCHES: [Patch; 5] = [
    Patch { at: 0x325e5b0, now: 0x9280_0008, what: "save_no read [0x325e000]: ldrsw x8, [x16, #4] -> mov x8, #-1" },
    Patch { at: 0x3264508, now: 0x9280_0008, what: "save_no read [0x3263f58]: ldrsw x8, [x16, #4] -> mov x8, #-1" },
    Patch { at: 0x19edd30, now: 0x7103_fe9f, what: "CSS roster bound [0x19edd30]: cmp w20, #91 -> #255" },
    Patch { at: 0x19f043c, now: 0x7103_fadf, what: "CSS roster bound [0x19f043c]: cmp w22, #90 -> #254" },
    Patch { at: 0x19f04cc, now: 0x7103_fadf, what: "CSS roster bound [0x19f04cc]: cmp w22, #90 -> #254" },
];

/// Every word read before anything is written: (offset, the 13.0.5 word there). The patch sites
/// are checked with two words either side, the hook entries with their prologue plus one word
/// further in that tells look-alike functions apart -- `nxx` and `cxx` share their first eight.
const SITES: &[(usize, u32)] = &[
    (0x325e5a8, 0x9a8a1128), (0x325e5ac, 0x17ffff98), (0x325e5b0, 0xb9800608), (0x325e5b4, 0x37f80068), (0x325e5b8, 0x8b080128),
    (0x3264500, 0x54fffe4d), (0x3264504, 0x14000007), (0x3264508, 0xb9800608), (0x326450c, 0x37f80068), (0x3264510, 0x8b080128),
    (0x19edd28, 0xf940c7f8), (0x19edd2c, 0x11000694), (0x19edd30, 0x71016e9f), (0x19edd34, 0x54ffef21), (0x19edd38, 0xf94007e8),
    (0x19f0434, 0xeb08029f), (0x19f0438, 0x54fef641), (0x19f043c, 0x71016adf), (0x19f0440, 0x540004cc), (0x19f0444, 0xd0015113),
    (0x19f04c4, 0xaa1503e0), (0x19f04c8, 0x947cf99e), (0x19f04cc, 0x71016adf), (0x19f04d0, 0x110006d6), (0x19f04d4, 0x54fffc0b),
    (0x17880c0, 0xd105c3ff), (0x17880c4, 0xa9116ffc), (0x17880c8, 0xa91267fa), (0x17880ec, 0xf9404698),
    (0x66dcf0, 0xd10143ff), (0x66dcf4, 0xa90257f6), (0x66dd20, 0x39429e95), (0x66dd70, 0x39406682),
    (0x3238a70, 0xd106c3ff), (0x3238a74, 0xa91667fc), (0x3238aac, 0x7100b85f),
    (0x3263540, 0xd10243ff), (0x3263544, 0xa9055ff8), (0x3263670, 0xb0008720), (0x3263674, 0x9121f800),
    (0x3264e70, 0xd10243ff), (0x3264e74, 0xa9055ff8), (0x3264fa0, 0xd0008040), (0x3264fa4, 0x91112c00),
    (0x3266830, 0xd10383ff), (0x3266834, 0xa90967fa), (0x3266864, 0x97fff337),
];

extern "C" {
    fn arcrop_register_callback(hash: u64, length: usize, cb: extern "C" fn(u64, *mut u8, usize, &mut usize) -> bool);
    fn arcrop_load_file(hash: u64, buffer: *mut u8, length: usize, out_size: &mut usize) -> bool;
}

/// The ui_chara each of the eight players last picked, as `record_player_chara` saw it.
static mut PLAYER_CHARA: [u64; 8] = [0; 8];
/// How many times each hook has logged, so a CSS session cannot flood the log.
static mut LOGGED: [u32; 5] = [0; 5];
/// Whether ui_chara_db took Rat of Doom's row. The announcer redirect points the getter at it, so
/// without the row it would find nothing and say nothing, where vanilla at least says "Pikachu".
static mut CHARA_ROW_ADDED: bool = false;

fn is_rat_row(ui_chara: u64) -> bool {
    ui_chara & HASH_MASK == UI_CHARA_RATOFDOOM
}

/// The colour the FIGHT gets for a colour this row was given. The CSS hands out 0..color_num;
/// anything already a Rat costume is kept, and anything else -- a stale CSS value -- is the first
/// costume rather than a slot with no files behind it.
fn battle_costume(colour: u8) -> u8 {
    let c = colour as usize;
    if c < RAT_COSTUMES.len() {
        RAT_COSTUMES[c] as u8
    } else if RAT_COSTUMES.contains(&c) {
        colour
    } else {
        RAT_COSTUMES[0] as u8
    }
}

/// The colour the UI gets: the inverse of `battle_costume`, clamped into 0..color_num.
fn ui_colour(colour: u32) -> u32 {
    let c = colour as usize;
    if let Some(i) = RAT_COSTUMES.iter().position(|&k| k == c) {
        i as u32
    } else if c < RAT_COSTUMES.len() {
        colour
    } else {
        0
    }
}

unsafe fn note(slot: usize, line: String) {
    if LOGGED[slot] < 6 {
        LOGGED[slot] += 1;
        crate::telemetry::sink::diag(line);
    }
}

// THE HOOKS PASS EIGHT INTEGER REGISTERS THROUGH because only the arguments CSK reads are known.
// Passing x0-x7 unchanged is exact on AArch64 whatever the real count is, and none of these five
// reads x8 or a SIMD register before writing it (read off their 13.0.5 prologues).

#[skyline::hook(offset = RECORD_PLAYER_CHARA)]
unsafe fn record_player_chara(object: *const u8, index: u32, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    if (index as usize) < 8 && !object.is_null() {
        PLAYER_CHARA[index as usize] = *(object.add(0x88) as *const u64) & HASH_MASK;
    }
    call_original!(object, index, a2, a3, a4, a5, a6, a7)
}

#[skyline::hook(offset = PRE_PROCESS_PLAYER_INFO)]
unsafe fn pre_process_player_info(info: *mut u8, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let index = *info.add(0xa7) as usize;
    if index < 8 && PLAYER_CHARA[index] == UI_CHARA_RATOFDOOM {
        let at = info.add(0x19);
        let picked = *at;
        *at = battle_costume(picked);
        note(0, format!("[rat] CHARASLOT player {index} picked Rat of Doom colour {picked} -> costume {}", *at));
    }
    call_original!(info, a1, a2, a3, a4, a5, a6, a7)
}

/// THE TWO CASES ARE CSK'S TWO, read out of its `set_chara_color_ui`. For this row, any colour is
/// mapped into 0..color_num. And in MODE 2 the game asks about the HOST row with the fighter's
/// real costume -- (ui_chara_pikachu, 120), the in-battle path -- which CSK turns into this row's
/// own colour, (ui_chara_ratofdoom, 0), so the HUD draws Rat of Doom and not a Pikachu portrait
/// that has no 120th file. The tag byte above the 40-bit hash is the game's and is kept.
#[skyline::hook(offset = SET_CHARA_COLOR_UI)]
unsafe fn set_chara_color_ui(ui_chara: u64, colour: i32, mode: i32, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let mut ui_chara = ui_chara;
    let mut colour = colour;
    if colour >= 0 && is_rat_row(ui_chara) {
        let shown = ui_colour(colour as u32) as i32;
        if shown != colour {
            note(1, format!("[rat] CHARASLOT UI colour {colour} -> {shown} (mode {mode})"));
        }
        colour = shown;
    } else if colour >= 0 && mode == 2 && ui_chara & HASH_MASK == UI_CHARA_PIKACHU && RAT_COSTUMES.contains(&(colour as usize)) {
        let shown = ui_colour(colour as u32) as i32;
        note(2, format!("[rat] CHARASLOT UI (ui_chara_pikachu, {colour}) -> (ui_chara_ratofdoom, {shown}), mode 2"));
        ui_chara = (ui_chara & !HASH_MASK) | UI_CHARA_RATOFDOOM;
        colour = shown;
    }
    call_original!(ui_chara, colour, mode, a3, a4, a5, a6, a7)
}

/// THE RESULTS SCREEN ASKS PIKACHU'S ROW (2026-10-20: "pikachu wins" played at the end of a game).
/// It reads the winner's call through this getter with the fighter's own (ui_chara_pikachu, 120),
/// the same in-battle pair `set_chara_color_ui` sees in mode 2. So it gets Pikachu's label, not
/// this row's. The answer is CSK's mode-2 rule applied here too: (ui_chara_pikachu, a Rat
/// costume) is this row at its own colour, where `is_article` picks the victory call. The
/// row-index hint under the tag byte is cleared, so the getter finds the row by its hash.
#[skyline::hook(offset = NARRATION_LABEL)]
unsafe fn narration_label(db: *mut u8, want_article: i32, ui_chara: u64, colour: u32, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let mut ui_chara = ui_chara;
    let mut colour = colour;
    if CHARA_ROW_ADDED && ui_chara & HASH_MASK == UI_CHARA_PIKACHU && RAT_COSTUMES.contains(&(colour as usize)) {
        let shown = ui_colour(colour);
        note(3, format!(
            "[rat] CHARASLOT announcer (ui_chara_pikachu, {colour}) -> (ui_chara_ratofdoom, {shown}), want_article {want_article}"));
        ui_chara = (ui_chara & TAG_MASK) | UI_CHARA_RATOFDOOM;
        colour = shown;
    } else if is_rat_row(ui_chara) {
        note(4, format!("[rat] CHARASLOT announcer asked for ui_chara_ratofdoom colour {colour}, want_article {want_article}"));
    }
    call_original!(db, want_article, ui_chara, colour, a4, a5, a6, a7)
}

#[skyline::hook(offset = CHARA_NXX_INDEX)]
unsafe fn chara_nxx_index(db: *mut u8, ui_chara: u64, colour: u32, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let colour = if is_rat_row(ui_chara) { ui_colour(colour) } else { colour };
    call_original!(db, ui_chara, colour, a3, a4, a5, a6, a7)
}

#[skyline::hook(offset = CHARA_CXX_INDEX)]
unsafe fn chara_cxx_index(db: *mut u8, ui_chara: u64, colour: u32, a3: u64, a4: u64, a5: u64, a6: u64, a7: u64) -> u64 {
    let colour = if is_rat_row(ui_chara) { ui_colour(colour) } else { colour };
    call_original!(db, ui_chara, colour, a3, a4, a5, a6, a7)
}

/// The value of `field` in `row`, when it is a hash.
fn hash_of(row: &ParamStruct, field: u64) -> Option<u64> {
    row.0.iter().find(|(h, _)| h.0 == field).and_then(|(_, v)| match v {
        ParamKind::Hash(h) => Some(h.0),
        _ => None,
    })
}

/// Replaces `field`'s value with `value`, refusing if the field is missing or is a different
/// type -- the game reads each column as the type vanilla stores it, so a wrong type is a crash,
/// not a typo.
fn set_same_kind(row: &mut ParamStruct, field: u64, value: ParamKind) -> bool {
    match row.0.iter_mut().find(|(h, _)| h.0 == field) {
        Some((_, v)) if std::mem::discriminant(v) == std::mem::discriminant(&value) => {
            *v = value;
            true
        },
        _ => false,
    }
}

/// The database's row list: `db_root`, a list of structs.
fn rows(root: &mut ParamStruct) -> Option<&mut ParamList> {
    root.0.iter_mut().find(|(h, _)| h.0 == DB_ROOT).and_then(|(_, v)| match v {
        ParamKind::List(list) => Some(list),
        _ => None,
    })
}

/// Appends a copy of the row whose `key` is `from`, with `key` set to `to` and `edits` applied.
/// Refuses, changing nothing, if the row is already there or the source row is not.
fn append_clone(root: &mut ParamStruct, key: u64, from: u64, to: u64, edits: &[(u64, ParamKind)]) -> Result<(), String> {
    let list = rows(root).ok_or("no db_root list")?;
    let structs = || list.0.iter().filter_map(|r| match r {
        ParamKind::Struct(s) => Some(s),
        _ => None,
    });
    if structs().any(|r| hash_of(r, key) == Some(to)) {
        return Err(format!("a row {to:#x} is already present"));
    }
    let mut row = structs().find(|r| hash_of(r, key) == Some(from)).cloned().ok_or(format!("no source row {from:#x}"))?;
    set_same_kind(&mut row, key, ParamKind::Hash(Hash40(to)));
    for (field, value) in edits {
        if !set_same_kind(&mut row, *field, value.clone()) {
            return Err(format!("field {field:#x} is missing or not a {value:?}"));
        }
    }
    list.0.push(ParamKind::Struct(row));
    Ok(())
}

/// Loads `hash` through the rest of ARCropolis's chain into `data`, edits it, and writes it back.
///
/// THE NESTED LOAD IS WHAT KEEPS EVERY OTHER MOD'S EDITS. ARCropolis runs a file's virtual entries
/// newest-first and serves `arcrop_load_file` from inside a callback out of the NEXT entry: 4.0.10
/// registers prcxml patches before API callbacks, and 4.1.x serves the prcxml-patched file once the
/// callback chain is exhausted. Read from both sources, and confirmed on 4.1.1, which the card's
/// ARCropolis auto-updated itself to on 2026-10-19: both rows were added and the CSS showed them. So this receives the
/// database with every prcxml on the card already applied, and the row is appended on top.
/// Returning false hands the load to that next entry, so any failure here costs the row and
/// nothing else.
unsafe fn patch_database(hash: u64, data: *mut u8, length: usize, out_size: &mut usize, name: &str,
                         edit: fn(&mut ParamStruct) -> Result<(), String>) -> bool {
    crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: callback in, {length:#x}-byte buffer"));
    let mut loaded = 0usize;
    if !arcrop_load_file(hash, data, length, &mut loaded) || loaded == 0 || loaded > length {
        crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: could not load the base file into {length:#x} bytes; row NOT added"));
        return false;
    }
    let base = std::slice::from_raw_parts(data, loaded).to_vec();
    let mut root = match prc::read_stream(&mut Cursor::new(&base)) {
        Ok(root) => root,
        Err(e) => {
            crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: base file does not parse ({e}); row NOT added"));
            return false;
        },
    };
    if let Err(e) = edit(&mut root) {
        crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: {e}; row NOT added"));
        return false;
    }
    let mut out = Cursor::new(Vec::new());
    if let Err(e) = prc::write_stream(&mut out, &root) {
        crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: write failed ({e}); row NOT added"));
        return false;
    }
    let bytes = out.into_inner();
    if bytes.len() > length {
        crate::telemetry::sink::diag(format!(
            "[rat] CHARASLOT {name}: patched file is {:#x} bytes, buffer {length:#x}; row NOT added", bytes.len()));
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
    *out_size = bytes.len();
    crate::telemetry::sink::diag(format!(
        "[rat] CHARASLOT {name}: row added ({loaded:#x} -> {:#x} bytes of a {length:#x} buffer)", bytes.len()));
    true
}

/// THE ANNOUNCER (the user's request, 2026-10-20): one call on the character select screen and
/// another on the victory screen. Both read the row through the same getter, main 0x3266830
/// `(database, want_article, ui_chara, colour)`: it formats `characall_label_c%02d`, and when
/// `want_article` is set AND the row's `is_article` is true it reads `characall_label_article_c%02d`
/// instead. Of its seven callers the CSS's four pass 0 (0x1a32c98, 0x1a3366c, 0x1a37410,
/// 0x1a52168) and the results screen passes 1 (0x1467cac, beside RBKIND_RESULT_CUTIN_%02d and
/// edge_kime_screen). So the plain label is the select call, the article label the victory call,
/// and `is_article` turns the second on. The two round-narration callers (0x1c37088, 0x1cf9d50)
/// pass 2 and so take the victory call too, in modes that announce rounds.
fn edit_chara_db(root: &mut ParamStruct) -> Result<(), String> {
    let mut edits = vec![
        (NAME_ID_FIELD, ParamKind::Str(NAME_ID.to_string())),
        (COLOR_NUM, ParamKind::U8(RAT_COSTUMES.len() as u8)),
        (IS_ARTICLE, ParamKind::Bool(true)),
    ];
    for i in 0..8 {
        edits.push((CHARACALL_LABEL[i], ParamKind::Hash(Hash40(CALL_CSS))));
        edits.push((CHARACALL_LABEL_ARTICLE[i], ParamKind::Hash(Hash40(CALL_VICTORY))));
    }
    append_clone(root, UI_CHARA_ID, UI_CHARA_PIKACHU, UI_CHARA_RATOFDOOM, &edits)
}

/// THE LAYOUT ROW IS NOT OPTIONAL. `ui_chara_db` says the slot exists; `ui_layout_db` says what the
/// CSS draws for it. Cloning Pikachu's `_00` keeps his portrait geometry, which is right because
/// the model is his.
fn edit_layout_db(root: &mut ParamStruct) -> Result<(), String> {
    append_clone(root, UI_LAYOUT_ID, UI_LAYOUT_PIKACHU_00, UI_LAYOUT_RATOFDOOM_00, &[
        (UI_CHARA_ID, ParamKind::Hash(Hash40(UI_CHARA_RATOFDOOM))),
    ])
}

/// THE WORK RUNS ON ITS OWN THREAD, AND THE FIRST BUILD CRASHED THE GAME AT BOOT FOR NOT DOING SO.
/// ARCropolis calls a file callback on the game's file-loading thread, whose whole stack is 64 KiB
/// and already deep in ARCropolis's own load by the time it gets here. Doing the nested load (which
/// runs ARCropolis's prcxml patch inside it) and the prc rewrite on top of that overflowed it:
/// crash report 01792398052, a data abort with SP 0x2980 bytes below the bottom of a 0x10000-byte
/// stack, inside the game's `free`, called from ARCropolis, and no "row added" line in the log.
///
/// So the callback only hands off and waits. The loader thread is blocked on `join` for the whole
/// of the work, so nothing else runs a load meanwhile, and `arcrop_load_file` takes no lock (it
/// reaches the filesystem through `RwLock::get_mut` on a `static mut`), so the wait cannot
/// deadlock against it. A worker that fails to start or returns false costs the row only:
/// ARCropolis then serves the next entry, which is exactly the load without this callback.
const WORKER_STACK: usize = 0x10_0000;

fn on_worker(hash: u64, data: *mut u8, length: usize, out_size: &mut usize, name: &'static str,
             edit: fn(&mut ParamStruct) -> Result<(), String>) -> bool {
    let buffer = data as usize;
    let worker = std::thread::Builder::new().stack_size(WORKER_STACK).spawn(move || {
        let mut size = 0usize;
        let ok = unsafe { patch_database(hash, buffer as *mut u8, length, &mut size, name, edit) };
        (ok, size)
    });
    match worker.map(|handle| handle.join()) {
        Ok(Ok((true, size))) => {
            *out_size = size;
            true
        },
        Ok(Ok((false, _))) => false,
        Ok(Err(_)) => {
            crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: worker thread panicked; row NOT added"));
            false
        },
        Err(e) => {
            crate::telemetry::sink::diag(format!("[rat] CHARASLOT {name}: could not start a worker thread ({e}); row NOT added"));
            false
        },
    }
}

extern "C" fn chara_db_callback(hash: u64, data: *mut u8, length: usize, out_size: &mut usize) -> bool {
    let added = on_worker(hash, data, length, out_size, "ui_chara_db", edit_chara_db);
    if added {
        unsafe { CHARA_ROW_ADDED = true };
    }
    added
}

extern "C" fn layout_db_callback(hash: u64, data: *mut u8, length: usize, out_size: &mut usize) -> bool {
    on_worker(hash, data, length, out_size, "ui_layout_db", edit_layout_db)
}

unsafe fn symbol_present(name: &str) -> bool {
    let mut out: usize = 0;
    skyline::nn::ro::LookupSymbol(&mut out as *mut usize, name.as_ptr()) == 0 && out != 0
}

pub fn install() {
    unsafe {
        if !symbol_present("arcrop_register_callback\0") || !symbol_present("arcrop_load_file\0") {
            crate::telemetry::sink::diag("[rat] CHARASLOT native: ARCropolis's file API is not loaded; no roster row".into());
            return;
        }
        let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as usize;
        let differs: Vec<String> = SITES
            .iter()
            .filter_map(|&(at, want)| {
                let got = *((text + at) as *const u32);
                if got == want { None } else { Some(format!("main+{at:#x} is {got:08x}, 13.0.5 has {want:08x}")) }
            })
            .collect();
        if !differs.is_empty() {
            crate::telemetry::sink::diag(format!(
                "[rat] CHARASLOT native: NOT INSTALLED -- {} of {} words differ from Smash 13.0.5, so nothing was \
                 written and Rat of Doom has no roster row: {}",
                differs.len(), SITES.len(), differs.join("; ")));
            return;
        }
        for p in PATCHES.iter() {
            match skyline::patching::Patch::in_text(p.at).data(p.now) {
                Ok(()) => crate::telemetry::sink::diag(format!("[rat] CHARASLOT native: patched {}", p.what)),
                Err(_) => crate::telemetry::sink::diag(format!("[rat] CHARASLOT native: PATCH FAILED {}", p.what)),
            }
        }
        skyline::install_hooks!(record_player_chara, pre_process_player_info, set_chara_color_ui, chara_nxx_index, chara_cxx_index,
                                narration_label);
        arcrop_register_callback(UI_CHARA_DB, UI_CHARA_DB_MAX, chara_db_callback);
        arcrop_register_callback(UI_LAYOUT_DB, UI_LAYOUT_DB_MAX, layout_db_callback);
        // The labels above name the calls; the sound label table is what makes them playable.
        super::sli::install();
        crate::telemetry::sink::diag(format!(
            "[rat] CHARASLOT native: {} words verified against 13.0.5; 5 patches, 6 hooks, 2 database callbacks in. \
             ui_chara_ratofdoom ({UI_CHARA_RATOFDOOM:#x}) clones ui_chara_pikachu with {} colour(s) -> costume(s) {RAT_COSTUMES:?}",
            SITES.len(), RAT_COSTUMES.len()));
    }
}
