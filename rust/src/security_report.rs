#[derive(serde::Deserialize, serde::Serialize)]
pub struct Item {
    pub name: String,
    pub state: String,
    pub detail: String,
    pub enabled: Option<bool>,
}
