//! Wire format shared by the health command and its desktop page.
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Debug)]
pub struct Event {
    pub time: String,
    pub kind: String,
    pub name: String,
    pub id: u64,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Report {
    pub days: u32,
    pub captured: String,
    pub score: Option<u32>,
    pub truncated: bool,
    pub errors: Vec<String>,
    pub overview: Vec<String>,
    pub tips: Vec<String>,
    pub events: Vec<Event>,
}
