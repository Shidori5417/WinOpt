//! Read Windows interface counters without a shell process on the sampling path.
#[path = "ip_config.rs"]
mod ip_config;
use serde::{Deserialize, Serialize};

use crate::interfaces as interfaces_api;
use interfaces_api::*;
use std::{
    fs,
    time::{Duration, Instant},
};
use windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2;
fn adapter(name: Option<&str>, route: bool) -> Result<MIB_IF_ROW2> {
    choose(&interfaces()?, name, route)
}
fn sample(name: Option<&str>, count: usize) -> Result {
    let mut prev = adapter(name, false)?;
    let mut start = Instant::now();
    let (mut peak_down, mut peak_up, mut received, mut sent) = (0f64, 0f64, 0u64, 0u64);
    for _ in 0..count {
        std::thread::sleep(Duration::from_secs(1));
        let next = adapter(name, false)?;
        let now = Instant::now();
        let (down, up) = rate(&prev, &next, now.duration_since(start).as_secs_f64())
            .ok_or("Bağlantı veya sayaçlar değişti. İzlemeyi yeniden başlatın.")?;
        println!("↓ {down:.2} Mbit/sn   ↑ {up:.2} Mbit/sn");
        received += next.InOctets - prev.InOctets;
        sent += next.OutOctets - prev.OutOctets;
        peak_down = peak_down.max(down);
        peak_up = peak_up.max(up);
        prev = next;
        start = now;
    }
    if count > 1 {
        println!(
            "Zirve ↓ {peak_down:.2} Mbit/sn   ↑ {peak_up:.2} Mbit/sn\nAlınan {received} bayt • Gönderilen {sent} bayt"
        )
    }
    Ok(())
}
fn save(name: Option<&str>) -> Result {
    let row = adapter(name, false)?;
    let configs = addresses::adapters()?;
    let data = ip_config::snapshot(&row, &configs)
        .ok_or("Bağdaştırıcı değişti veya IP yapılandırması yok.")?;
    let dest = super::local()?.join(format!(
        "WinOpt-network-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%f")
    ));
    super::write_json(&dest, &data)?;
    println!("Bağlantı yapılandırması kaydedildi • {}", dest.display());
    Ok(())
}
pub(super) fn run(args: &[&str]) -> Result {
    let name = args.get(1).copied();
    match args {
        [] => {
            let configs = addresses::adapters()?;
            for r in interfaces()? {
                println!(
                    "{}  •  {}  •  {}  •  {} Mbit/sn  •  ↓ {} B ↑ {} B",
                    text(&r.Alias),
                    text(&r.Description),
                    if r.OperStatus == 1 {
                        "Bağlı"
                    } else {
                        "Bağlı değil"
                    },
                    r.ReceiveLinkSpeed / 1_000_000,
                    r.InOctets,
                    r.OutOctets
                );
                if let Some(cfg) = ip_config::snapshot(&r, &configs) {
                    cfg.print();
                }
            }
            ip_config::print_connections()
        }
        ["--sample"] | ["--sample", _] => sample(name, 1),
        ["--watch"] | ["--watch", _] => sample(name, 60),
        ["--save"] | ["--save", _] => save(name),
        _ => Err("traffic [--sample | --watch | --save] [bağdaştırıcı]".into()),
    }
}

#[derive(Serialize, Deserialize)]
struct Idle {
    time: i64,
    id: u64,
    median: f64,
    p95: f64,
    down: f64,
    up: f64,
}
fn stats(values: &mut [u64]) -> Option<(f64, f64)> {
    values.sort_unstable();
    let len = values.len();
    if len == 0 {
        return None;
    }
    Some((
        (values[(len - 1) / 2] as f64 + values[len / 2] as f64) / 2.,
        values[(len * 95).div_ceil(100) - 1] as f64,
    ))
}
pub(super) fn latency(mode: &str) -> Result {
    let loaded = matches!(mode, "download" | "upload");
    let compare = loaded || mode == "idle";
    let count = if compare { 20 } else { 12 };
    let host = if mode == "ipv6" {
        "2606:4700:4700::1111"
    } else {
        "1.1.1.1"
    };
    let path = super::local()?.join("lab-idle.json");
    if mode == "idle" && path.try_exists().map_err(|e| e.to_string())? {
        fs::remove_file(&path).map_err(|e| e.to_string())?
    }
    let before = compare.then(|| adapter(None, true)).transpose()?;
    let start = Instant::now();
    let mut replies = crate::network::latency(host.parse().map_err(|_| "Geçersiz hedef.")?, count)?;
    let Some((median, p95)) = stats(&mut replies) else {
        return Err(format!("{host} yanıt vermedi. ICMP kısıtlanmış olabilir."));
    };
    println!(
        "{host}  •  {}/{count} yanıt  •  Kayıp %{:.1}  •  Medyan {median:.1} ms  •  P95 {p95:.1} ms",
        replies.len(),
        100. * (count - replies.len()) as f64 / count as f64
    );
    if let Some(initial) = before {
        if replies.len() < 12 {
            return Err("Karşılaştırma için en az 12 yanıt gerekiyor.".into());
        }
        let after = adapter(None, true)?;
        let (down, up) = rate(&initial, &after, start.elapsed().as_secs_f64())
            .ok_or("Bağlantı değişti. Tekrar ölçün.")?;
        let time = chrono::Utc::now().timestamp();
        // SAFETY: all bits in the NET_LUID integer view are valid.
        let id = unsafe { after.InterfaceLuid.Value };
        println!(
            "{}  ↓ {down:.2} Mbit/sn   ↑ {up:.2} Mbit/sn",
            text(&after.Alias)
        );
        if loaded {
            let base: Idle = fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .ok_or("Önce boşta ölçüm yapın.")?;
            if base.id != id || !(0..=600).contains(&time.saturating_sub(base.time)) {
                return Err("Aynı bağlantıda son 10 dakika içinde boşta ölçüm gerekiyor.".into());
            }
            let (now, prior) = if mode == "download" {
                (down, base.down)
            } else {
                (up, base.up)
            };
            if now < (prior * 2.).max(0.5) {
                return Err(
                    "Yeterli trafik yok. Büyük bir aktarım sürerken tekrar deneyin.".into(),
                );
            }
            println!(
                "Boşta ölçüme göre medyan {:+.1} ms • P95 {:+.1} ms",
                median - base.median,
                p95 - base.p95
            );
        } else {
            super::write_json(
                &path,
                &Idle {
                    time,
                    id,
                    median,
                    p95,
                    down,
                    up,
                },
            )?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counters() {
        let a = MIB_IF_ROW2 {
            InOctets: 20,
            OutOctets: 9,
            OperStatus: 1,
            ..Default::default()
        };
        let mut b = a;
        b.InOctets += 125000;
        b.OutOctets += 250000;
        assert_eq!(rate(&a, &b, 1.), Some((1., 2.)));
        assert!(rate(&b, &a, 1.).is_none());
        assert!(rate(&a, &b, 0.).is_none());
        b.OperStatus = 2;
        assert!(rate(&a, &b, 1.).is_none());
    }
    #[test]
    fn percentiles() {
        assert_eq!(stats(&mut []), None);
        assert_eq!(stats(&mut [15, 1, 3, 5]), Some((4., 15.)));
    }
}
