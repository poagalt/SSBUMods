//! THE CHARACTER'S LOGS, WRITTEN OFF THE GAME THREAD (native.rs and donor_params.rs write through it).
//!
//! A line is a push onto a queue; a writer thread puts the queue on the card every 133 ms. Rat of
//! Doom paid for the other way: its whip appended to its log on the game thread, and this card does
//! about 300 KB/s through Skyline's fs layer, shared with the game's own streaming, so every line was
//! a wait inside the frame ("Alolan whip lags the game a lot sometimes", pikachu-moveset/plugin/src/
//! telemetry/sink.rs, 2026-10-20). These logs write a handful of lines a match, at the first status
//! translations and spawns, but those land mid-match all the same.
//!
//! Each log's previous boot is kept as `<log>.prev`, and this boot's is appended to: a crash closes
//! the game, and the evidence must survive the next launch (Rat of Doom's sink lost eight days of
//! logs to a truncating probe). Horizon fails a rename onto an existing path, so `.prev` is removed
//! first.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const FLUSH_MS: u64 = 133;
/// A stalled card cannot grow the queue past this; what is dropped is counted, never silent.
const MAX_LINES: usize = 1024;
const DIR: &str = "sd:/ultimate/mod-builder";

struct Queue {
    lines: Vec<(&'static str, String)>,
    dropped: u32,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { lines: Vec::new(), dropped: 0 });
/// The logs this boot has rotated, held by the writer across its I/O.
static ROTATED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static WRITER: AtomicBool = AtomicBool::new(false);

/// Starts the writer. First thing in the plugin's main; until it runs, lines are written in place.
pub fn install() {
    let spawned = std::thread::Builder::new().spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(FLUSH_MS));
        flush();
    });
    if spawned.is_ok() {
        WRITER.store(true, Ordering::Release);
    }
}

/// Queues one line for the log at `path`. No I/O on the calling thread once the writer runs.
pub fn line(path: &'static str, text: String) {
    if let Ok(mut q) = QUEUE.lock() {
        if q.lines.len() < MAX_LINES {
            q.lines.push((path, text));
        } else {
            q.dropped += 1;
        }
    }
    if !WRITER.load(Ordering::Acquire) {
        flush();
    }
}

fn flush() {
    let Ok(mut rotated) = ROTATED.lock() else { return };
    let (lines, dropped) = {
        let Ok(mut q) = QUEUE.lock() else { return };
        let d = q.dropped;
        q.dropped = 0;
        (std::mem::take(&mut q.lines), d)
    };
    if lines.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(DIR);
    let mut paths: Vec<&'static str> = Vec::new();
    for (p, _) in lines.iter() {
        if !paths.contains(p) {
            paths.push(p);
        }
    }
    use std::io::Write;
    for (i, path) in paths.iter().enumerate() {
        if !rotated.contains(path) {
            rotated.push(path);
            let prev = format!("{}.prev", path);
            let _ = std::fs::remove_file(&prev);
            let _ = std::fs::rename(path, &prev);
        }
        let mut body = String::new();
        for (p, t) in lines.iter() {
            if p == path {
                body.push_str(t);
                body.push('\n');
            }
        }
        if i == 0 && dropped > 0 {
            body.push_str(&format!("({} line(s) dropped: the queue was full)\n", dropped));
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(body.as_bytes());
        }
    }
}
