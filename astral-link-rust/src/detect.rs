use crate::model::{Config, Session};
use std::{fs::{self, File}, io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use sysinfo::{System, ProcessesToUpdate, ProcessRefreshKind};

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn epoch(t: SystemTime) -> u64 { t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

fn process_name_matches(actual: &str, expected: &str) -> bool {
    let a = actual.to_ascii_lowercase();
    let e = expected.to_ascii_lowercase();
    a.trim_end_matches(".exe") == e.trim_end_matches(".exe")
}
fn event_time(line: &str, creation: u64, now: u64) -> u64 {
    let mut parts = line.split_whitespace().next().unwrap_or("").split(':');
    let parsed = (|| Some(parts.next()?.parse::<u64>().ok()?.saturating_mul(3600)
        .saturating_add(parts.next()?.parse::<u64>().ok()?.saturating_mul(60))
        .saturating_add(parts.next()?.parse::<u64>().ok()?)))();
    parsed.map(|delta| creation.saturating_add(delta).min(now)).unwrap_or(now)
}
#[derive(Default)]
pub struct Detector {
    sys: System,
    log: Option<PathBuf>,
    offset: u64,
    partial: Vec<u8>,
    session: Session,
}
fn candidates(dir: &Path, depth: u8, out: &mut Vec<(PathBuf,u64,u64)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for ent in entries.flatten() {
        let path = ent.path();
        let Ok(ty) = ent.file_type() else { continue };
        if ty.is_dir() && depth > 0 {
            candidates(&path, depth-1, out);
        } else if ty.is_file() {
            let name = ent.file_name().to_string_lossy().to_ascii_lowercase();
            if !((name.starts_with("artemis") || name.starts_with("moonlight")) && name.ends_with(".log")) { continue; }
            if let Ok(meta) = ent.metadata() {
                let modified = meta.modified().map(epoch).unwrap_or(0);
                let created = meta.created().map(epoch).unwrap_or(modified);
                out.push((path, modified, created));
            }
        }
    }
}
impl Detector {
    pub fn scan(&mut self, cfg: &Config) -> (Option<(String,u64)>, String) {
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
        let start = self.sys.processes().values()
            .filter(|p| cfg.process_names.iter().any(|n| process_name_matches(&p.name().to_string_lossy(), n)))
            .map(|p| p.start_time()).max();
        let Some(start) = start else {
            self.reset();
            return (None, "Waiting for Artemis / Moonlight".into());
        };
        let mut files = Vec::new();
        candidates(&std::env::temp_dir(), 0, &mut files);
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            for sub in ["Artemis Desktop Project", "Moonlight Game Streaming Project", "Artemis", "Moonlight"] {
                candidates(&base.join(sub), 2, &mut files);
            }
        }
        for dir in &cfg.log_directories { candidates(Path::new(dir), 1, &mut files); }
        // Don't revive an ended session from a stale log belonging to a dead process.
        files.retain(|(_,modified,created)| *modified >= start.saturating_sub(3) && *created >= start.saturating_sub(3));
        files.sort_by_key(|(_,modified,created)| (*created,*modified));
        let Some((latest,_,created)) = files.pop() else {
            self.reset();
            return (None, "Client open; waiting for a current log".into());
        };
        let Ok(mut file) = File::open(&latest) else {
            self.reset();
            return (None, "Cannot read client log".into());
        };
        let Ok(meta) = file.metadata() else { self.reset(); return (None, "Cannot inspect client log".into()); };
        let len = meta.len();
        if self.log.as_ref() != Some(&latest) || len < self.offset {
            self.reset();
            self.log = Some(latest);
            // Tail a bounded amount of historical log, not gigabytes of debug output.
            self.offset = len.saturating_sub(8 * 1024 * 1024);
        }
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            self.reset(); return (None, "Cannot seek client log".into());
        }
        // Limit amount processed per poll. Never publish a historical session before
        // reading all currently available bytes (a trailing disconnect may exist).
        let mut chunk = Vec::new();
        if file.take(1024 * 1024).read_to_end(&mut chunk).is_err() {
            self.reset(); return (None, "Cannot read client log".into());
        }
        self.offset += chunk.len() as u64;
        self.partial.extend_from_slice(&chunk);
        let mut consumed = 0;
        let now = unix_now();
        for line in self.partial.split_inclusive(|&b| b == b'\n') {
            if line.last() != Some(&b'\n') { break; }
            let line = String::from_utf8_lossy(line);
            self.session.feed(&line, event_time(&line, created, now));
            consumed += line.len();
        }
        self.partial.drain(..consumed);
        if self.partial.len() > 1024 * 1024 { self.partial.clear(); }
        if self.offset < len { return (None, "Reading client log".into()); }
        let state = if let Some((id,_)) = &self.session.active {
            format!("Streaming | app ID {id}")
        } else { "Client open; no active stream".into() };
        (self.session.active.clone(), state)
    }
    fn reset(&mut self) {
        self.log = None;
        self.offset = 0;
        self.partial.clear();
        self.session = Session::default();
    }
}
