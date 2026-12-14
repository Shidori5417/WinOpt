use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct App {
    pub id: String,
    pub name: String,
    pub category: String,
    pub winget: Option<String>,
    pub msstore: Option<String>,
    pub homepage: Option<String>,
    pub note: Option<String>,
    pub scope: Option<String>,
    pub description: Option<String>,
    pub exclusive_group: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub apps: Vec<String>,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Catalog {
    pub apps: Vec<App>,
    pub presets: Vec<Preset>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Report {
    pub catalog: Catalog,
    pub installed: BTreeMap<String, String>,
    pub error: Option<String>,
}
