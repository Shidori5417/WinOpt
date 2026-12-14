//! One row per catalog setting. Do not expose saved registry or adapter values.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GPU_MODES: [&str; 3] = ["Windows seçsin", "Güç tasarrufu", "Yüksek performans"];
pub fn gpu_cards(exe: &str) -> Vec<serde_json::Value> {
    GPU_MODES.iter().enumerate().map(|(mode,name)|serde_json::json!({
        "id":format!("gaming.gpu.{mode}"),"catalogId":"gaming","title":format!("GPU • {name}"),
        "category":"Oyuna özel grafik tercihi","exclusiveGroup":"gaming.gpu",
        "description":exe,"refresh":"none","default":false,"risk":if mode==2 {"moderate"}else{"safe"},
        "breaks":if mode==2 {"Pil tüketimi artabilir. Sonuç donanım ve sürücü desteğine bağlıdır."}else{""}
    })).collect()
}

pub type Audit = BTreeMap<String, Row>;
pub const ADAPTER_WARNING: &str = "Ağ kartı yeniden başlatılacak";
#[derive(Serialize, Deserialize)]
pub struct Row {
    pub total: usize,
    pub applied: usize,
    pub admin: bool,
    pub error: Option<String>,
}
impl Row {
    pub fn pending(&self) -> bool {
        self.error.is_none() && self.applied < self.total
    }
    pub fn available(&self) -> bool {
        self.error.is_none() && self.total > 0
    }
}
