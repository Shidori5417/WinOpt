//! Shared desktop and CLI network configuration format.
use super::{addresses::Config, text};
use serde::Serialize;
use windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2;
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Snapshot<'a> {
    name: String,
    model: String,
    #[serde(rename = "Type")]
    kind: String,
    connected: bool,
    link_mbps: u64,
    pub(crate) addresses: &'a [String],
    pub(crate) gateways: &'a [String],
    pub(crate) dns: &'a [String],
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
pub(crate) fn snapshot<'a>(r: &MIB_IF_ROW2, config: &'a Config) -> Option<Snapshot<'a>> {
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

#[cfg(test)]
mod tests {
    use super::*;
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
