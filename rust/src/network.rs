//! Read-only DNS and ICMP benchmark. No resolver or adapter settings are changed.
use crate::dns_report::{Detail, DnsRun, Ping, Report, Timing};
use std::{
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket},
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, INVALID_HANDLE_VALUE},
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::{AF_INET, AF_INET6, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS},
    Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
};

const DOMAINS: [&str; 10] = [
    "google.com",
    "youtube.com",
    "wikipedia.org",
    "github.com",
    "discord.com",
    "steamcommunity.com",
    "microsoft.com",
    "cloudflare.com",
    "trendyol.com",
    "eksisozluk.com",
];
const TIMEOUT: Duration = Duration::from_secs(2);
const DEAD_AFTER: usize = 3;
const CATALOG: &str = include_str!("../../catalogs/ag.json");

#[derive(Default)]
struct Interfaces {
    gateway_kind: Option<&'static str>,
    dns: Vec<Ipv4Addr>,
    gateway: Option<Ipv4Addr>,
    vpn: Vec<String>,
    routes: Vec<(Ipv4Addr, String, Option<Ipv4Addr>)>,
}

// SAFETY: caller keeps the GetAdaptersAddresses allocation alive.
unsafe fn ipv4(address: SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    if address.lpSockaddr.is_null() || address.iSockaddrLength < size_of::<SOCKADDR_IN>() as i32 {
        return None;
    }
    let addr = unsafe { address.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned() };
    if addr.sin_family != AF_INET {
        return None;
    }
    let ip = Ipv4Addr::from(unsafe { addr.sin_addr.S_un.S_addr }.to_ne_bytes());
    (!ip.is_unspecified()).then_some(ip)
}

unsafe fn wide(s: *const u16) -> String {
    if s.is_null() {
        return String::new();
    }
    // The API returns null-terminated UTF-16 strings owned by the adapter buffer.
    unsafe {
        let mut n = 0;
        while *s.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(s, n))
    }
}

fn interfaces() -> Result<Interfaces, String> {
    let mut result = Interfaces::default();
    let mut bytes = 15_000u32;
    for _ in 0..3 {
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
        let mut next = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the aligned buffer holds at least 'bytes' bytes. Only follow API
        // pointers on success, copying all results before dropping the allocation.
        unsafe {
            let status = GetAdaptersAddresses(
                AF_INET.into(),
                GAA_FLAG_INCLUDE_GATEWAYS,
                ptr::null(),
                next,
                &mut bytes,
            );
            if status == ERROR_BUFFER_OVERFLOW {
                continue;
            }
            if status != 0 {
                return Err(format!("Ağ kartları okunamadı ({status})"));
            }
            while let Some(adapter) = next.as_ref() {
                next = adapter.Next;
                if adapter.OperStatus != IfOperStatusUp {
                    continue;
                }
                let name = format!(
                    "{} ({})",
                    wide(adapter.FriendlyName),
                    wide(adapter.Description)
                );
                let lower = name.to_ascii_lowercase();
                if adapter.IfType == IF_TYPE_PPP
                    || [
                        "wireguard",
                        "wintun",
                        "tap-",
                        "vpn",
                        "tailscale",
                        "zerotier",
                    ]
                    .iter()
                    .any(|tag| lower.contains(tag))
                {
                    result.vpn.push(name);
                }
                if matches!(adapter.IfType, IF_TYPE_SOFTWARE_LOOPBACK | IF_TYPE_TUNNEL) {
                    continue;
                }
                let mut dns = adapter.FirstDnsServerAddress;
                while let Some(entry) = dns.as_ref() {
                    if let Some(ip) = ipv4(entry.Address).filter(|ip| !result.dns.contains(ip)) {
                        result.dns.push(ip);
                    }
                    dns = entry.Next;
                }
                let mut gateway = adapter.FirstGatewayAddress;
                let mut choices = Vec::new();
                while let Some(entry) = gateway.as_ref() {
                    if let Some(ip) = ipv4(entry.Address) {
                        result.gateway.get_or_insert(ip);
                        let kind = match adapter.IfType {
                            IF_TYPE_ETHERNET_CSMACD => "Ethernet",
                            IF_TYPE_IEEE80211 => "Wi-Fi",
                            _ => "Diğer",
                        };
                        result.gateway_kind = Some(match result.gateway_kind {
                            Some(prev) if prev != kind => "Karma",
                            _ => kind,
                        });
                        if !choices.contains(&ip) {
                            choices.push(ip);
                        }
                    }
                    gateway = entry.Next;
                }
                let mut local = adapter.FirstUnicastAddress;
                while let Some(entry) = local.as_ref() {
                    if let Some(ip) = ipv4(entry.Address) {
                        result.routes.push((
                            ip,
                            wide(adapter.FriendlyName),
                            select_gateway(&choices, ip, entry.OnLinkPrefixLength),
                        ));
                    }
                    local = entry.Next;
                }
            }
        }
        return Ok(result);
    }
    Err("Ağ kartları değişti, yeniden deneyin.".into())
}

fn random_id() -> Result<u16, String> {
    let mut bytes = [0; 2];
    // SAFETY: the system RNG writes two bytes to the supplied array.
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            bytes.as_mut_ptr(),
            2,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err("DNS sorgu kimliği oluşturulamadı.".into());
    }
    Ok(u16::from_be_bytes(bytes))
}

fn packet(id: u16, name: &str) -> Option<Vec<u8>> {
    let mut bytes = vec![0; 12];
    bytes[..2].copy_from_slice(&id.to_be_bytes());
    bytes[2] = 1; // recursion desired
    bytes[5] = 1; // one question
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.len() > 253 || !name.is_ascii() {
        return None;
    }
    for label in name.split('.') {
        if !(1..=63).contains(&label.len()) {
            return None;
        }
        bytes.push(label.len() as u8);
        bytes.extend_from_slice(label.as_bytes());
    }
    bytes.extend_from_slice(&[0, 0, 1, 0, 1]); // A, IN
    Some(bytes)
}

// Ignore unrelated datagrams. Count NOERROR and NXDOMAIN as completed queries.
fn valid_reply(request: &[u8], reply: &[u8]) -> Option<bool> {
    if reply.len() < request.len()
        || reply[..2] != request[..2]
        || reply[2] & 0xf8 != 0x80
        || reply[4..6] != [0, 1]
        || !reply[12..request.len()].eq_ignore_ascii_case(&request[12..])
    {
        return None;
    }
    Some(reply[2] & 2 == 0 && matches!(reply[3] & 0xf, 0 | 3))
}

fn query(ip: Ipv4Addr, domain: &str, timeout: Duration) -> Result<Option<f64>, String> {
    query_at((ip, 53), domain, timeout)
}

fn query_at(
    server: (Ipv4Addr, u16),
    domain: &str,
    timeout: Duration,
) -> Result<Option<f64>, String> {
    let request = packet(random_id()?, domain).ok_or("Geçersiz alan adı")?;
    let probe = || -> std::io::Result<Option<f64>> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.connect(server)?;
        let mut buf = [0; 4096];
        let start = Instant::now();
        socket.send(&request)?;
        while let Some(left) = timeout
            .checked_sub(start.elapsed())
            .filter(|left| !left.is_zero())
        {
            socket.set_read_timeout(Some(left))?;
            let n = socket.recv(&mut buf)?;
            let elapsed = start.elapsed();
            if let Some(ok) = valid_reply(&request, &buf[..n]) {
                return Ok((ok && elapsed <= timeout).then_some(elapsed.as_secs_f64() * 1000.0));
            }
        }
        Ok(None)
    };
    Ok(probe().unwrap_or(None))
}

#[derive(Default)]
struct Samples {
    sent: usize,
    times: Vec<f64>,
}

pub(crate) fn link_metrics(times: &[u64]) -> Option<(f64, f64, Option<f64>)> {
    let s = Samples {
        sent: times.len(),
        times: times.iter().map(|&x| x as f64).collect(),
    };
    Some((
        s.percentile(0.5)?,
        s.percentile(0.95)?,
        (times.len() > 1).then(|| s.jitter()),
    ))
}
impl Samples {
    fn add(&mut self, time: Option<f64>) {
        self.sent += 1;
        self.times.extend(time);
    }
    fn dead(&self) -> bool {
        self.sent >= DEAD_AFTER && self.times.is_empty()
    }
    fn reliable(&self) -> bool {
        (self.sent - self.times.len()) * 10 < self.sent
    }
    fn percentile(&self, p: f64) -> Option<f64> {
        let mut sorted = self.times.clone();
        sorted.sort_by(f64::total_cmp);
        let rank = p * sorted.len().checked_sub(1)? as f64;
        let lo = sorted[rank.floor() as usize];
        Some(lo + (sorted[rank.ceil() as usize] - lo) * rank.fract())
    }
    fn jitter(&self) -> f64 {
        self.times
            .windows(2)
            .map(|w| (w[0] - w[1]).abs())
            .sum::<f64>()
            / self.times.len().saturating_sub(1).max(1) as f64
    }
}

struct Server {
    ip: Ipv4Addr,
    name: String,
    id: Option<String>,
    samples: Samples,
    cold: Option<f64>,
}

impl Server {
    fn median(&self) -> f64 {
        self.samples.percentile(0.5).unwrap_or(f64::INFINITY)
    }
}

const MAX_PROBES: usize = 8;

// Reuse a small set of workers for every domain. Each probe owns its socket
// and timer. Wait for the batch before advancing to avoid overlapping requests
// to the same resolver and keep the first-round median reproducible.
fn benchmark(
    servers: &mut [Server],
    rounds: usize,
    probe: impl Fn(Ipv4Addr, &str, Duration) -> Result<Option<f64>, String> + Sync,
    mut progress: impl FnMut(usize, usize),
) -> Result<(), String> {
    use std::sync::mpsc;
    if servers.is_empty() {
        return Err("DNS sunucusu bulunamadı.".into());
    }
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        for _ in 0..servers.len().min(MAX_PROBES) {
            let (tx, requests) = mpsc::sync_channel::<(Ipv4Addr, &'static str)>(1);
            let (results, rx) = mpsc::sync_channel(1);
            let probe = &probe;
            std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    while let Ok((ip, name)) = requests.recv() {
                        if results.send(probe(ip, name, TIMEOUT)).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|e| format!("DNS ölçümü başlatılamadı: {e}"))?;
            workers.push((tx, rx));
        }
        let mut active: Vec<usize> = (0..servers.len()).collect();
        for round in 1..=rounds {
            for (index, name) in DOMAINS.iter().enumerate() {
                active.retain(|&i| !servers[i].samples.dead());
                if active.is_empty() {
                    return Ok(());
                }
                progress(round, index);
                for i in (1..active.len()).rev() {
                    active.swap(i, random_id()? as usize % (i + 1));
                }
                for batch in active.chunks(workers.len()) {
                    for (&i, (tx, _)) in batch.iter().zip(&workers) {
                        tx.send((servers[i].ip, name))
                            .map_err(|_| "DNS ölçümü durdu.")?;
                    }
                    for (&i, (_, rx)) in batch.iter().zip(&workers) {
                        servers[i]
                            .samples
                            .add(rx.recv().map_err(|_| "DNS sonucu alınamadı.")??);
                    }
                }
            }
            if round == 1 {
                for s in servers.iter_mut() {
                    s.cold = s.samples.percentile(0.5);
                }
            }
        }
        Ok(())
    })
}

fn candidates(current: &[Ipv4Addr], catalog: &str) -> Result<Vec<Server>, String> {
    let mut servers: Vec<_> = current
        .iter()
        .map(|&ip| Server {
            ip,
            name: format!("Mevcut ({ip})"),
            id: None,
            samples: Samples::default(),
            cold: None,
        })
        .collect();
    let data: serde_json::Value =
        serde_json::from_str(catalog.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    for t in data["tweaks"].as_array().ok_or("Geçersiz ağ kataloğu")? {
        if t["exclusiveGroup"] != "dns" {
            continue;
        }
        let Some(ip) = t["actions"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["type"] == "dnsServers"))
            .and_then(|a| a["ipv4"][0].as_str())
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
        else {
            continue;
        };
        if servers.iter().any(|s| s.ip == ip) {
            continue;
        }
        let title = t["title"].as_str().ok_or("DNS başlığı eksik")?;
        let name = title
            .split_once(':')
            .map_or(title, |(_, n)| n)
            .split(['(', '+'])
            .next()
            .unwrap_or(title)
            .trim();
        servers.push(Server {
            ip,
            name: name.into(),
            id: Some(t["id"].as_str().ok_or("DNS kimliği eksik")?.into()),
            samples: Samples::default(),
            cold: None,
        });
    }
    Ok(servers)
}

fn recommend(sorted: &[Server], intercepted: bool, vpn: bool) -> (String, Option<String>) {
    if intercepted {
        return (
            "TEST-NET adresinden yanıt geldi. DNS ölçümleri karşılaştırılamaz.".into(),
            None,
        );
    }
    if vpn {
        return (
            "VPN bağlı. Tünel DNS seçimini etkileyebileceği için öneri sunulmadı.".into(),
            None,
        );
    }
    let good: Vec<_> = sorted
        .iter()
        .filter(|s| s.samples.sent >= 3 && s.samples.reliable())
        .collect();
    if good.is_empty() {
        return ("Hiçbir DNS sunucusu güvenilir yanıt vermedi.".into(), None);
    }
    let Some(best) = good.iter().find(|s| s.id.is_some()) else {
        return ("Karşılaştırılacak sağlayıcı ölçülemedi.".into(), None);
    };
    if good[good.len() - 1].median() - good[0].median() < 5.0 {
        return ("Sunucular arasındaki fark 5 ms altında.".into(), None);
    }
    if good
        .iter()
        .find(|s| s.id.is_none())
        .is_some_and(|s| s.median() - best.median() < 5.0)
    {
        return (
            "Mevcut DNS'i değiştirmek anlamlı hız kazandırmaz.".into(),
            None,
        );
    }
    (
        format!(
            "Öneri: {} ({:.1} ms), ayar kimliği {}",
            best.name,
            best.median(),
            best.id.as_deref().unwrap_or_default()
        ),
        best.id.clone(),
    )
}

struct Echo(windows_sys::Win32::Foundation::HANDLE);
impl Echo {
    fn send6(&self, ip: Ipv6Addr, timeout: Duration) -> Option<u64> {
        let source = SOCKADDR_IN6 {
            sin6_family: AF_INET6,
            ..Default::default()
        };
        let mut dest = source;
        dest.sin6_addr.u.Byte = ip.octets();
        let data = [0u8; 32];
        let mut reply = [0u64; 32];
        // SAFETY: no event or callback, so all input and aligned reply storage
        // remain alive until the synchronous operation completes.
        unsafe {
            let n = Icmp6SendEcho2(
                self.0,
                ptr::null_mut(),
                None,
                ptr::null(),
                &source,
                &dest,
                data.as_ptr().cast(),
                data.len() as u16,
                ptr::null(),
                reply.as_mut_ptr().cast(),
                size_of_val(&reply) as u32,
                timeout.as_millis() as u32,
            );
            if n == 0 {
                return None;
            }
            let result = reply
                .as_ptr()
                .cast::<ICMPV6_ECHO_REPLY_LH>()
                .read_unaligned();
            let words = result.Address.sin6_addr;
            (result.Status == 0 && Ipv6Addr::from(words.map(u16::from_be)) == ip)
                .then_some(result.RoundTripTime as u64)
        }
    }
    fn open() -> Result<Self, String> {
        let handle = unsafe { IcmpCreateFile() };
        if handle == INVALID_HANDLE_VALUE {
            return Err("ICMP açılamadı.".into());
        }
        Ok(Self(handle))
    }
    fn send(&self, ip: Ipv4Addr, timeout: Duration) -> Option<f64> {
        let data = [0u8; 32];
        let address = u32::from_ne_bytes(ip.octets());
        // SAFETY: synchronous call with aligned reply storage large enough for
        // ICMP_ECHO_REPLY, request data and the additional error payload.
        unsafe {
            let mut buffer = [0u64; 32];
            let count = IcmpSendEcho(
                self.0,
                address,
                data.as_ptr().cast(),
                data.len() as u16,
                ptr::null(),
                buffer.as_mut_ptr().cast(),
                size_of_val(&buffer) as u32,
                timeout.as_millis() as u32,
            );
            if count == 0 {
                return None;
            }
            let reply = &*buffer.as_ptr().cast::<ICMP_ECHO_REPLY>();
            (reply.Status == 0 && reply.Address == address).then_some(reply.RoundTripTime as f64)
        }
    }
}
impl Drop for Echo {
    fn drop(&mut self) {
        unsafe {
            IcmpCloseHandle(self.0);
        }
    }
}

pub(crate) fn latency(ip: IpAddr, count: usize) -> Result<Vec<u64>, String> {
    let handle = match ip {
        IpAddr::V4(_) => Echo::open()?,
        IpAddr::V6(_) => {
            // SAFETY: a successful create returns an owned handle closed by Echo.
            let h = unsafe { Icmp6CreateFile() };
            if h == INVALID_HANDLE_VALUE {
                return Err("IPv6 ICMP açılamadı.".into());
            }
            Echo(h)
        }
    };
    let mut samples = Vec::with_capacity(count);
    let timeout = Duration::from_millis(800);
    for i in 0..count {
        let start = Instant::now();
        let value = match ip {
            IpAddr::V4(ip) => handle.send(ip, timeout).map(|ms| ms as u64),
            IpAddr::V6(ip) => handle.send6(ip, timeout),
        };
        if let Some(ms) = value {
            samples.push(ms)
        }
        if i + 1 < count {
            std::thread::sleep(Duration::from_millis(400).saturating_sub(start.elapsed()));
        }
    }
    Ok(samples)
}

#[test]
#[ignore = "Windows loopback ICMP"]
fn native_loopback() {
    for address in ["127.0.0.1", "::1"] {
        assert_eq!(
            latency(address.parse().unwrap(), 1).unwrap().len(),
            1,
            "{address}"
        );
    }
}
fn ping(ip: Ipv4Addr) -> Result<Samples, String> {
    let mut stats = Samples::default();
    let handle = Echo::open()?;
    for _ in 0..20 {
        stats.add(handle.send(ip, TIMEOUT));
        if stats.dead() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(stats)
}

fn select_gateway(choices: &[Ipv4Addr], local: Ipv4Addr, prefix: u8) -> Option<Ipv4Addr> {
    let &[gw] = choices else {
        return None;
    };
    if !gw.is_private() || gw == local || !(1..=30).contains(&prefix) {
        return None;
    }
    let mask = u32::MAX << (32 - prefix);
    let base = u32::from(local) & mask;
    let ip = u32::from(gw);
    ((ip & mask) == base && ip != base && ip != (base | !mask)).then_some(gw)
}
const INTERNET: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
fn route() -> Result<(Ipv4Addr, String, Option<Ipv4Addr>), String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
    socket.connect((INTERNET, 53)).map_err(|e| e.to_string())?;
    let local = socket.local_addr().map_err(|e| e.to_string())?.ip();
    interfaces()?
        .routes
        .into_iter()
        .find(|r| r.0 == local)
        .ok_or_else(|| "Etkin bağlantı bulunamadı.".into())
}

fn quality_samples(ip: Ipv4Addr) -> Result<Vec<Option<f64>>, String> {
    let handle = Echo::open()?;
    let mut replies = Vec::with_capacity(20);
    for i in 0..20 {
        let start = Instant::now();
        replies.push(handle.send(ip, Duration::from_millis(800)));
        if i < 19 {
            std::thread::sleep(Duration::from_millis(350).saturating_sub(start.elapsed()));
        }
    }
    Ok(replies)
}

fn adjacent_jitter(times: &[Option<f64>]) -> Option<f64> {
    let mut pairs = 0;
    let mut sum = 0.;
    for window in times.windows(2) {
        if let [Some(a), Some(b)] = window {
            pairs += 1;
            sum += (a - b).abs();
        }
    }
    (pairs > 0).then(|| sum / pairs as f64)
}

fn quality_summary(ip: Ipv4Addr, replies: &[Option<f64>]) {
    let s = Samples {
        sent: replies.len(),
        times: replies.iter().copied().flatten().collect(),
    };
    let count = s.times.len();
    println!(
        "{ip} • Yanıt {count}/{} • Kayıp %{:.1} • Jitter {} ms • Medyan {} ms • P95 {} ms",
        s.sent,
        100. * (s.sent - count) as f64 / s.sent as f64,
        ms(adjacent_jitter(replies)),
        ms(s.percentile(0.5)),
        ms(s.percentile(0.95))
    );
}

pub(crate) fn quality() -> Result<(), String> {
    let original = route()?;
    let handle = original
        .2
        .map(|ip| std::thread::spawn(move || quality_samples(ip)));
    let internet = quality_samples(INTERNET);
    let gateway = handle
        .map(|t| t.join().map_err(|_| "Yerel ölçüm kesildi")?)
        .transpose()?;
    let internet = internet?;
    if route()? != original {
        return Err("Ölçüm sırasında ağ değişti. Yeniden ölçün.".into());
    }
    if let (Some(ip), Some(values)) = (original.2, &gateway) {
        quality_summary(ip, values);
    } else {
        println!("Yerel IPv4 ağ geçidi doğrulanamadı. Yerel test atlandı.");
    }
    quality_summary(INTERNET, &internet);
    let message = if internet.iter().all(Option::is_none) {
        "İnternet hedefi yanıt vermedi."
    } else if let Some(g) = gateway.as_ref().filter(|g| g.iter().any(Option::is_some)) {
        if g.contains(&None) {
            "Ağ geçidinde yanıtsız istekler var. Yerel bağlantıyı kontrol edin."
        } else if internet.contains(&None) {
            "Yalnızca internet hedefinde yanıtsız istekler var."
        } else {
            "İki hedef de tüm isteklere yanıt verdi."
        }
    } else {
        "Yerel bağlantı ile internet yolu karşılaştırılamadı."
    };
    println!(
        "{message}\nVPN, farklı yönlendirme yolları ve ICMP sınırlamaları sonuçları etkileyebilir."
    );
    Ok(())
}

fn ms(t: Option<f64>) -> String {
    t.map_or_else(|| "-".into(), |v| format!("{v:.1}"))
}

impl DnsRun {
    fn from_servers(
        servers: &[Server],
        rounds: usize,
        vpn: bool,
        intercepted: bool,
        time: String,
    ) -> Self {
        let mut current = 0;
        let timings = servers
            .iter()
            .map(|s| {
                // System resolver names contain private IP addresses. Never persist those.
                let label = if s.id.is_some() {
                    s.name.clone()
                } else {
                    current += 1;
                    format!("Mevcut DNS {current}")
                };
                Timing {
                    provider: s.id.clone(),
                    label,
                    median: s.samples.percentile(0.5),
                    p90: s.samples.percentile(0.9),
                    p95: s.samples.percentile(0.95),
                    failures: s.samples.sent - s.samples.times.len(),
                    attempts: s.samples.sent,
                }
            })
            .collect();
        Self {
            time,
            rounds,
            domains: DOMAINS.len(),
            gateway_kind: None,
            vpn,
            intercepted,
            timings,
        }
    }
    fn show(&self, previous: Option<&Self>) {
        println!(
            "{} • {} tur{}{}",
            self.time,
            self.rounds,
            if self.vpn { " • VPN" } else { "" },
            if self.intercepted {
                " • DNS sorgularına aracı yanıt verdi"
            } else {
                ""
            }
        );
        for t in &self.timings {
            let result = match t.median {
                Some(m) => format!(
                    "medyan {m:.1} ms • P90 {} ms • P95 {} ms",
                    ms(t.p90),
                    ms(t.p95)
                ),
                None => "yanıt yok".to_string(),
            };
            let delta = previous
                .and_then(|old| self.delta(t, old))
                .map_or_else(String::new, |n| format!(" • önceki ölçüme göre {n:+.1} ms"));
            println!(
                "  {} • {result}{delta} • hata {}/{}",
                t.label, t.failures, t.attempts
            );
        }
    }
}

const MAX_HISTORY: usize = 512 * 1024;
fn history_path() -> Result<PathBuf, String> {
    let dir = crate::storage::local_data()?.join("WinOpt");
    if dir.try_exists().map_err(|e| e.to_string())? && !crate::storage::safe_dir(&dir) {
        return Err("DNS geçmiş klasörü güvenli değil.".into());
    }
    let path = dir.join("dns-history.json");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err("DNS geçmişi normal bir dosya değil.".into());
    }
    Ok(path)
}

fn history() -> Result<Vec<DnsRun>, String> {
    read_history(&history_path()?)
}
fn read_history(path: &std::path::Path) -> Result<Vec<DnsRun>, String> {
    use std::io::Read;
    let f = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut data = Vec::new();
    f.take(MAX_HISTORY as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > MAX_HISTORY {
        return Err("DNS geçmişi çok büyük.".into());
    }
    let rows: Option<Vec<Option<DnsRun>>> =
        serde_json::from_slice(data.strip_prefix(&[239, 187, 191]).unwrap_or(&data))
            .map_err(|e| e.to_string())?;
    Ok(rows
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter(DnsRun::valid)
        .take(20)
        .collect())
}

fn save(run: Option<DnsRun>) -> Result<(), String> {
    save_history_at(&history_path()?, run)
}
fn save_history_at(path: &std::path::Path, run: Option<DnsRun>) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("Geçmiş klasörü yok")?;
    if !dir.try_exists().map_err(|e| e.to_string())? {
        if run.is_none() {
            return Ok(());
        }
        fs::create_dir(dir).map_err(|e| e.to_string())?;
    }
    if !crate::storage::safe_dir(dir) {
        return Err("DNS geçmiş klasörü güvenli değil.".into());
    }
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".dns-history.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| e.to_string())?;
    let Some(run) = run else {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    };
    let mut rows = read_history(path)?;
    rows.insert(0, run);
    rows.truncate(20);
    let data = serde_json::to_vec(&rows).map_err(|e| e.to_string())?;
    if data.len() > MAX_HISTORY {
        return Err("DNS geçmişi çok büyük.".into());
    }
    let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), random_id()?));
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|e| e.to_string())
}

pub fn run(args: &[String]) -> Result<(), String> {
    if let [cmd, path] = args {
        if cmd == "--clear-history" && path == "--yes" {
            save(None)?;
            println!("DNS ölçüm geçmişi temizlendi.");
            return Ok(());
        }
        if cmd == "--export" && !path.starts_with("--") {
            let rows = history()?;
            let out = fs::File::create_new(path).map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(&out, &rows).map_err(|e| e.to_string())?;
            out.sync_all().map_err(|e| e.to_string())?;
            println!("{} DNS ölçümü kaydedildi • {path}", rows.len());
            return Ok(());
        }
    }
    if matches!(args,[h,j] if h=="--history" && j=="--json") {
        return serde_json::to_writer(std::io::stdout().lock(), &history()?)
            .map_err(|e| e.to_string());
    }
    if args.len() == 1 && args[0] == "--history" {
        let rows = history()?;
        if rows.is_empty() {
            println!("DNS geçmişi boş.");
        }
        for (i, r) in rows.iter().enumerate() {
            r.show(rows.get(i + 1));
        }
        return Ok(());
    }
    if args.len() == 1 && args[0] == "--quality" {
        return quality();
    }
    let mut json = false;
    let mut save_history = false;
    let mut args = args.iter();
    let mut rounds = 3;
    let mut no_ping = false;
    let mut catalog = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--rounds" => {
                rounds = args
                    .next()
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=10).contains(n))
                    .ok_or("--rounds 1-10 arası olmalı")?
            }
            "--no-ping" => no_ping = true,
            "--save" => save_history = true,
            "--json" if !json => json = true,
            "--catalog-dir" => {
                let dir = args.next().ok_or("Katalog klasörü eksik")?;
                catalog = Some(
                    std::fs::read_to_string(std::path::Path::new(dir).join("ag.json"))
                        .map_err(|e| e.to_string())?,
                );
            }
            _ => return Err(format!("Geçersiz bench seçeneği: {arg}")),
        }
    }
    let started = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let adapters = interfaces()?;
    let mut servers = candidates(&adapters.dns, catalog.as_deref().unwrap_or(CATALOG))?;
    if servers.is_empty() {
        return Err("DNS sunucusu bulunamadı.".into());
    }
    let steps = rounds * DOMAINS.len()
        + if no_ping {
            0
        } else {
            2 + usize::from(adapters.gateway.is_some())
        };
    let progress = json && std::env::var_os("WINOPT_DNS_PROGRESS").is_some();
    let advance = |step: usize| {
        if progress {
            eprintln!("WINOPT_STEP {step} {steps}");
        }
    };
    if !json {
        for name in &adapters.vpn {
            println!("Aktif VPN/tünel: {name}");
        }
        println!(
            "DNS hız testi: {} sunucu × {} alan adı × {rounds} tur (UDP)",
            servers.len(),
            DOMAINS.len()
        );
    }
    let intercepted = query(
        Ipv4Addr::new(192, 0, 2, 53),
        "example.com",
        Duration::from_secs(1),
    )?
    .is_some();
    benchmark(&mut servers, rounds, query, |round, index| {
        if !json && index == 0 {
            println!("DNS turu {round}/{rounds}");
        }
        advance((round - 1) * DOMAINS.len() + index);
    })?;
    servers.sort_by(|a, b| a.median().total_cmp(&b.median()));
    let (message, suggestion) = recommend(&servers, intercepted, !adapters.vpn.is_empty());
    let mut pings = Vec::new();
    if !json {
        println!(
            "{:<26} {:<16}  Medyan    İlk tur     P90     P95  En kötü   Hata (ms)",
            "Sunucu", "IP"
        );
        for s in &servers {
            let t = &s.samples;
            println!(
                "{:<26} {:<16} {:>7} {:>10} {:>7} {:>7} {:>8} {:>3}/{}{}",
                s.name,
                s.ip,
                ms(t.percentile(0.5)),
                ms(s.cold),
                ms(t.percentile(0.9)),
                ms(t.percentile(0.95)),
                ms(t.percentile(1.0)),
                t.sent - t.times.len(),
                t.sent,
                if t.dead() { " • Yanıt yok" } else { "" }
            );
        }
        println!("{message}");
    }
    if !no_ping {
        if !json {
            println!(
                "{:<16} {:>7} {:>7} {:>7} {:>7} {:>7}",
                "Ping (ms)", "Ort", "Min", "Max", "Jitter", "Kayıp"
            );
        }
        for (index, ip) in adapters
            .gateway
            .into_iter()
            .chain([Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)])
            .enumerate()
        {
            advance(rounds * DOMAINS.len() + index);
            let t = ping(ip)?;
            if json {
                pings.push(Ping {
                    target: ip.to_string(),
                    sent: t.sent,
                    received: t.times.len(),
                    mean: (!t.times.is_empty())
                        .then(|| t.times.iter().sum::<f64>() / t.times.len() as f64),
                    min: t.percentile(0.),
                    max: t.percentile(1.),
                    jitter: (t.times.len() > 1).then(|| t.jitter()),
                });
                continue;
            }
            if t.dead() {
                println!("{ip:<16} Yanıt yok ({} paket)", t.sent);
                continue;
            }
            println!(
                "{ip:<16} {:>7.1} {:>7} {:>7} {:>7.1} {:>6.0}%",
                t.times.iter().sum::<f64>() / t.times.len() as f64,
                ms(t.percentile(0.0)),
                ms(t.percentile(1.0)),
                t.jitter(),
                (t.sent - t.times.len()) as f64 * 100.0 / t.sent as f64
            );
        }
    }
    let mut run = DnsRun::from_servers(
        &servers,
        rounds,
        !adapters.vpn.is_empty(),
        intercepted,
        started,
    );
    run.gateway_kind = adapters.gateway_kind.map(str::to_owned);
    if json {
        let save_error = if save_history {
            save(Some(run.clone())).err()
        } else {
            None
        };
        let details = servers
            .iter()
            .map(|s| Detail {
                ip: s.ip.to_string(),
                cold: s.cold,
                worst: s.samples.percentile(1.),
            })
            .collect();
        let result = Report {
            run,
            vpn_adapters: adapters.vpn,
            details,
            pings,
            message,
            suggestion,
            save_error,
        };
        serde_json::to_writer(std::io::stdout().lock(), &result).map_err(|e| e.to_string())?;
    } else if save_history {
        save(Some(run))?;
        println!("DNS ölçümü geçmişe kaydedildi.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_rounds_keep_results_attached_and_stop_silent_servers() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let ips: Vec<_> = (1..=12).map(|n| Ipv4Addr::new(127, 0, 0, n)).collect();
        let mut servers = candidates(&ips, r#"{"tweaks":[]}"#).unwrap();
        let calls: [AtomicUsize; 12] = std::array::from_fn(|_| AtomicUsize::new(0));
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let mut updates = Vec::new();
        benchmark(
            &mut servers,
            2,
            |ip, name, timeout| {
                assert_eq!(timeout, TIMEOUT);
                let id = usize::from(ip.octets()[3]) - 1;
                let n = calls[id].fetch_add(1, SeqCst);
                assert_eq!(name, DOMAINS[n % DOMAINS.len()]);
                peak.fetch_max(active.fetch_add(1, SeqCst) + 1, SeqCst);
                if n == 0 {
                    std::thread::sleep(Duration::from_millis(30));
                }
                active.fetch_sub(1, SeqCst);
                Ok((id != 0).then_some((id + n / DOMAINS.len() * 10) as f64))
            },
            |r, d| updates.push((r, d)),
        )
        .unwrap();
        assert!((2..=MAX_PROBES).contains(&peak.load(SeqCst)));
        assert_eq!(updates.len(), DOMAINS.len() * 2);
        assert_eq!(servers[0].samples.sent, DEAD_AFTER);
        assert!(servers[0].cold.is_none());
        for (i, s) in servers.iter().enumerate().skip(1) {
            assert_eq!(s.samples.sent, DOMAINS.len() * 2);
            assert_eq!(s.cold, Some(i as f64));
            assert_eq!(s.median(), i as f64 + 5.);
        }
    }

    #[test]
    fn silent_group_finishes_early_and_probe_errors_abort() {
        let mut servers = candidates(&[], CATALOG).unwrap();
        let mut steps = 0;
        benchmark(&mut servers, 10, |_, _, _| Ok(None), |_, _| steps += 1).unwrap();
        assert_eq!(steps, DEAD_AFTER);
        assert!(
            servers
                .iter()
                .all(|s| s.samples.dead() && s.samples.sent == DEAD_AFTER)
        );
        let mut servers = candidates(&[], CATALOG).unwrap();
        assert_eq!(
            benchmark(&mut servers, 1, |_, _, _| Err("probe".into()), |_, _| {}).unwrap_err(),
            "probe"
        );
    }

    #[test]
    fn loopback_dns_ignores_unrelated_datagrams_and_times_out() {
        let host = Ipv4Addr::LOCALHOST;
        let socket = UdpSocket::bind((host, 0)).unwrap();
        let server = (host, socket.local_addr().unwrap().port());
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut buf = [0; 512];
                let (size, peer) = socket.recv_from(&mut buf).unwrap();
                let reply = &mut buf[..size];
                reply[2] = 0x81;
                reply[3] = 0x83; // NXDOMAIN
                reply[0] ^= 1;
                socket.send_to(reply, peer).unwrap();
                reply[0] ^= 1;
                socket.send_to(reply, peer).unwrap();
            });
            assert!(
                query_at(server, "example.test", Duration::from_secs(2))
                    .unwrap()
                    .is_some()
            );
        });
        // Keep the local port open without answering the second request.
        assert_eq!(
            query_at(server, "example.test", Duration::from_millis(50)).unwrap(),
            None
        );
    }

    #[test]
    fn only_unique_local_private_gateways_are_probed() {
        let local = Ipv4Addr::new(192, 168, 0, 4);
        let gw = Ipv4Addr::new(192, 168, 0, 1);
        assert_eq!(select_gateway(&[gw], local, 24), Some(gw));
        for bad in [
            local,
            INTERNET,
            Ipv4Addr::new(192, 168, 0, 255),
            Ipv4Addr::new(192, 168, 0, 0),
            Ipv4Addr::new(192, 168, 1, 1),
        ] {
            assert_eq!(select_gateway(&[bad], local, 24), None);
        }
        assert_eq!(select_gateway(&[gw, local], local, 24), None);
        assert_eq!(select_gateway(&[gw], local, 32), None);
    }

    #[test]
    fn missing_replies_break_jitter_pairs() {
        assert_eq!(adjacent_jitter(&[Some(2.), None, Some(20.)]), None);
        assert_eq!(
            adjacent_jitter(&[Some(2.), None, Some(20.), Some(23.)]),
            Some(3.)
        );
    }

    #[test]
    fn loopback_silent_resolvers_share_waits() {
        let host = Ipv4Addr::LOCALHOST;
        let socket = UdpSocket::bind((host, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let ips: Vec<_> = (1..=8).map(|n| Ipv4Addr::new(127, 0, 0, n)).collect();
        let mut servers = candidates(&ips, r#"{"tweaks":[]}"#).unwrap();
        let timeout = Duration::from_millis(75);
        let start = Instant::now();
        benchmark(
            &mut servers,
            3,
            |_, name, _| query_at((host, port), name, timeout),
            |_, _| {},
        )
        .unwrap();
        let elapsed = start.elapsed();
        assert!(
            servers
                .iter()
                .all(|s| s.samples.sent == DEAD_AFTER && s.samples.dead())
        );
        println!(
            "Eight silent loopback targets: {elapsed:?}, sequential timeout budget: {:?}",
            timeout * (servers.len() * DEAD_AFTER) as u32
        );
    }
    #[test]
    fn history_round_trip_is_bounded_and_invalid_json_is_preserved() {
        let dir = std::env::temp_dir().join(format!(
            "winopt-dns-{}-{}",
            std::process::id(),
            random_id().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("dns-history.json");
        let legacy = r#"{"Time":"2026-01-01T12:00:00.1234567+03:00","Rounds":3,"Domains":10,"Vpn":false,"Intercepted":false,"Timings":[{"Provider":"dns.cloudflare","Label":"Cloudflare","Median":12.0,"P90":14.0,"Failures":0,"Attempts":30}]}"#;
        fs::write(&path, format!("\u{feff}[null,{}]", [legacy; 21].join(","))).unwrap();
        let mut rows = read_history(&path).unwrap();
        assert_eq!(rows.len(), 20);
        let mut item = rows.remove(0);
        item.timings[0].median = Some(8.);
        save_history_at(&path, Some(item.clone())).unwrap();
        let rows = read_history(&path).unwrap();
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[0].delta(&rows[0].timings[0], &rows[1]), Some(-4.));
        fs::write(&path, "bad json").unwrap();
        assert!(save_history_at(&path, Some(item)).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "bad json");
        save_history_at(&path, None).unwrap();
        assert!(!path.exists());
        save_history_at(&path, None).unwrap();
        assert!(read_history(&path).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn history_hides_private_resolvers_and_compares_like_for_like() {
        let mut servers = candidates(&[Ipv4Addr::new(192, 168, 0, 1)], CATALOG).unwrap();
        for s in &mut servers {
            s.samples.add(Some(12.));
        }
        let stamp = "2026-01-01T12:00:00+00:00";
        let run = DnsRun::from_servers(&servers, 3, false, false, stamp.into());
        let serialized = serde_json::to_string(&run).unwrap();
        assert!(!serialized.contains("192.168.0.1"));
        assert_eq!(run.timings[0].p95, Some(12.));
        let mut wifi = run.clone();
        wifi.gateway_kind = Some("Wi-Fi".into());
        assert_eq!(wifi.delta(&wifi.timings[1], &run), None);
        let mut old: DnsRun = serde_json::from_str(&serialized).unwrap();
        assert!(old.valid());
        assert_eq!(run.delta(&run.timings[0], &old), None);
        old.timings[1].median = Some(14.);
        assert_eq!(run.delta(&run.timings[1], &old), Some(-2.));
        old.vpn = true;
        assert_eq!(run.delta(&run.timings[1], &old), None);
        old.vpn = false;
        old.rounds = 1;
        assert_eq!(run.delta(&run.timings[1], &old), None);
    }
    #[test]
    fn query_and_response_validation() {
        let q = packet(0xcafe, "a.com.").unwrap();
        assert_eq!(&q[12..], b"\x01a\x03com\x00\x00\x01\x00\x01");
        assert!(packet(0, "a..com").is_none());
        assert!(packet(0, &"x".repeat(64)).is_none());
        assert_eq!(valid_reply(&q, &q), None);
        let mut r = q.clone();
        r[2] |= 128;
        for i in 0..r.len() {
            assert_eq!(valid_reply(&q, &r[..i]), None);
        }
        assert_eq!(valid_reply(&q, &r), Some(true));
        r[3] = 3;
        assert_eq!(valid_reply(&q, &r), Some(true));
        r[3] = 2;
        assert_eq!(valid_reply(&q, &r), Some(false));
        r[13] = b'b';
        assert_eq!(valid_reply(&q, &r), None);
        r[13] = b'a';
        r[0] ^= 1;
        assert_eq!(valid_reply(&q, &r), None);
    }

    #[test]
    fn early_stop_and_loss_threshold() {
        let mut t = Samples::default();
        for _ in 0..2 {
            t.add(None);
            assert!(!t.dead());
        }
        t.add(None);
        assert!(t.dead());
        let mut t = Samples::default();
        for _ in 0..9 {
            t.add(Some(4.0));
        }
        t.add(None);
        assert!(!t.reliable());
        t.add(Some(4.0));
        assert!(t.reliable());
        for _ in 0..3 {
            t.add(None);
        }
        assert!(!t.dead());
    }

    #[test]
    fn timing_statistics() {
        let mut t = Samples::default();
        assert_eq!(t.percentile(0.5), None);
        for v in [10., 30., 20., 40.] {
            t.add(Some(v));
        }
        assert_eq!(t.percentile(0.5), Some(25.));
        assert_eq!(t.percentile(0.9), Some(37.));
        assert_eq!(t.jitter(), 50. / 3.);
    }

    #[test]
    fn recommendations_skip_current_duplicates_and_vpn() {
        let current = Ipv4Addr::new(1, 1, 1, 1);
        let mut list = candidates(&[current], CATALOG).unwrap();
        assert_eq!(list.iter().filter(|s| s.ip == current).count(), 1);
        assert!(list[0].id.is_none());
        list[0].samples.add(Some(22.));
        list[1].samples.add(Some(10.));
        assert!(recommend(&list, false, false).1.is_none());
        for _ in 0..2 {
            list[0].samples.add(Some(22.));
            list[1].samples.add(Some(10.));
        }
        list.sort_by(|a, b| a.median().total_cmp(&b.median()));
        assert!(recommend(&list, false, false).1.is_some());
        assert!(recommend(&list, true, false).1.is_none());
        assert!(recommend(&list, false, true).1.is_none());
    }

    #[test]
    fn invalid_arguments_never_start_benchmark() {
        for n in ["0", "11", "xyz"] {
            assert!(run(&["--rounds".into(), n.into()]).is_err());
        }
    }
}
