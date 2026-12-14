use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Battery {
    pub name: String,
    pub status: String,
    pub charge: Option<u64>,
    pub minutes: Option<u64>,
}
#[derive(Serialize, Deserialize)]
pub struct Setting {
    pub title: String,
    pub ac: Result<String, String>,
    pub dc: Result<String, String>,
}
#[derive(Serialize, Deserialize)]
pub struct Power {
    pub plan: Result<String, String>,
    pub settings: Result<Vec<Setting>, String>,
    pub plugged: Option<bool>,
    pub saver: Option<bool>,
    pub batteries: Result<Vec<Battery>, String>,
}
#[derive(Serialize, Deserialize)]
pub struct Diagnostic {
    pub title: String,
    pub option: String,
    pub result: Result<String, String>,
}
