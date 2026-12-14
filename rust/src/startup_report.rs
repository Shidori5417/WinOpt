#[derive(serde::Serialize, serde::Deserialize, Default)]
pub struct Record {
    pub name: String,
    pub title: String,
    pub group: String,
    pub mode: String,
    pub status: String,
    pub editable: bool,
    pub note: String,
    pub command: String,
    pub required: String,
    pub dependents: String,
}
