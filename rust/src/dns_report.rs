use serde::{Deserialize, Serialize};
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Timing {
    pub provider: Option<String>,
    pub label: String,
    pub median: Option<f64>,
    pub p90: Option<f64>,
    pub failures: usize,
    pub attempts: usize,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct DnsRun {
    pub time: String,
    pub rounds: usize,
    pub domains: usize,
    pub vpn: bool,
    pub intercepted: bool,
    pub timings: Vec<Timing>,
}
impl DnsRun {
    pub fn valid(&self) -> bool {
        chrono::DateTime::parse_from_rfc3339(&self.time).is_ok()
            && self.rounds > 0
            && self.domains > 0
            && !self.timings.is_empty()
            && self.timings.iter().all(|t| {
                !t.label.is_empty()
                    && t.attempts > 0
                    && t.failures <= t.attempts
                    && match (t.median, t.p90) {
                        (None, None) => true,
                        (Some(m), Some(p)) => m >= 0. && p >= 0.,
                        _ => false,
                    }
            })
    }
    pub fn delta(&self, t: &Timing, old: &Self) -> Option<f64> {
        if self.vpn
            || old.vpn
            || self.intercepted
            || old.intercepted
            || self.rounds != old.rounds
            || self.domains != old.domains
        {
            return None;
        }
        let id = t.provider.as_ref()?;
        Some(
            t.median?
                - old
                    .timings
                    .iter()
                    .find(|p| p.provider.as_ref() == Some(id))?
                    .median?,
        )
    }
}
#[derive(Deserialize, Serialize)]
pub struct Detail {
    pub ip: String,
    pub cold: Option<f64>,
    pub worst: Option<f64>,
}
#[derive(Deserialize, Serialize)]
pub struct Ping {
    pub target: String,
    pub sent: usize,
    pub received: usize,
    pub mean: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub jitter: Option<f64>,
}
#[derive(Deserialize, Serialize)]
pub struct Report {
    pub run: DnsRun,
    #[serde(default)]
    pub vpn_adapters: Vec<String>,
    pub details: Vec<Detail>,
    pub pings: Vec<Ping>,
    pub message: String,
    pub suggestion: Option<String>,
    pub save_error: Option<String>,
}
