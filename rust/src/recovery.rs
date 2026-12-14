//! Restore points for explicit recovery commands and the pre-apply checkpoint.
use crate::wmi::Session;
use serde_json::Value;
use windows_sys::Win32::System::Restore::*;
type Result<T = ()> = std::result::Result<T, String>;

// Enable is deliberately separate from checkpoint creation. Passing the system
// drive can also enable monitoring on other volumes, so it needs its own consent.
pub fn enable() -> Result {
    use windows::{
        Win32::System::{Variant::VARIANT, Wmi::WBEM_GENERIC_FLAG_TYPE},
        core::{BSTR, w},
    };
    // SAFETY: current token only.
    if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } == 0 {
        return Err("Sistem koruması için yönetici izni gerekir.".into());
    }
    let session = Session::open(r"ROOT\DEFAULT")?;
    let class = BSTR::from("SystemRestore");
    let method = BSTR::from("Enable");
    let flags = WBEM_GENERIC_FLAG_TYPE(0);
    let mut object = None;
    let mut input = None;
    let mut output = None;
    let mut result = VARIANT::default();
    // SAFETY: synchronous COM calls in the Session apartment. The service,
    // signatures, variants and all out-parameters live through their calls.
    unsafe {
        session
            .service
            .GetObject(&class, flags, None, Some(&mut object), None)
            .map_err(|e| e.to_string())?;
        object
            .ok_or("SystemRestore sınıfı bulunamadı.")?
            .GetMethod(w!("Enable"), 0, &mut input, std::ptr::null_mut())
            .map_err(|e| e.to_string())?;
        let params = input
            .ok_or("Enable imzası okunamadı.")?
            .SpawnInstance(0)
            .map_err(|e| e.to_string())?;
        let drive = VARIANT::from(BSTR::from(""));
        params
            .Put(w!("Drive"), 0, &drive, 0)
            .map_err(|e| e.to_string())?;
        session
            .service
            .ExecMethod(
                &class,
                &method,
                flags,
                None,
                &params,
                Some(&mut output),
                None,
            )
            .map_err(|e| e.to_string())?;
        output
            .ok_or("Windows sonuç döndürmedi.")?
            .Get(w!("ReturnValue"), 0, &mut result, None, None)
            .map_err(|e| e.to_string())?;
    }
    let code = i32::try_from(&result).map_err(|e| e.to_string())? as u32;
    if code != 0 {
        return Err(format!("Sistem koruması başlatılamadı • 0x{code:08X}"));
    }
    println!(
        "Windows sistem korumasını açma isteğini kabul etti. Hazır olduğunda yeni bir nokta oluşturabilirsiniz."
    );
    Ok(())
}

fn points() -> Result<Vec<Value>> {
    let mut rows = Session::open(r"ROOT\DEFAULT")?.rows(
        "SystemRestore",
        &["SequenceNumber", "Description", "CreationTime"],
        "",
    )?;
    rows.sort_by_cached_key(|r| std::cmp::Reverse(r["SequenceNumber"].as_u64()));
    Ok(rows)
}
fn print_point(row: &Value) {
    let description = row["Description"]
        .as_str()
        .unwrap_or_default()
        .replace(['\n', '\r'], " ");
    let time = row["CreationTime"]
        .as_str()
        .and_then(|s| s.get(..14))
        .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y%m%d%H%M%S").ok())
        .map(|d| d.format("%d.%m.%Y %H:%M:%S").to_string())
        .unwrap_or_else(|| "Bilinmiyor".into());
    println!("{} • {description} • {time}", row["SequenceNumber"])
}
pub fn list(json: bool) -> Result {
    let rows = points()?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&rows).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if rows.is_empty() {
        println!("Geri yükleme noktası bulunamadı.")
    }
    for row in rows {
        print_point(&row)
    }
    Ok(())
}
fn request(title: &str) -> Result<RESTOREPOINTINFOW> {
    let mut req = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: MODIFY_SETTINGS,
        ..Default::default()
    };
    let mut text = [0u16; 256];
    let units: Vec<_> = title.encode_utf16().collect();
    if units.is_empty() || units.len() >= text.len() || units.contains(&0) {
        return Err("Geçersiz geri yükleme noktası adı.".into());
    }
    text[..units.len()].copy_from_slice(&units);
    req.szDescription = text;
    Ok(req)
}
fn set(req: &RESTOREPOINTINFOW) -> Result<i64> {
    let mut status = STATEMGRSTATUS::default();
    // SAFETY: both packed SDK structures are initialized for the entire call.
    let ok = unsafe { SRSetRestorePointW(req, &mut status) };
    let code = status.nStatus;
    if ok == 0 || code != 0 {
        return Err(if code == 0 {
            "Windows geri yükleme isteğini reddetti.".into()
        } else {
            std::io::Error::from_raw_os_error(code as i32).to_string()
        });
    }
    Ok(status.llSequenceNumber)
}
fn verify<'a>(rows: &'a [Value], title: &str, sequence: i64) -> Result<&'a Value> {
    rows.iter().find(|r|sequence>0&&r["SequenceNumber"].as_i64()==Some(sequence)&&r["Description"].as_str()==Some(title))
    .ok_or_else(||"Yeni geri yükleme noktası doğrulanamadı. Sistem korumasını ve son noktanın zamanını kontrol edin.".into())
}
pub fn create() -> Result {
    // SAFETY: query the current token before requesting a system-wide change.
    if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } == 0 {
        return Err("Geri yükleme noktası oluşturmak için yönetici izni gerekir.".into());
    }
    let title = format!(
        "WinOpt {}-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    );
    let mut req = request(&title)?;
    let sequence = set(&req)?;
    req.dwEventType = END_SYSTEM_CHANGE;
    req.llSequenceNumber = sequence;
    set(&req)?;
    // Windows may rate-limit a request while returning success and an older ID.
    print_point(verify(&points()?, &title, sequence)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkpoint_cannot_reuse_old_identity() {
        let rows = [serde_json::json!({"SequenceNumber":17,"Description":"WinOpt yeni"})];
        assert!(verify(&rows, "WinOpt yeni", 17).is_ok());
        assert!(verify(&rows, "WinOpt eski", 17).is_err());
        assert!(verify(&rows, "WinOpt yeni", 16).is_err());
        assert!(request("WinOpt deneme").is_ok());
        assert!(request(&"A".repeat(256)).is_err());
        assert!(request("bad\0name").is_err());
    }
}
