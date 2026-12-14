use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
pub struct Report {
    pub files: Vec<Row>,
    pub skipped: usize,
    pub unreadable: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Row {
    pub path: String,
    pub bytes: u64,
    pub category: String,
    pub modified: u64,
    pub group: usize,
}
