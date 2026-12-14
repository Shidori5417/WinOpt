use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Advice {
    pub purpose: String,
    pub key: String,
    pub title: String,
    pub description: String,
    pub summary: Vec<String>,
    pub pending: Vec<Suggestion>,
    pub active: usize,
    pub unsupported: usize,
    pub failed: usize,
    pub skipped: usize,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    pub title: String,
    pub description: String,
    pub caution: String,
    pub moderate: bool,
    pub admin: bool,
}
