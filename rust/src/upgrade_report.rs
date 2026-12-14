#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct Upgrade {
    pub id: String,
    pub name: String,
    pub source: String,
    pub current: String,
    pub target: String,
}

#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
pub struct History {
    pub rows: Vec<Operation>,
    pub skipped: usize,
    pub limited: bool,
}
#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct Operation {
    pub time: String,
    pub op: String,
    pub key: String,
    pub package: Option<String>,
    pub outcome: String,
    #[serde(default)]
    pub verification: bool,
    pub message: Option<String>,
    #[serde(rename = "exitCode")]
    pub exit_code: Option<String>,
    pub attempts: Option<u32>,
    pub seconds: Option<f64>,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    pub log: Option<String>,
}
