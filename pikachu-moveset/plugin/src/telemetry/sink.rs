// Writes telemetry to a file on the SD card, so a playtest can be read afterwards over FTP instead
// of needing a live `cargo skyline listen` session running at the same time.
//
// WHY THIS MATTERS FOR GETTING WORK DONE. Every gameplay fact about this mod has had to come back
// through a human describing what they saw. That is the right channel for "does it look right",
// and the wrong one for "which status did it enter on frame 12" -- and the second kind is most of
// what has actually been wrong. sys-ftpd answers regardless of what the console is running, so a
// file on the card can be read mid-session without interrupting anything.
//
// THE MOUNT PREFIX IS NOT GUESSED. Homebrew writes to `sdmc:/` (nxdumptool's own strings say so)
// while Skyline plugins inside the game process usually see `sd:/`, and nothing in the vendored
// code here settles it. So the first flush TRIES each candidate and keeps whichever accepts a
// write, then says which one it was on the TCP log. A wrong guess would have meant silently no
// file, which is the worst outcome for a diagnostic.
//
// Buffered, because a file write per frame at 60fps would be its own performance bug. Events
// accumulate in memory and a writer thread puts them on the card.
//
// THE GAME THREAD NEVER TOUCHES THE CARD. That was the intent above, and until 2026-10-20 it was
// not what happened: `diag` and `crumb` opened, appended and closed the file on the calling
// thread, per line, and the whip calls `diag` every frame -- its area line every second frame, the
// rope's position for twelve, the rope carry and the Lariat every frame they run. This card does
// about 300 KB/s through Skyline's fs layer, shared with the game's own streaming (see
// `exedump`), so each of those lines was a wait on the SD queue inside the frame. "Alolan whip
// lags the game a lot sometimes when used": the sometimes is the card's own latency.
//
// So the queue and the card are separate locks now. `log`, `diag` and `crumb` take only the
// queue, for a push; the writer thread takes the card, swaps the queue out, and does the I/O.
// Skyline's own `println` is already this shape -- a copy into a queue its thread sends every
// 100 ms (skyline-dev/skyline src/skyline/logger/Logger.cpp) -- so the TCP side costs nothing.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Candidate mount prefixes, tried in order on the first flush.
const CANDIDATES: &[&str] = &["sd:/", "sdmc:/", ""];
/// Where the log lands once a prefix works.
const NAME: &str = "rat-telemetry.log";
/// How often the writer thread empties the queue onto the card.
///
/// 133 ms IS THE OLD EIGHT FRAMES. It was 120 frames once, and a crash therefore lost the move
/// that caused it -- the session that crashed on the Alolan Whip's rope throw left a 365-byte log,
/// the install lines and nothing else. Eight frames bounds what a crash can destroy to something
/// smaller than a single move, and the writer keeps that bound without the game waiting for it.
const FLUSH_MS: u64 = 133;
/// Only if the writer thread could not start: flush from `tick` every this many calls, on the
/// calling thread, which is what every flush did before the writer existed.
const FLUSH_FRAMES: u32 = 8;
/// Hard cap so a stalled card cannot grow the queue without bound. Lines past it are counted and
/// the count is written, so a gap in the log is never silent.
const MAX_LINES: usize = 4096;
/// Whether `crumb` waits for its line to reach the card.
///
/// OFF, BECAUSE A CRUMB ON THE GAME THREAD IS A FRAME SPENT WAITING ON THE CARD. A whip takes and
/// releases a victim and forces their status two or three times, each one a crumb, so this was a
/// hitch per grab. With the writer thread the most a crash can lose is one 133 ms batch, and the
/// crash report names the engine function. Turn it back on for a crash whose LAST line is the
/// question -- the crumb before a call that does not return.
const SYNC_CRUMBS: bool = false;

/// The lines waiting for the writer. Game threads hold this lock for a push and nothing else.
struct Queue {
    lines: Vec<String>,
    /// Lines refused because the queue was at MAX_LINES, reported on the next write.
    dropped: u32,
    /// `tick` calls since the last flush, for the no-writer fallback only.
    since_flush: u32,
}

/// The file. Held across the I/O, by the writer thread -- and by a game thread only when there
/// is no writer, or for a crumb with SYNC_CRUMBS on.
struct Card {
    /// None until a prefix has been proven to work; Some("") means every candidate failed and we
    /// have stopped trying.
    path: Option<String>,
    probed: bool,
    /// Bytes written this session, reported so a silently-empty log is distinguishable from a
    /// silently-failing one.
    written: u64,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    lines: Vec::new(),
    dropped: 0,
    since_flush: 0,
});

static CARD: Mutex<Card> = Mutex::new(Card {
    path: None,
    probed: false,
    written: 0,
});

/// The writer thread is running, so nothing else needs to flush.
static WRITER: AtomicBool = AtomicBool::new(false);

/// Start the writer thread. Call first thing in `main`: until it runs, `diag` and `crumb` write
/// on the calling thread, as they always did.
pub fn install() {
    let spawned = std::thread::Builder::new().spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(FLUSH_MS));
        flush();
    });
    match spawned {
        Ok(_) => WRITER.store(true, Ordering::Release),
        Err(e) => println!("[rat] telemetry sink: writer thread did not start ({e}), flushing per frame"),
    }
}

fn push(line: String) {
    let Ok(mut q) = QUEUE.lock() else { return };
    if q.lines.len() < MAX_LINES {
        q.lines.push(line);
    } else {
        q.dropped += 1;
    }
}

fn writer_running() -> bool {
    WRITER.load(Ordering::Acquire)
}

/// Queue one line. Cheap: a String push under a short lock, no I/O.
pub fn log(line: String) {
    push(line);
}

/// Queue one line, and send it to the TCP log as well.
///
/// THIS USED TO WRITE THE FILE BEFORE RETURNING, for install-time and load-time markers, where
/// there are a handful of lines and the cost is irrelevant -- and it was then called from the
/// whip's per-frame code, where the cost was the lag. The writer thread puts it on the card within
/// FLUSH_MS; before the writer has started it still writes immediately.
pub fn diag(line: String) {
    println!("{line}");
    push(line);
    if !writer_running() {
        flush();
    }
}

/// A breadcrumb before a call that might not return.
///
/// WHY THIS IS NOT JUST ANOTHER LOG LINE. Three of the crashes this project has diagnosed were
/// the same shape -- we handed a victim, or ourselves, to engine code written for a different
/// fighter, and it dereferenced something that fighter has and Pikachu does not. The Alolan
/// Whip's rope throw is the clearest: `SWING_GAOGAEN_THROWN` calls `LinkModule::get_parent_pos`
/// for Incineroar's ROPE article, unguarded, and there is no rope, so it reads through null.
///
/// Every one of those was found from the Atmosphere crash report, which names the engine
/// function but not WHICH OF OUR CALLS reached it or with what arguments. A crumb closes that gap.
/// With SYNC_CRUMBS on, the bytes are on the card before control leaves our code; with it off --
/// the default, see the constant -- they are on it within FLUSH_MS. Not on the TCP log either way.
pub fn crumb(line: String) {
    push(line);
    if SYNC_CRUMBS || !writer_running() {
        flush();
    }
}

/// Call once per frame. Does nothing while the writer thread runs; without one, flushes every
/// FLUSH_FRAMES calls or when the queue is full.
pub fn tick() {
    if writer_running() {
        return;
    }
    {
        let Ok(mut q) = QUEUE.lock() else { return };
        q.since_flush += 1;
        if q.since_flush < FLUSH_FRAMES && q.lines.len() < MAX_LINES {
            return;
        }
        q.since_flush = 0;
    }
    flush();
}

/// Swap the queue out and write it. The card lock is taken FIRST and held across the swap, so two
/// flushers -- the writer and a SYNC_CRUMBS crumb -- cannot write their batches out of order.
fn flush() {
    let Ok(mut card) = CARD.lock() else { return };
    let (mut lines, dropped) = {
        let Ok(mut q) = QUEUE.lock() else { return };
        let dropped = q.dropped;
        q.dropped = 0;
        (std::mem::take(&mut q.lines), dropped)
    };
    if dropped > 0 {
        lines.push(format!("[rat] telemetry sink: {dropped} line(s) dropped, queue full at {MAX_LINES}"));
    }
    flush_locked(&mut card, lines);
}

fn flush_locked(s: &mut Card, lines: Vec<String>) {
    if lines.is_empty() {
        return;
    }

    // Probe once. A candidate counts as working only if a real write succeeds -- checking that a
    // directory exists would not prove it is writable from inside the game process.
    if !s.probed {
        s.probed = true;
        for prefix in CANDIDATES {
            let candidate = format!("{prefix}{NAME}");
            // THE PROBE USED TO BE `fs::write`, WHICH TRUNCATES -- SO EVERY LAUNCH ERASED THE
            // PREVIOUS SESSION'S LOG.
            //
            // That destroyed the only record of the run that mattered. A crash closes the game;
            // the next launch wipes the file; by the time anyone reads it, it contains a clean
            // session with no crash in it. Round 2 lost the cargo freeze exactly that way -- the
            // log showed no `throw_f` at all and zero CARGO lines, not because the code did not
            // run but because its evidence had already been overwritten.
            //
            // So the previous log is ROTATED to `.prev` first, and this one is appended to. Two
            // sessions survive at once, which is what "it crashed, then I restarted and played
            // more" actually needs.
            // THE DESTINATION IS REMOVED FIRST, AND THE RESULT IS REPORTED. Horizon's filesystem
            // fails a rename onto an existing path rather than replacing it, and this discarded
            // the error -- so `.prev` was created by the FIRST run that ever wrote a log and then
            // froze there forever, while every later session was truncated by the `write` below
            // at the next launch. The intent described above was never once achieved.
            //
            // Found 2026-09-18 when the log from the Yato playtest was wanted and `.prev` turned
            // out to hold build 2e8065d from 2026-09-10, eight days and many sessions earlier.
            // That is the exact failure the comment above says this code exists to prevent.
            let prev = format!("{prefix}{NAME}.prev");
            let _ = std::fs::remove_file(&prev);
            let rotated = std::fs::rename(&candidate, &prev).is_ok();
            match std::fs::write(&candidate, b"[rat] telemetry sink opened\n") {
                Ok(()) => {
                    // Says whether the rotation ACTUALLY happened, because silently believing it
                    // had is what lost eight days of logs.
                    if rotated {
                        println!("[rat] telemetry sink: writing to {candidate}, previous run kept as {prev}");
                    } else {
                        println!("[rat] telemetry sink: writing to {candidate}, no previous run to rotate");
                    }
                    s.path = Some(candidate);
                    break;
                }
                Err(e) => {
                    println!("[rat] telemetry sink: {candidate} rejected ({e})");
                }
            }
        }
        if s.path.is_none() {
            println!("[rat] telemetry sink: no writable path found, staying on the TCP log only");
        }
    }

    let Some(path) = s.path.clone() else {
        // Nowhere to put them. Drop rather than accumulate, since the TCP log already has them.
        return;
    };

    let body: String = lines.join("\n") + "\n";

    // Append. Opened per flush rather than held open: a handle kept across a crash or a stage
    // reload is a handle that can be left dangling, and two flushes a second do not need one.
    use std::io::Write;
    match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut f) => {
            if f.write_all(body.as_bytes()).is_ok() {
                s.written += body.len() as u64;
            }
        }
        Err(e) => println!("[rat] telemetry sink: append to {path} failed ({e})"),
    }
}

/// The mount prefix the sink proved writable, for anything else that wants to write to the card.
///
/// EXISTS SO THE PREFIX IS PROBED ONCE. `sd:/` versus `sdmc:/` is settled by trying a real write
/// and keeping whichever worked (see `flush_locked`), and that answer should not be re-derived --
/// or worse, guessed differently -- by a second writer. Returns an empty string before the first
/// flush, which callers should treat as "not ready yet" rather than as the current directory.
pub fn prefix() -> String {
    let Ok(s) = CARD.lock() else { return String::new() };
    match &s.path {
        Some(p) => p.trim_end_matches(NAME).to_string(),
        None => String::new(),
    }
}
