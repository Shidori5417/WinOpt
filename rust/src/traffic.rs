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
    let data = adapter_snapshot::snapshot(&row, &configs)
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
                if let Some(cfg) = adapter_snapshot::snapshot(&r, &configs) {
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
    #[serde(default)]
    replies: Vec<u64>,
}
fn route_to(target: std::net::IpAddr) -> Result<(u64, std::net::IpAddr, String)> {
    use std::net::UdpSocket;
    let s = UdpSocket::bind(if target.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    })
    .map_err(|e| e.to_string())?;
    s.connect((target, 53))
        .map_err(|e| format!("Çıkış yolu bulunamadı • {e}"))?;
    let local = s.local_addr().map_err(|e| e.to_string())?.ip();
    let configs = addresses::adapters()?;
    let mut candidates = configs.iter().filter(|(_, c)| {
        c.addresses
            .iter()
            .any(|a| a.split(['%', '/']).next().and_then(|ip| ip.parse().ok()) == Some(local))
    });
    let Some((&id, _)) = candidates.next() else {
        return Err("Çıkış bağdaştırıcısı bulunamadı.".into());
    };
    if candidates.next().is_some() {
        return Err("Çıkış bağdaştırıcısı belirsiz.".into());
    }
    // SAFETY: Value covers the entire initialized NET_LUID union.
    let row = interfaces()?
        .into_iter()
        .find(|r| r.OperStatus == 1 && unsafe { r.InterfaceLuid.Value == id })
        .ok_or("Bağlantı değişti.")?;
    let data = adapter_snapshot::snapshot(&row, &configs).ok_or("Bağdaştırıcı değişti.")?;
    Ok((id, local, format!("UDP çıkışı • MTU {}\n{data}", row.Mtu)))
}
fn summary(replies: &[u64], count: usize) -> Result<(f64, f64, String)> {
    let (median, p95, jitter) = crate::network::link_metrics(replies)
        .ok_or("ICMP yanıtı yok. Hedef veya ağ ping isteklerini filtreliyor olabilir.")?;
    let jitter = jitter.map_or_else(|| "—".into(), |v| format!("{v:.1} ms"));
    Ok((
        median,
        p95,
        format!(
            "{}/{count} yanıt • Kayıp %{:.1} • Jitter {jitter}\nMedyan {median:.1} ms • P95 {p95:.1} ms",
            replies.len(),
            100. * (count - replies.len()) as f64 / count as f64
        ),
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
    let target = host.parse().map_err(|_| "Geçersiz hedef.")?;
    let route = (!compare).then(|| route_to(target)).transpose()?;
    let start = Instant::now();
    let replies = crate::network::latency(target, count)?;
    if let Some((id, local, report)) = route {
        let (end, ip, _) = route_to(target)?;
        if (id, local) != (end, ip) {
            return Err("Ölçüm sırasında ağ değişti. Yeniden ölçün.".into());
        }
        println!(
            "{report}\nYanıtlar (ms)   {}",
            replies
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join("   ")
        );
    }
    let (median, p95, details) = summary(&replies, count)?;
    println!("{host} • {details}");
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
            if !(12..=count).contains(&base.replies.len()) {
                return Err("Karşılaştırma için boşta testi yenileyin.".into());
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
            let (m, p, prior_details) = summary(&base.replies, count)?;
            let loss = (base.replies.len() as f64 - replies.len() as f64) * 100. / count as f64;
            println!(
                "Boşta {prior:.2} Mbit/sn • {prior_details}\nYükte {now:.2} Mbit/sn • Medyan {:+.1} ms • P95 {:+.1} ms • Kayıp {loss:+.1} yüzde puan\nYük altında tekrarlanan gecikme artışı kuyruklanmaya işaret edebilir. VPN ve Wi-Fi da sonucu etkileyebilir.",
                median - m,
                p95 - p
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
                    replies,
                },
            )?;
            println!("Aynı bağlantıda 10 dakika içinde indirme veya yükleme testini tamamlayın.");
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
        assert!(summary(&[], 12).is_err());
        let (median, p95, text) = summary(&[15, 1, 3, 5], 12).unwrap();
        assert_eq!(median, 4.);
        assert!((p95 - 13.5).abs() < 1e-6);
        assert!(text.contains("Jitter 6.0 ms"));
    }
}
