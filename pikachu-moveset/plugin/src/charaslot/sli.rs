//! THE ANNOUNCER CALLS NEED A SOUND LABEL, NOT ONLY A TONE (2026-10-20).
//!
//! The second announcer build had both calls in the narration bank and the bank loaded: Kermit's
//! and Deadpool's calls played from it. Rat of Doom's ui_chara_db labels pointed at the new calls.
//! Picking Rat of Doom on the CSS was still silent. The CSS reads the label (main 0x3266830),
//! queues it (0x3313f20, a 4-frame debounce) and plays it with main 0x24076d0. That call resolves
//! the label through `sound/param/soundlabelinfo.sli`: "SLI", version 1, a count, then 16-byte
//! entries {u64 label hash40, u32 bank id, u32 tone id}, sorted by label and binary-searched. A
//! label with no entry has no bank and no tone, so nothing plays.
//!
//! Fighter sounds do not go this way, which is why the grown fighter bank never needed an entry.
//! The table is what CSK's `add_new_sli_entry` and `add_narration_characall_entry` exist for.
//!
//! So the table gets an entry for each of Rat of Doom's two calls when it loads, the way native.rs
//! adds the roster row:
//! - An ARCropolis callback loads the file through the rest of the chain, so any other mod's copy
//!   or edit survives, and inserts the two entries in order.
//! - The bank id comes from the game's own entry for Pikachu's call, which is in the same bank.
//! - That entry's tone id must be the tone index build-narration.py found for it. This is the
//!   check that a table tone id is a bank tone index.
//! - Anything unexpected leaves the file exactly as loaded.
use super::narration_tones::{CALLS, TEMPLATE_LABEL, TEMPLATE_TONE};

extern "C" {
    fn arcrop_register_callback(hash: u64, length: usize, cb: extern "C" fn(u64, *mut u8, usize, &mut usize) -> bool);
    fn arcrop_load_file(hash: u64, buffer: *mut u8, length: usize, out_size: &mut usize) -> bool;
}

/// hash40("sound/param/soundlabelinfo.sli").
const SOUNDLABELINFO: u64 = 0x1e4a449a96;
/// The callback buffer: a guess with a margin, as native.rs's are. `patch` logs the real size.
const SLI_MAX: usize = 0x20_0000;
const HEAD: usize = 12;
const ENTRY: usize = 16;
const HASH_MASK: u64 = 0xff_ffff_ffff;

pub fn install() {
    unsafe {
        arcrop_register_callback(SOUNDLABELINFO, SLI_MAX, sli_callback);
    }
    crate::telemetry::sink::diag(format!(
        "[rat] NARRATION sli: callback in for sound/param/soundlabelinfo.sli, {} call(s) to add",
        CALLS.len()
    ));
}

/// On a worker thread, as native.rs's callbacks are: the file-loading thread's stack is 64 KiB.
extern "C" fn sli_callback(hash: u64, data: *mut u8, length: usize, out_size: &mut usize) -> bool {
    let buffer = data as usize;
    let worker = std::thread::Builder::new()
        .stack_size(0x4_0000)
        .spawn(move || unsafe { patch(hash, buffer as *mut u8, length) });
    match worker.map(|handle| handle.join()) {
        Ok(Ok(Some(size))) => {
            *out_size = size;
            true
        }
        Ok(Ok(None)) => false,
        _ => {
            crate::telemetry::sink::diag("[rat] NARRATION sli: the worker thread failed; table left as loaded".into());
            false
        }
    }
}

/// The table as the chain served it, to the card next to the telemetry log. A probe for reading
/// the real layout offline; remove it once the table is understood.
fn dump(bytes: &[u8]) {
    let prefix = crate::telemetry::sink::prefix();
    if prefix.is_empty() {
        say("no card prefix yet; table not saved".into());
        return;
    }
    let path = format!("{prefix}rat-soundlabelinfo.sli");
    match std::fs::write(&path, bytes) {
        Ok(()) => say(format!("saved the table as loaded to {path}")),
        Err(e) => say(format!("could not save the table to {path}: {e}")),
    }
}

fn say(line: String) {
    crate::telemetry::sink::diag(format!("[rat] NARRATION sli: {line}"));
}

fn read_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn read_u64(b: &[u8], at: usize) -> u64 {
    (read_u32(b, at) as u64) | ((read_u32(b, at + 4) as u64) << 32)
}

/// Returns the new size, or None to hand the load on unchanged.
unsafe fn patch(hash: u64, data: *mut u8, length: usize) -> Option<usize> {
    let mut loaded = 0usize;
    if !arcrop_load_file(hash, data, length, &mut loaded) || loaded < HEAD || loaded > length {
        say(format!("could not load the table into {length:#x} bytes (got {loaded:#x}); left as loaded, no announcer calls"));
        return None;
    }
    let buf = std::slice::from_raw_parts_mut(data, length);
    if &buf[0..3] != b"SLI" || read_u32(buf, 4) != 1 {
        say(format!("not an SLI version 1 table ({:02x?}); left as loaded", &buf[0..8]));
        return None;
    }
    let count = read_u32(buf, 8) as usize;
    if HEAD + count * ENTRY != loaded {
        say(format!("{count} entries do not fill the {loaded:#x}-byte file; left as loaded"));
        return None;
    }
    let mut entries: Vec<(u64, u32, u32)> = (0..count)
        .map(|i| {
            let at = HEAD + i * ENTRY;
            (read_u64(buf, at), read_u32(buf, at + 8), read_u32(buf, at + 12))
        })
        .collect();
    // THE FIRST BUILD REFUSED THE REAL TABLE HERE: it demanded strictly increasing labels and got
    // something else, which it did not say. The game's search only needs them non-decreasing (a
    // repeated label is found either way), so repeats are allowed now. Every count is logged, and
    // the table as loaded is written to the card for reading offline: the arc server that would
    // pull it was not answering on 10-20.
    let descents: Vec<usize> = (1..count).filter(|&i| entries[i - 1].0 > entries[i].0).collect();
    let repeats = (1..count).filter(|&i| entries[i - 1].0 == entries[i].0).count();
    let wide = entries.iter().filter(|e| e.0 & !HASH_MASK != 0).count();
    say(format!(
        "{count} entries ({loaded:#x} bytes): {} out of order, {repeats} repeated, {wide} wider than 40 bits; first {:x?}; first out of order {:x?}",
        descents.len(),
        &entries[..count.min(3)],
        descents.first().map(|&i| (i, entries[i - 1], entries[i]))
    ));
    dump(&buf[..loaded]);
    if !descents.is_empty() || wide != 0 {
        say("the labels are not in the order the game's binary search needs, so this is not the table it reads; left as loaded".into());
        return None;
    }
    let Some(&(_, bank, tone)) = entries.iter().find(|e| e.0 == TEMPLATE_LABEL) else {
        say(format!("no entry for Pikachu's call ({TEMPLATE_LABEL:#x}); left as loaded"));
        return None;
    };
    if tone != TEMPLATE_TONE {
        say(format!(
            "Pikachu's call is tone {tone} in the table but {TEMPLATE_TONE} in the bank, so a table tone id \
             is not a bank tone index; left as loaded"
        ));
        return None;
    }
    let mut added = Vec::new();
    for &(label, call_tone, name) in CALLS.iter() {
        if let Some(e) = entries.iter().find(|e| e.0 == label) {
            say(format!("{name} is already in the table (bank {:#x}, tone {}); kept", e.1, e.2));
            continue;
        }
        entries.push((label, bank, call_tone));
        added.push(format!("{name} -> tone {call_tone}"));
    }
    if added.is_empty() {
        return None;
    }
    entries.sort_by_key(|e| e.0);
    let size = HEAD + entries.len() * ENTRY;
    if size > length {
        say(format!("{size:#x} bytes would not fit the {length:#x}-byte buffer; left as loaded"));
        return None;
    }
    buf[8..12].copy_from_slice(&(entries.len() as u32).to_le_bytes());
    for (i, e) in entries.iter().enumerate() {
        let at = HEAD + i * ENTRY;
        buf[at..at + 8].copy_from_slice(&e.0.to_le_bytes());
        buf[at + 8..at + 12].copy_from_slice(&e.1.to_le_bytes());
        buf[at + 12..at + 16].copy_from_slice(&e.2.to_le_bytes());
    }
    say(format!(
        "{count} -> {} entries ({loaded:#x} -> {size:#x} bytes of a {length:#x} buffer) in bank {bank:#x}, \
         where Pikachu's call is tone {tone}: {}",
        entries.len(),
        added.join(", ")
    ));
    Some(size)
}
