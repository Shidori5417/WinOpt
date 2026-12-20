use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Advice {
    pub purpose: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub sampled_at: String,
    #[serde(default)]
    pub skipped_risk: usize,
    #[serde(default)]
    pub skipped_admin: usize,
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
