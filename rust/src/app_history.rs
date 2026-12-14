//! Bounded, read-only history for the desktop. Keep the original JSONL untouched.
use crate::upgrade_report::{History, Operation};
use chrono::{DateTime, FixedOffset};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};

const WINDOW: u64 = 2 * 1024 * 1024;
const COUNT: usize = 250;
type Timed = (DateTime<FixedOffset>, Operation);

fn parse(bytes: &[u8], report: &mut History, rows: &mut Vec<Timed>) {
    // The C# writer timestamps a correction separately. Only a matching
    // per-job log within this file can identify the original operation.
    let mut jobs = HashMap::new();
    for line in bytes.split(|c| *c == b'\n') {
        let line = line
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(line)
            .trim_ascii();
        if line.is_empty() {
            continue;
        }
        let Some(mut row) = (line.len() <= 65536)
            .then(|| serde_json::from_slice::<Operation>(line).ok())
            .flatten()
        else {
            report.skipped += 1;
            continue;
        };
        let Ok(time) = DateTime::parse_from_rfc3339(&row.time) else {
            report.skipped += 1;
            continue;
        };
        if row.key.trim().is_empty()
            || row.key.len() > 512
            || row.package.as_ref().is_some_and(|p| p.len() > 512)
            || row.outcome.len() > 64
            || row.op.len() > 64
            || row.exit_code.as_ref().is_some_and(|v| v.len() > 64)
        {
            report.skipped += 1;
            continue;
        }
        if let Some(text) = row.message.as_mut()
            && text.len() > 1024
        {
            text.truncate(text.floor_char_boundary(1024));
            text.push('…');
        }
        if let Some(log) = row.log.take().filter(|s| !s.trim().is_empty()) {
            let id = (log, row.op.clone(), row.key.clone(), row.package.clone());
            if row.verification {
                if let Some(index) = jobs.remove(&id) {
                    rows[index] = (time, row);
                    continue;
                }
            } else if matches!(row.outcome.as_str(), "Done" | "DoneRebootRequired") {
                jobs.insert(id, rows.len());
            }
        }
        rows.push((time, row));
    }
}

pub(super) fn read(dirs: Vec<PathBuf>) -> Result<History, String> {
    let mut result = History::default();
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let mut file = match File::open(dir.join("history.jsonl")) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Uygulama geçmişi okunamadı. {e}")),
        };
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let mut bytes = Vec::new();
        let start = len.saturating_sub(WINDOW);
        file.seek(SeekFrom::Start(start.saturating_sub(1)))
            .map_err(|e| e.to_string())?;
        file.take(WINDOW + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let offset = if start > 0 {
            result.limited = true;
            bytes
                .iter()
                .position(|c| *c == b'\n')
                .map_or(bytes.len(), |n| n + 1)
        } else {
            0
        };
        parse(&bytes[offset..], &mut result, &mut rows);
    }
    rows.reverse();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    result.limited |= rows.len() > COUNT;
    result.rows = rows.into_iter().take(COUNT).map(|(_, r)| r).collect();
    Ok(result)
}
