//! Summary shared between the engine and GUI. Never include saved registry values.
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default)]
pub struct Report {
    pub directory: String,
    pub items: Vec<Item>,
    pub errors: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Item {
    pub path: String,
    pub created: String,
    pub label: String,
    pub build: String,
    pub count: usize,
    pub completed: usize,
    #[serde(default)]
    pub unverified: usize,
    pub admin: bool,
    pub digest: String,
    pub groups: Vec<Group>,
}
#[derive(Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub count: usize,
}
