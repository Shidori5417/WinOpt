use serde::{Deserialize, Serialize};
#[derive(Default, Serialize, Deserialize)]
pub struct List {
    pub items: Vec<Backup>,
    pub skipped: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Backup {
    pub path: String,
    pub time: String,
    pub count: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Comparison {
    pub time: String,
    pub total: usize,
    pub digest: String,
    #[serde(default)]
    pub notices: Vec<String>,
    pub changes: Vec<Change>,
}
#[derive(Serialize, Deserialize)]
pub struct Change {
    pub key: String,
    pub current: String,
    pub target: String,
}
