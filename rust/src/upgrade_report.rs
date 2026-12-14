#[derive(serde::Serialize, serde::Deserialize, Debug)]
pub struct Upgrade {
    pub id: String,
    pub name: String,
    pub source: String,
    pub current: String,
    pub target: String,
}
