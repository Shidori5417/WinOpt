#[path = "adapter_snapshot.rs"]
pub(crate) mod adapter_snapshot;
#[path = "adapter_addresses.rs"]
pub(crate) mod addresses;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetBestInterface, GetIfTable2, MIB_IF_ROW2, MIB_IF_TYPE_LOOPBACK,
};
pub(crate) type Result<T = ()> = std::result::Result<T, String>;

pub(crate) fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|n| *n == 0).unwrap_or(buf.len())])
}
pub(crate) fn interfaces() -> Result<Vec<MIB_IF_ROW2>> {
    let mut table = std::ptr::null_mut();
    // SAFETY: GetIfTable2 returns a variable-length MIB_IF_TABLE2. Copy the
    // advertised rows before releasing the OS allocation.
    unsafe {
        let code = GetIfTable2(&mut table);
        if code != 0 || table.is_null() {
            return Err(format!("Bağdaştırıcılar okunamadı ({code})."));
        }
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let result = rows
            .iter()
            .filter(|r| r.Type != MIB_IF_TYPE_LOOPBACK)
            .copied()
            .collect();
        FreeMibTable(table.cast());
        Ok(result)
    }
}
pub(crate) fn choose(rows: &[MIB_IF_ROW2], name: Option<&str>, route: bool) -> Result<MIB_IF_ROW2> {
    let mut best = 0;
    // SAFETY: index points to an initialized u32. Querying the route sends no data.
    let routed = unsafe { GetBestInterface(u32::from_ne_bytes([1; 4]), &mut best) == 0 };
    if let Some(id) = name {
        return rows
            .iter()
            .find(|r| text(&r.Alias).eq_ignore_ascii_case(id))
            .copied()
            .ok_or_else(|| format!("Bağdaştırıcı bulunamadı • {id}"));
    }
    if routed
        && let Some(row) = rows
            .iter()
            .find(|r| r.InterfaceIndex == best && r.OperStatus == 1)
    {
        return Ok(*row);
    }
    if route {
        return Err("1.1.1.1 için etkin rota yok.".into());
    }
    rows.iter()
        .find(|r| r.OperStatus == 1)
        .copied()
        .ok_or_else(|| "Bağlı ağ bağdaştırıcısı bulunamadı.".into())
}

pub(crate) fn rate(a: &MIB_IF_ROW2, b: &MIB_IF_ROW2, elapsed: f64) -> Option<(f64, f64)> {
    // SAFETY: NET_LUID_LH.Value is the full-width integer view of the union.
    if !elapsed.is_finite()
        || elapsed <= 0.
        || a.OperStatus != 1
        || b.OperStatus != 1
        || unsafe { a.InterfaceLuid.Value != b.InterfaceLuid.Value }
    {
        return None;
    }
    let factor = 8e-6 / elapsed;
    Some((
        b.InOctets.checked_sub(a.InOctets)? as f64 * factor,
        b.OutOctets.checked_sub(a.OutOctets)? as f64 * factor,
    ))
}
