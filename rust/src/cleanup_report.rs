use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default)]
pub struct Report {
    pub volumes: Vec<Volume>,
    pub files: Vec<Candidate>,
    pub skipped: usize,
    pub active: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Volume {
    pub root: String,
    pub total: u64,
    pub free: u64,
}
#[derive(Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub group: String,
    pub path: String,
    pub bytes: u64,
    pub modified: i64,
    pub enabled: bool,
}
pub(crate) fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        n /= 1024.;
        if n < 1024. {
            return format!("{n:.1} {unit}").replace('.', ",");
        }
    }
    unreachable!()
}
