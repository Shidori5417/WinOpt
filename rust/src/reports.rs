//! Shared, validated frame report format for CLI and desktop.
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
pub(crate) struct CaptureTarget {
    pub pid: u32,
    pub started: u64,
    pub name: String,
}
pub(crate) const BUCKETS: usize = 60;
pub(crate) const MAX_HISTORY: u64 = 512 * 1024;
pub(crate) const UNNAMED: &str = "Kayıt";

#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Metrics {
    pub(crate) source: String,
    pub(crate) count: usize,
    pub(crate) fps: f64,
    pub(crate) low: f64,
    pub(crate) mean: f64,
    pub(crate) p99: f64,
    pub(crate) peaks: Vec<f64>,
    pub(crate) spikes: usize,
    pub(crate) threshold: f64,
}

pub(crate) fn basename(s: &str) -> &str {
    let name = s.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    if name.trim().is_empty()
        || name.encode_utf16().count() > 255
        || name.chars().any(char::is_control)
    {
        UNNAMED
    } else {
        name
    }
}

pub(crate) fn valid_interval(ms: f64) -> bool {
    ms > 0. && ms <= 86_400_000. && (1000. / ms).is_finite()
}

impl Metrics {
    pub(crate) fn valid(&self) -> bool {
        self.count >= 100
            && self.spikes <= self.count
            && self.threshold >= 50.
            && self.peaks.len() == BUCKETS
            && self.peaks.iter().all(|&x| valid_interval(x))
            && self.fps > 0.
            && self.low > 0.
            && valid_interval(self.mean)
            && valid_interval(self.p99)
            && basename(&self.source) == self.source
    }
    pub(crate) fn matches(&self, reference: &Self) -> bool {
        self.source != UNNAMED && self.source.to_lowercase() == reference.source.to_lowercase()
    }
    pub(crate) fn summary(&self, reference: Option<&Self>) -> String {
        let peak = self.peaks.iter().copied().fold(0.0_f64, f64::max);
        let mut text = format!(
            "{} • {} kare aralığı\nOrtalama {:.1} FPS • %1 düşük {:.1} FPS\nKare süresi {:.2} ms • P99 {:.2} ms",
            self.source, self.count, self.fps, self.low, self.mean, self.p99
        );
        text.push_str(&format!(
            "\nOlası takılma • {:.2} ms eşiğini aşan {} kare aralığı • En uzun {peak:.2} ms",
            self.threshold, self.spikes
        ));
        if let Some(first) = reference.filter(|first| self.matches(first)) {
            text.push_str(&format!(
                "\nReferansa göre fark • Ortalama {:+.1} FPS • %1 düşük {:+.1} FPS • P99 {:+.2} ms",
                self.fps - first.fps,
                self.low - first.low,
                self.p99 - first.p99
            ));
        }
        text
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Report {
    pub(crate) time: String,
    pub(crate) imported: bool,
    pub(crate) metrics: Metrics,
}

pub(crate) fn read_reports(input: impl Read) -> Result<Vec<Report>, String> {
    let mut data = String::new();
    input
        .take(MAX_HISTORY + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_HISTORY {
        return Err("Ölçüm geçmişi çok büyük.".into());
    }
    let reports: Option<Vec<serde_json::Value>> =
        serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    Ok(reports
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let report: Report = serde_json::from_value(row).ok()?;
            if !report.metrics.valid() {
                return None;
            }
            DateTime::parse_from_rfc3339(&report.time).ok()?;
            Some(report)
        })
        .take(30)
        .collect())
}

impl Report {
    pub(crate) fn label(&self) -> String {
        let time = DateTime::parse_from_rfc3339(&self.time)
            .map(|t| {
                t.with_timezone(&Local)
                    .format("%d.%m.%Y %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default();
        format!("{time} • {}", if self.imported { "CSV" } else { "Canlı" })
    }
}
pub(crate) fn comparison(reports: &[Report], pair: Option<&str>) -> Result<String, String> {
    let (current, reference) = if let Some(pair) = pair {
        let (a, b) = pair
            .split_once(',')
            .ok_or("Ölçüm ve referans numarasını girin (1,2).")?;
        let find = |n: &str| {
            n.trim()
                .parse::<usize>()
                .ok()
                .and_then(|v| v.checked_sub(1))
                .and_then(|i| reports.get(i))
                .ok_or("Ölçüm bulunamadı.")
        };
        let (x, y) = (find(a)?, find(b)?);
        if std::ptr::eq(x, y) || !x.metrics.matches(&y.metrics) {
            return Err("Aynı oyuna ait iki ayrı ölçüm seçin.".into());
        }
        (x, Some(y))
    } else {
        let x = reports.first().ok_or("Ölçüm bulunamadı.")?;
        (
            x,
            reports[1..].iter().find(|r| x.metrics.matches(&r.metrics)),
        )
    };
    Ok(render(current, reference))
}
pub(crate) fn render(current: &Report, reference: Option<&Report>) -> String {
    let mut text = format!(
        "WinOpt • Oyun ölçümü\n{}\n{}\n",
        current.label(),
        current.metrics.summary(reference.map(|r| &r.metrics))
    );
    if let Some(r) = reference {
        text.push_str(&format!(
            "\nReferans • {}\n{}\n",
            r.label(),
            r.metrics.summary(None)
        ));
    }
    text.push_str("\nAynı sahneyi ve ayarları karşılaştırın. Takılma eşiği 50 ms veya medyan kare süresinin iki katından büyük olanıdır.\n");
    text
}
