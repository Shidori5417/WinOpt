use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub tweaks: usize,
    pub applicable: usize,
    pub matched: usize,
    pub recommended: usize,
    pub errors: usize,
}
pub type Catalogs = BTreeMap<String, Summary>;
#[derive(Debug, Serialize, Deserialize)]
pub struct OverviewData {
    pub disk: Option<(u64, u64)>,
    pub logical_processors: Option<usize>,
    #[serde(flatten)]
    pub catalogs: Catalogs,
}
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Packages {
    pub total: usize,
    pub presets: usize,
    pub version: Option<String>,
    pub installed: Option<usize>,
    pub upgrades: Option<usize>,
    pub problems: Vec<String>,
}

pub const TOKEN: &str = "WINOPT_OVERVIEW_TOKEN";
pub fn export_dir(pid: u32, token: u128) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("winopt-overview-{pid}-{token}"))
}
