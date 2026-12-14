use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Baseline {
    pub time: String,
    pub cpu: f64,
    pub range: f64,
    pub ram: f64,
    pub total: f64,
    pub free: f64,
}
impl Baseline {
    pub fn compare(&self, prev: &Self) -> String {
        // Earlier builds could shift the last digit of a GiB value on JSON import.
        // Compare physical byte counts, including when reading those old records.
        if (prev.total * 1073741824.).round() != (self.total * 1073741824.).round() {
            return "Bellek kapasitesi değişti. Yeni referans oluşturun.".into();
        }
        let delta = self.cpu - prev.cpu;
        let note = if delta.abs() <= self.range.max(prev.range).max(1.) {
            "CPU farkı küçük veya örnekler değişken."
        } else {
            "Aynı yükle tekrarlayarak doğrulayın."
        };
        format!(
            "Son iki ölçüm • CPU {delta:+.1} puan • RAM {:+.2} GiB • Boş alan {:+.1} GiB\n{note}",
            self.ram - prev.ram,
            self.free - prev.free
        )
    }
}
