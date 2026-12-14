//! Convert network configuration to the legacy JSON layout and list established TCP sessions.
use super::interfaces_api::{
    Result,
    addresses::{Config, scoped},
    text,
};
use serde::Serialize;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_DATA, ERROR_NOT_SUPPORTED},
    NetworkManagement::IpHelper::*,
    Networking::WinSock::{AF_INET, AF_INET6},
};
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Snapshot<'a> {
    name: String,
    model: String,
    #[serde(rename = "Type")]
    kind: String,
    connected: bool,
    link_mbps: u64,
    addresses: &'a [String],
    gateways: &'a [String],
    dns: &'a [String],
}

impl std::fmt::Display for Snapshot<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let list = |items: &[String]| {
            if items.is_empty() {
                "Yok".into()
            } else {
                items.join(", ")
            }
        };
        write!(
            f,
            "{} • {}\n{} • {} Mbit/sn\nIP   {}\nAğ geçidi   {}\nDNS   {}",
            self.name,
            self.model,
            self.kind,
            self.link_mbps,
            list(self.addresses),
            list(self.gateways),
            list(self.dns)
        )
    }
}
pub(super) fn snapshot<'a>(r: &MIB_IF_ROW2, config: &'a Config) -> Option<Snapshot<'a>> {
    // SAFETY: the full u64 view of NET_LUID is always initialized.
    let c = config.get(&unsafe { r.InterfaceLuid.Value })?;
    Some(Snapshot {
        name: text(&r.Alias),
        model: text(&r.Description),
        kind: legacy_type(r.Type),
        connected: r.OperStatus == 1,
        link_mbps: if r.ReceiveLinkSpeed == u64::MAX {
            0
        } else {
            r.ReceiveLinkSpeed / 1_000_000
        },
        addresses: &c.addresses,
        gateways: &c.gateways,
        dns: &c.dns,
    })
}
// NetworkInterfaceType.ToString() preserves the numeric value for unnamed Windows types.
fn legacy_type(id: u32) -> String {
    match id {
        1 => "Unknown",
        6 => "Ethernet",
        9 => "TokenRing",
        15 => "Fddi",
        20 => "BasicIsdn",
        21 => "PrimaryIsdn",
        23 => "Ppp",
        24 => "Loopback",
        26 => "Ethernet3Megabit",
        28 => "Slip",
        37 => "Atm",
        48 => "GenericModem",
        62 => "FastEthernetT",
        63 => "Isdn",
        69 => "FastEthernetFx",
        71 => "Wireless80211",
        94 => "AsymmetricDsl",
        95 => "RateAdaptDsl",
        96 => "SymmetricDsl",
        97 => "VeryHighSpeedDsl",
        114 => "IPOverAtm",
        117 => "GigabitEthernet",
        131 => "Tunnel",
        143 => "MultiRateSymmetricDsl",
        144 => "HighPerformanceSerialBus",
        237 => "Wman",
        243 => "Wwanpp",
        244 => "Wwanpp2",
        _ => return id.to_string(),
    }
    .into()
}
impl Snapshot<'_> {
    pub(super) fn print(&self) {
        for (label, items) in [
            ("IP", self.addresses),
            ("Ağ geçidi", self.gateways),
            ("DNS", self.dns),
        ] {
            if !items.is_empty() {
                println!("    {label}   {}", items.join(", "));
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Connection {
    pid: u32,
    local: u16,
    remote: String,
    port: u16,
}
fn port(n: u32) -> u16 {
    u16::from_be(n as u16)
}
fn decode(data: &[u32], v6: bool) -> Result<Vec<Connection>> {
    let (&count, rows) = data.split_first().ok_or("TCP tablosu eksik.")?;
    let n = count as usize;
    let mut output = Vec::new();
    if v6 {
        if n > size_of_val(rows) / size_of::<MIB_TCP6ROW_OWNER_PID>() {
            return Err("IPv6 TCP satırları eksik.".into());
        }
        // SAFETY: both owner PID records are 4-byte aligned structures of integers.
        // The table begins after a DWORD count and its extent was checked above.
        for r in
            unsafe { std::slice::from_raw_parts(rows.as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>(), n) }
        {
            if r.dwState == MIB_TCP_STATE_ESTAB as u32 {
                output.push(Connection {
                    pid: r.dwOwningPid,
                    local: port(r.dwLocalPort),
                    remote: scoped(
                        Ipv6Addr::from(r.ucRemoteAddr),
                        u32::from_be(r.dwRemoteScopeId),
                    ),
                    port: port(r.dwRemotePort),
                });
            }
        }
    } else {
        if n > size_of_val(rows) / size_of::<MIB_TCPROW_OWNER_PID>() {
            return Err("IPv4 TCP satırları eksik.".into());
        }
        // SAFETY: same DWORD layout and length check as the IPv6 table.
        for r in
            unsafe { std::slice::from_raw_parts(rows.as_ptr().cast::<MIB_TCPROW_OWNER_PID>(), n) }
        {
            if r.dwState == MIB_TCP_STATE_ESTAB as u32 {
                output.push(Connection {
                    pid: r.dwOwningPid,
                    local: port(r.dwLocalPort),
                    remote: Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()).to_string(),
                    port: port(r.dwRemotePort),
                });
            }
        }
    }
    Ok(output)
}
fn connections(family: u16) -> Result<Vec<Connection>> {
    let mut bytes = 16_384u32;
    for _ in 0..5 {
        if !(4..=64 * 1024 * 1024).contains(&bytes) {
            return Err("TCP tablosunun boyutu geçersiz.".into());
        }
        let mut data = vec![0u32; (bytes as usize).div_ceil(4)];
        // SAFETY: buffer has DWORD alignment and at least bytes bytes of writable capacity.
        let status = unsafe {
            GetExtendedTcpTable(
                data.as_mut_ptr().cast(),
                &mut bytes,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        match status {
            ERROR_INSUFFICIENT_BUFFER => continue,
            ERROR_NO_DATA | ERROR_NOT_SUPPORTED => return Ok(vec![]),
            0 => return decode(&data, family == AF_INET6),
            _ => return Err(format!("TCP bağlantıları okunamadı ({status}).")),
        }
    }
    Err("TCP bağlantıları değişiyor. Tekrar deneyin.".into())
}
pub(super) fn print_connections() -> Result {
    let mut rows = connections(AF_INET)?;
    rows.extend(connections(AF_INET6)?);
    rows.sort_unstable();
    println!(
        "\nEtkin TCP bağlantıları ({})\nPID     • Yerel port • Uzak adres • Uzak port",
        rows.len()
    );
    for r in rows {
        println!("{:<7} • {:>10} • {} • {}", r.pid, r.local, r.remote, r.port);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_tables() {
        for v6 in [true, false] {
            assert!(decode(&[], v6).is_err());
            assert!(decode(&[u32::MAX], v6).is_err());
            assert!(decode(&[0], v6).unwrap().is_empty());
        }
    }
    #[test]
    fn ipv4_port_and_state() {
        let mut table = [
            1,
            5,
            0,
            12345u16.to_be() as u32,
            u32::from_ne_bytes([192, 0, 2, 42]),
            443u16.to_be() as u32,
            123,
        ];
        assert_eq!(
            decode(&table, false).unwrap(),
            [Connection {
                pid: 123,
                local: 12345,
                remote: "192.0.2.42".into(),
                port: 443
            }]
        );
        table[1] = 2;
        assert!(decode(&table, false).unwrap().is_empty());
    }
    #[test]
    fn ipv6_scope_and_owner() {
        let mut table = [0u32; 16];
        table[0] = 1;
        table[6] = 80u16.to_be() as u32;
        table[7] = u32::from_ne_bytes([0xfe, 0x80, 0, 0]);
        table[10] = u32::from_ne_bytes([0, 0, 0, 1]);
        table[11] = 4u32.to_be();
        table[12] = 53u16.to_be() as u32;
        table[13] = 5;
        table[14] = 42;
        assert_eq!(
            decode(&table, true).unwrap(),
            [Connection {
                pid: 42,
                local: 80,
                remote: "fe80::1%4".into(),
                port: 53
            }]
        );
    }
    #[test]
    fn legacy_adapter_types_preserve_unnamed_virtual_interfaces() {
        assert_eq!(legacy_type(53), "53");
        assert_eq!(legacy_type(144), "HighPerformanceSerialBus");
        assert_eq!(legacy_type(1), "Unknown");
        assert_eq!(legacy_type(6543), "6543");
    }
    #[test]
    fn legacy_snapshot_arrays() {
        let row = MIB_IF_ROW2 {
            Type: 71,
            OperStatus: 1,
            ReceiveLinkSpeed: 866_000_000,
            ..Default::default()
        };
        let cfg = Config::from([(0, Default::default())]);
        let s = serde_json::to_value(snapshot(&row, &cfg).unwrap()).unwrap();
        assert_eq!(
            s,
            serde_json::json!({"Name":"","Model":"","Type":"Wireless80211","Connected":true,"LinkMbps":866,"Addresses":[],"Gateways":[],"Dns":[]})
        );
    }
}
