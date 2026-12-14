use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default)]
pub struct Inventory {
    pub items: Vec<Program>,
    pub warnings: Vec<String>,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub version: String,
    pub publisher: String,
    pub key: String,
    pub scope: String,
    pub bytes: u64,
    pub size: String,
    pub removable: bool,
}

pub fn fold(text: &str) -> String {
    text.trim().replace(['İ', 'ı'], "i").to_lowercase()
}
pub fn matches(name: &str, publisher: &str, search: &str) -> bool {
    search.is_empty() || fold(&format!("{name} {publisher}")).contains(search)
}
