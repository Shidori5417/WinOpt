use serde::{Deserialize, Serialize};
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub rows: Vec<Row>,
    pub warning: Option<String>,
}
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct Row {
    pub title: String,
    pub store: String,
    pub folder: String,
    pub exe: Option<String>,
    pub profile: Option<String>,
    pub gpu: Option<usize>,
}
