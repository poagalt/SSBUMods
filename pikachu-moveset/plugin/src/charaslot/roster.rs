//! ROWS FROM FILES: the characters mod-builder/app generates, registered by this plugin.
//!
//! WHY HERE. The character select patches and colour hooks that make an added row work can have
//! one owner only (native.rs): a second plugin doing the same would find the words already patched
//! and refuse, or patch them twice. So this plugin is the roster owner for every added row on the
//! card, and a generated character brings DATA, not code, for its row: one `.row` file in
//! `sd:/ultimate/rat-roster/`, written by mod-builder/app/generate.py and uploaded by its deploy.
//! The character's moveset is its own plugin (libcustom_<name_id>.nro), gated to its costumes,
//! exactly as George's is.
//!
//! THE FORMAT is lines of `key=value`, so no parser crate is needed:
//!
//!     format=1
//!     name=Test Fox
//!     name_id=testfox
//!     kind=7                      the host's FIGHTER_KIND
//!     ui_chara=0x0ff...            hash40("ui_chara_<name_id>")
//!     layout=0x12...               hash40("ui_chara_<name_id>_00")
//!     host_ui_chara=0x...          hash40("ui_chara_<host>")
//!     host_layout=0x...            hash40("ui_chara_<host>_00")
//!     costumes=120,121
//!     stat=0x0607cd5541;f;110.0;weight     hash; f|i|b|e; value; name
//!     motion=0x...;f;40.0;escape_air_cancel_frame   a fighter_param_motion value (dodges, rolls)
//!
//! A file that does not read cleanly, or whose row collides with one already registered (the same
//! ui_chara, or the same host with an overlapping costume), is skipped and logged. Nothing else
//! changes: the built-in rows (Rat of Doom, George) always come first.
use super::Row;
use crate::stats::generated::V;

/// A row read from a file, with what the stats split needs for it.
pub struct Loaded {
    pub row: &'static Row,
    pub kind: i32,
    pub fields: &'static [(u64, V, &'static str)],
    /// fighter_param_motion values, answered by src/params' script-param hook (stats::motion_for).
    pub motion: &'static [(u64, V, &'static str)],
}

const DIRS: &[&str] = &["sd:/ultimate/rat-roster", "sdmc:/ultimate/rat-roster"];

static mut LOADED: Option<Vec<Loaded>> = None;

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

fn hex(v: &str) -> Option<u64> {
    u64::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()
}

fn parse(text: &str) -> Result<(Row, i32, Vec<(u64, V, &'static str)>, Vec<(u64, V, &'static str)>), String> {
    let mut name = None;
    let mut name_id = None;
    let mut kind = None;
    let (mut ui_chara, mut layout, mut host, mut host_layout) = (None, None, None, None);
    let mut costumes: Vec<usize> = Vec::new();
    let mut fields = Vec::new();
    let mut motion = Vec::new();
    let mut format = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(format!("not key=value: {line}"));
        };
        match k.trim() {
            "format" => format = v.trim().parse::<u32>().ok(),
            "name" => name = Some(v.trim().to_string()),
            "name_id" => name_id = Some(v.trim().to_string()),
            "kind" => kind = v.trim().parse::<i32>().ok(),
            "ui_chara" => ui_chara = hex(v),
            "layout" => layout = hex(v),
            "host_ui_chara" => host = hex(v),
            "host_layout" => host_layout = hex(v),
            "costumes" => {
                for c in v.split(',') {
                    costumes.push(c.trim().parse::<usize>().map_err(|_| format!("bad costume {c}"))?);
                }
            }
            "stat" | "motion" => {
                let into_motion = k.trim() == "motion";
                let p: Vec<&str> = v.split(';').collect();
                if p.len() != 4 {
                    return Err(format!("bad stat line: {v}"));
                }
                let hash = hex(p[0]).ok_or(format!("bad stat hash {}", p[0]))?;
                let value = match p[1] {
                    "f" => V::F(p[2].parse::<f32>().map_err(|_| format!("bad float {}", p[2]))?),
                    "i" => V::I(p[2].parse::<i32>().map_err(|_| format!("bad int {}", p[2]))?),
                    "b" => V::B(p[2] == "1" || p[2] == "true"),
                    "e" => V::E(p[2].parse::<i32>().map_err(|_| format!("bad enum {}", p[2]))?),
                    t => return Err(format!("bad stat type {t}")),
                };
                if into_motion {
                    motion.push((hash, value, leak(p[3].trim())));
                } else {
                    fields.push((hash, value, leak(p[3].trim())));
                }
            }
            _ => {}
        }
    }
    if format != Some(1) {
        return Err("not format 1".into());
    }
    let name_id = name_id.ok_or("no name_id")?;
    if name_id.len() < 2 || !name_id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return Err(format!("name_id {name_id:?} must be lowercase letters and digits"));
    }
    let kind = kind.ok_or("no kind")?;
    if !(0..0x5e).contains(&kind) {
        return Err(format!("kind {kind} is not a fighter"));
    }
    if costumes.is_empty() || costumes.len() > 8 || costumes.iter().any(|&c| !(8..=127).contains(&c)) {
        return Err(format!("costumes {costumes:?} must be 1-8 of 8-127"));
    }
    let row = Row {
        name: leak(&name.unwrap_or_else(|| name_id.clone())),
        name_id: leak(&name_id),
        ui_chara: ui_chara.ok_or("no ui_chara")?,
        layout: layout.ok_or("no layout")?,
        host: host.ok_or("no host_ui_chara")?,
        host_layout: host_layout.ok_or("no host_layout")?,
        costumes: Box::leak(costumes.into_boxed_slice()),
        calls: None,
    };
    Ok((row, kind, fields, motion))
}

fn collides(a: &Row, b: &Row) -> bool {
    a.ui_chara == b.ui_chara || a.name_id == b.name_id || (a.host == b.host && a.costumes.iter().any(|c| b.costumes.contains(c)))
}

fn load() -> Vec<Loaded> {
    let mut out: Vec<Loaded> = Vec::new();
    let Some(dir) = DIRS.iter().find_map(|d| std::fs::read_dir(d).ok()) else {
        return out;
    };
    let mut paths: Vec<std::path::PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "row")).collect();
    paths.sort();
    for p in paths {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => {
                crate::telemetry::sink::diag(format!("[rat] ROSTER {name}: unreadable ({e}); skipped"));
                continue;
            }
        };
        match parse(&text) {
            Ok((row, kind, fields, motion)) => {
                if let Some(other) = super::BUILT_IN.iter().copied().chain(out.iter().map(|l| l.row)).find(|o| collides(&row, o)) {
                    crate::telemetry::sink::diag(format!(
                        "[rat] ROSTER {name}: {} collides with {} (same id, or the same host with an overlapping costume); skipped",
                        row.name, other.name));
                    continue;
                }
                crate::telemetry::sink::diag(format!(
                    "[rat] ROSTER {name}: {} ({:#x}) on kind {kind}, costumes {:?}, {} stat(s), {} dodge value(s)",
                    row.name, row.ui_chara, row.costumes, fields.len(), motion.len()));
                out.push(Loaded { row: Box::leak(Box::new(row)), kind, fields: Box::leak(fields.into_boxed_slice()),
                                  motion: Box::leak(motion.into_boxed_slice()) });
            }
            Err(e) => crate::telemetry::sink::diag(format!("[rat] ROSTER {name}: {e}; skipped")),
        }
    }
    out
}

/// Every row read from the card, read once on first use.
pub fn loaded() -> &'static [Loaded] {
    unsafe {
        let slot = &mut *core::ptr::addr_of_mut!(LOADED);
        if slot.is_none() {
            *slot = Some(load());
        }
        slot.as_deref().unwrap_or(&[])
    }
}
