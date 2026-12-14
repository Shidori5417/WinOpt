//! Local Windows event log queries. Read newest first, with a per-channel cap.
use chrono::{DateTime, Local};
use serde_json::{Value, json};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS},
    System::EventLog::*,
};
type Result<T> = std::result::Result<T, String>;
struct Handle(EVT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: uniquely owned nonzero event or query handle.
        unsafe {
            EvtClose(self.0);
        }
    }
}
fn render(event: &Handle, buf: &mut Vec<u16>) -> Result<String> {
    let mut used = 0;
    let mut count = 0;
    loop {
        // SAFETY: EvtRender takes a byte length and writes UTF-16 into the supplied buffer.
        if unsafe {
            EvtRender(
                0,
                event.0,
                EvtRenderEventXml,
                (buf.len() * 2) as u32,
                buf.as_mut_ptr().cast(),
                &mut used,
                &mut count,
            )
        } != 0
        {
            let words = used as usize / 2;
            if words == 0 || words > buf.len() || !used.is_multiple_of(2) {
                return Err("Geçersiz olay uzunluğu.".into());
            }
            return String::from_utf16(&buf[..words])
                .map(|s| s.trim_end_matches('\0').to_owned())
                .map_err(|e| e.to_string());
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
            || used > 4 * 1024 * 1024
            || used as usize <= buf.len() * 2
        {
            return Err(err.to_string());
        }
        buf.resize((used as usize).div_ceil(2), 0)
    }
}
fn query(
    channel: &str,
    filter: &str,
    limit: usize,
    mut visit: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let name = wide(channel);
    let filter = wide(filter);
    // SAFETY: both strings are NUL-terminated; session zero is the local machine.
    let handle = unsafe {
        EvtQuery(
            0,
            name.as_ptr(),
            filter.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    };
    if handle == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let handle = Handle(handle);
    let mut buf = vec![0; 2048];
    let start = std::time::Instant::now();
    for _ in 0..limit {
        if start.elapsed().as_secs() >= 15 {
            return Err("Olay sorgusu zaman aşımına uğradı.".into());
        }
        let mut event = 0;
        let mut returned = 0;
        // SAFETY: one output slot, with handle lifetime bounded by the parent query.
        if unsafe { EvtNext(handle.0, 1, &mut event, 3000, 0, &mut returned) } == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_NO_MORE_ITEMS as i32) {
                break;
            }
            return Err(err.to_string());
        }
        if event == 0 {
            return Err("Boş olay kaydı.".into());
        }
        let event = Handle(event);
        visit(&render(&event, &mut buf)?)?;
    }
    Ok(())
}
fn app_name(raw: &str) -> &str {
    let name = raw.rsplit(['\\', '/']).next().unwrap_or_default();
    let invalid = |c: char| {
        c.is_control()
            || "<>:\"|?*".contains(c)
            || matches!(c,'\u{ad}'|'\u{600}'..='\u{605}'|'\u{61c}'|'\u{6dd}'|'\u{70f}'|'\u{890}'|'\u{891}'|'\u{8e2}'|'\u{180e}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fff9}'..='\u{fffb}'|'\u{110bd}'|'\u{110cd}'|'\u{13430}'..='\u{1343f}'|'\u{1bca0}'..='\u{1bca3}'|'\u{1d173}'..='\u{1d17a}'|'\u{e0001}'|'\u{e0020}'..='\u{e007f}')
    };
    if (5..=255).contains(&name.encode_utf16().count())
        && name.to_ascii_lowercase().ends_with(".exe")
        && !name.chars().any(invalid)
    {
        name
    } else {
        "Bilinmeyen uygulama"
    }
}
fn parse(xml: &str, application: bool) -> Result<Option<Value>> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let sys = root
        .children()
        .find(|n| n.has_tag_name("System"))
        .ok_or("Olay üst bilgisi yok.")?;
    let node = |key: &str| sys.children().find(|n| n.has_tag_name(key));
    let src = node("Provider")
        .and_then(|n| n.attribute("Name"))
        .ok_or("Olay kaynağı yok.")?;
    let id = node("EventID")
        .and_then(|n| n.text()?.parse::<u32>().ok())
        .ok_or("Olay numarası yok.")?;
    let time = node("TimeCreated")
        .and_then(|n| n.attribute("SystemTime"))
        .ok_or("Olay zamanı yok.")?;
    let time = DateTime::parse_from_rfc3339(time)
        .map_err(|e| e.to_string())?
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let app = if application {
        if !(id == 1000 && src.eq_ignore_ascii_case("Application Error")
            || id == 1002 && src.eq_ignore_ascii_case("Application Hang"))
        {
            return Ok(None);
        }
        app_name(
            root.children()
                .find(|n| n.has_tag_name("EventData"))
                .and_then(|n| n.children().find(|e| e.has_tag_name("Data"))?.text())
                .unwrap_or_default(),
        )
    } else {
        ""
    };
    let critical = node("Level").and_then(|n| n.text()) == Some("1");
    Ok(Some(
        json!({"time":time,"app":app,"id":id,"critical":critical,"src":src}),
    ))
}
pub fn health(days: u32) -> Vec<Value> {
    let now = chrono::Utc::now();
    let from = (now - chrono::Duration::days(i64::from(days)))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let to = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut rows = Vec::new();
    for (channel, expr) in [
        ("System", "Level=1 or Level=2"),
        (
            "Application",
            "(EventID=1000 or EventID=1002) and (Provider[@Name='Application Error'] or Provider[@Name='Application Hang'])",
        ),
    ] {
        let filter = format!(
            "*[System[({expr}) and TimeCreated[@SystemTime >= '{from}' and @SystemTime <= '{to}']]]"
        );
        let read = query(channel, &filter, 1001, |xml| {
            if let Some(row) = parse(xml, channel == "Application")? {
                rows.push(row)
            }
            Ok(())
        });
        if let Err(e) = read {
            rows.push(json!({"error":format!("{channel} • {e}")}))
        }
    }
    rows
}
fn boot_row(xml: &str) -> Result<Option<String>> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let time = doc
        .descendants()
        .find(|n| n.has_tag_name("TimeCreated"))
        .and_then(|n| n.attribute("SystemTime"))
        .ok_or("Zaman eksik.")?;
    let date = DateTime::parse_from_rfc3339(time)
        .map_err(|e| e.to_string())?
        .with_timezone(&Local)
        .format("%d.%m.%Y %H:%M:%S")
        .to_string();
    let field = |key: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name("Data") && n.attribute("Name") == Some(key))
            .and_then(|n| n.text())
    };
    if let Some(ms) = field("BootTime").and_then(|v| v.parse::<u64>().ok()) {
        let seconds = format!("{:.1}", ms as f64 / 1000.).replace('.', ",");
        return Ok(Some(format!(
            "{date} • {seconds} sn • Ana aşama {} ms",
            field("MainPathBootTime").unwrap_or("?")
        )));
    }
    Ok(field("DegradationTime").map(|ms| {
        format!(
            "{date} • {} • Ek süre {ms} ms",
            field("Name")
                .unwrap_or("Bilinmiyor")
                .replace(['\r', '\n'], " ")
        )
    }))
}
pub fn boot() -> Result<()> {
    for (label, expr) in [
        ("Açılış", "EventID=100"),
        ("Yavaşlama", "EventID=101 or EventID=103"),
    ] {
        println!("{label}");
        let mut found = false;
        let result = query(
            "Microsoft-Windows-Diagnostics-Performance/Operational",
            &format!("*[System[{expr}]]"),
            10,
            |xml| {
                if let Some(row) = boot_row(xml)? {
                    println!("{row}");
                    found = true
                }
                Ok(())
            },
        );
        if let Err(e) = result {
            println!("{e}")
        } else if !found {
            println!("Kayıt bulunamadı.")
        }
    }
    println!("Microsoft klasörü dışındaki açılış ve oturum açma görevleri");
    crate::scheduled::startup_tasks()
}
#[cfg(test)]
mod tests {
    use super::*;
    const EVENT: &str = r#"<Event xmlns="urn:example"><System><Provider Name="Application Error"/><EventID>1000</EventID><Level>2</Level><TimeCreated SystemTime="2026-12-12T17:02:35.0010200Z"/></System><EventData><Data Name="Name">C:\Private\şüphe.exe</Data><Data Name="DegradationTime">555</Data></EventData></Event>"#;
    #[test]
    fn event_path_and_control_characters_are_hidden() {
        assert_eq!(parse(EVENT, true).unwrap().unwrap()["app"], "şüphe.exe");
        assert_eq!(app_name("a\u{202e}.exe"), "Bilinmeyen uygulama");
        assert!(
            parse(&EVENT.replace("1000", "1002"), true)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            parse(&EVENT.replace(">2<", ">1<"), false).unwrap().unwrap()["critical"],
            true
        );
        assert!(parse("<Event/>", true).is_err());
    }
    #[test]
    fn boot_and_degradation_are_distinct() {
        assert!(boot_row(EVENT).unwrap().unwrap().contains("Ek süre 555 ms"));
        assert!(
            boot_row(&EVENT.replace("DegradationTime", "BootTime"))
                .unwrap()
                .unwrap()
                .contains("0,6 sn")
        );
    }
}
