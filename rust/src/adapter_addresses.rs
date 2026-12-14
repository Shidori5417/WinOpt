//! Own all adapter strings before releasing the variable length IP Helper buffer.
use super::Result;
use std::{
    collections::HashMap,
    net::{Ipv4Addr, Ipv6Addr},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA},
    NetworkManagement::IpHelper::*,
    Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
    },
};

#[derive(Default, Debug)]
pub(crate) struct Addresses {
    pub(crate) addresses: Vec<String>,
    pub(crate) gateways: Vec<String>,
    pub(crate) dns: Vec<String>,
}

pub(crate) fn scoped(ip: Ipv6Addr, scope: u32) -> String {
    if scope == 0 {
        ip.to_string()
    } else {
        format!("{ip}%{scope}")
    }
}
// SAFETY: address must point to a valid socket address in a live API buffer.
unsafe fn address(a: SOCKET_ADDRESS) -> Option<String> {
    let p = a.lpSockaddr;
    let len = usize::try_from(a.iSockaddrLength).ok()?;
    if p.is_null() || len < size_of::<u16>() {
        return None;
    }
    unsafe {
        match p.cast::<u16>().read_unaligned() {
            AF_INET if len >= size_of::<SOCKADDR_IN>() => {
                let s = p.cast::<SOCKADDR_IN>().read_unaligned();
                Some(Ipv4Addr::from(s.sin_addr.S_un.S_addr.to_ne_bytes()).to_string())
            }
            AF_INET6 if len >= size_of::<SOCKADDR_IN6>() => {
                let s = p.cast::<SOCKADDR_IN6>().read_unaligned();
                Some(scoped(
                    Ipv6Addr::from(s.sin6_addr.u.Byte),
                    s.Anonymous.sin6_scope_id,
                ))
            }
            _ => None,
        }
    }
}
pub(crate) type Config = HashMap<u64, Addresses>;
pub(crate) fn adapters() -> Result<Config> {
    let mut bytes = 15_000;
    for _ in 0..4 {
        if bytes > 64 * 1024 * 1024 {
            return Err("Ağ yapılandırması çok büyük.".into());
        }
        let mut data = vec![0u64; (bytes as usize).div_ceil(8)];
        let mut cursor = data.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: aligned storage is retained throughout all linked-list traversals.
        unsafe {
            match GetAdaptersAddresses(
                AF_UNSPEC.into(),
                GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST,
                ptr::null(),
                cursor,
                &mut bytes,
            ) {
                ERROR_BUFFER_OVERFLOW => continue,
                ERROR_NO_DATA => return Ok(Config::new()),
                0 => (),
                status => return Err(format!("Bağdaştırıcı adresleri okunamadı ({status}).")),
            }
            let mut result = Config::new();
            while let Some(a) = cursor.as_ref() {
                cursor = a.Next;
                let mut cfg = Addresses::default();
                let mut ip = a.FirstUnicastAddress;
                while let Some(u) = ip.as_ref() {
                    if let Some(s) = address(u.Address) {
                        cfg.addresses.push(format!("{s}/{}", u.OnLinkPrefixLength));
                    }
                    ip = u.Next;
                }
                let mut gw = a.FirstGatewayAddress;
                while let Some(g) = gw.as_ref() {
                    if let Some(s) = address(g.Address) {
                        cfg.gateways.push(s);
                    }
                    gw = g.Next;
                }
                let mut dns = a.FirstDnsServerAddress;
                while let Some(d) = dns.as_ref() {
                    if let Some(s) = address(d.Address) {
                        cfg.dns.push(s);
                    }
                    dns = d.Next;
                }
                result.insert(a.Luid.Value, cfg);
            }
            return Ok(result);
        }
    }
    Err("Ağ yapılandırması değişiyor. Tekrar deneyin.".into())
}
