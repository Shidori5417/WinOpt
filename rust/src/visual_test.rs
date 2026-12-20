//! Optional screenshot harness. Never built into the portable distribution.
use egui::*;
pub fn app_history() -> String {
    let rows=[
        ("Video.Editor","upgrade","Unverified","WinGet işlem sonucu doğrulanamadı."),
        ("Tools.Archive","install","Done",""),
        ("Sample.Driver","upgrade","DoneRebootRequired","Değişikliklerin tamamlanması için bilgisayarı yeniden başlatın."),
        ("Office.Notes","uninstall","Cancelled","İşlem kullanıcı tarafından iptal edildi."),
        ("Dev.Terminal","upgrade","Failed","Paket indirilemedi."),
        ("Editor.Text","install","Done",""),
    ].into_iter().enumerate().map(|(i,(pkg,op,status,msg))|serde_json::json!({
        "time":format!("2026-12-14T{:02}:04:31+03:00",20-i),"key":pkg,"package":pkg,"op":op,"outcome":status,"message":msg,"seconds":5.6,"attempts":if i==4 {2}else{1}
    })).collect::<Vec<_>>();
    serde_json::json!({"rows":rows,"limited":false,"skipped":0}).to_string()
}
pub fn frame_data() -> String {
    let peaks: Vec<_> = (0..60)
        .map(|i| if i % 17 == 8 { 55 } else { 13 + i * 23 % 8 })
        .collect();
    serde_json::json!([{"Time":"2026-12-12T20:00:00+03:00","Imported":true,"Metrics":{"Source":"Örnek.exe","Count":300,"Fps":75.0,"Low":18.0,"Mean":13.33,"P99":55.0,"Peaks":peaks,"Spikes":4,"Threshold":50.0}}]).to_string()
}
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};
fn ready_for_capture(page: usize, overview: bool, audited: Option<usize>) -> bool {
    match page {
        0 => overview,
        2..=7 => audited == Some(page),
        _ => true,
    }
}

#[test]
fn capture_requires_results_from_the_requested_page() {
    assert!(!ready_for_capture(0, false, None));
    assert!(ready_for_capture(0, true, None));
    for page in 2..=7 {
        assert!(!ready_for_capture(page, true, Some(page - 1)));
        assert!(ready_for_capture(page, false, Some(page)));
    }
    assert!(ready_for_capture(22, false, None));
}

pub fn step(
    ctx: &Context,
    files_ready: bool,
    overview_ready: bool,
    profile_ready: bool,
    audited: Option<usize>,
) -> Option<(usize, bool)> {
    static START: OnceLock<Instant> = OnceLock::new();
    let dir = std::env::var_os("WINOPT_VISUAL_TEST").map(std::path::PathBuf::from)?;
    if let Ok(scale) = std::env::var("WINOPT_TEST_SCALE") {
        let factor = match scale.as_str() {
            "125" => 1.25,
            "150" => 1.5,
            "200" => 2.,
            _ => 1.,
        };
        if ctx.zoom_factor() != factor {
            ctx.set_zoom_factor(factor);
        }
    }
    let elapsed = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    if std::env::var_os("WINOPT_VISUAL_TRACE").is_some() {
        let key = Id::new("visual-trace");
        let second = elapsed as u64;
        let changed = ctx.data_mut(|d| {
            if d.get_temp::<u64>(key) == Some(second) {
                return false;
            }
            d.insert_temp(key, second);
            true
        });
        if changed {
            let (minimized, size) =
                ctx.input(|i| (i.viewport().minimized, i.viewport().inner_rect));
            eprintln!("t={elapsed:.2} ready={files_ready} minimized={minimized:?} rect={size:?}");
        }
    }
    ctx.input(|input| {
        for event in &input.events {
            if let Event::Screenshot {
                image, user_data, ..
            } = event
                && let Some(id) = user_data
                    .data
                    .as_ref()
                    .and_then(|d| d.downcast_ref::<usize>())
                && !dir.join(format!("screen-{id}.png")).exists()
            {
                let pixels = image
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_array())
                    .collect::<Vec<u8>>();
                let _ = image::save_buffer(
                    dir.join(format!("screen-{id}.png")),
                    &pixels,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                );
            }
        }
    });
    let compact = std::env::var_os("WINOPT_TEST_HEALTH_COMPACT").is_some();
    let driver = std::env::var_os("WINOPT_TEST_DRIVER").is_some();
    let journals = std::env::var_os("WINOPT_TEST_JOURNALS").is_some();
    let all = std::env::var_os("WINOPT_TEST_ALL_PAGES").is_some();
    let next = [
        (1, compact),
        (26, compact),
        (33, compact),
        (17, compact),
        (25, compact),
        (8, compact),
        (10, compact),
        (12, compact),
        (13, compact),
        (14, !compact),
        (11, compact),
        (32, compact),
        (31, compact),
        (21, compact),
        (20, compact),
        (29, false),
        (30, true),
        (23, compact),
        (24, compact),
        (19usize, compact),
        (28, compact),
        (27, compact),
        (0, false),
        (2, false),
        (3, true),
        (4, false),
        (5, true),
        (6, false),
        (7, true),
        (15, compact),
        (16, compact),
        (22, false),
        (18, false),
        (9, false),
    ]
    .into_iter()
    .filter(|(id, _)| {
        if all {
            return true;
        }
        if std::env::var_os("WINOPT_TEST_PROFILES").is_some() {
            *id == 22
        } else if std::env::var_os("WINOPT_TEST_REDESIGN").is_some() {
            matches!(*id, 0 | 2 | 18)
        } else if std::env::var_os("WINOPT_TEST_FRAME_PICKER").is_some() {
            *id == 18
        } else if std::env::var_os("WINOPT_TEST_MONITOR").is_some() {
            *id == 1
        } else if std::env::var_os("WINOPT_TEST_APP_HISTORY").is_some() {
            *id == 11
        } else if std::env::var_os("WINOPT_TEST_ACCESS").is_some() {
            *id == 6
        } else if std::env::var_os("WINOPT_TEST_GAME_EXE").is_some() {
            *id == 4
        } else if std::env::var_os("WINOPT_TEST_CATALOGS").is_some() {
            matches!(*id, 2..=7)
        } else if matches!(*id, 3..=7) {
            false
        } else if std::env::var_os("WINOPT_TEST_OVERVIEW").is_some() {
            *id == 0
        } else if std::env::var_os("WINOPT_TEST_ADVICE").is_some() {
            *id == 26
        } else if std::env::var_os("WINOPT_TEST_HARDWARE").is_some() {
            *id == 33
        } else if std::env::var_os("WINOPT_TEST_LIBRARY").is_some() {
            *id == 17
        } else if std::env::var_os("WINOPT_TEST_VERSION").is_some() {
            *id == 25
        } else if std::env::var_os("WINOPT_TEST_DNS").is_some() {
            *id == 8
        } else if std::env::var_os("WINOPT_TEST_LAB").is_some() {
            *id == 27
        } else if std::env::var_os("WINOPT_TEST_FILES").is_some() {
            *id == 15
        } else if std::env::var_os("WINOPT_TEST_CLEANUP").is_some() {
            *id == 16
        } else if std::env::var_os("WINOPT_TEST_APPS").is_some() {
            *id == 10
        } else if std::env::var_os("WINOPT_TEST_DEBLOAT").is_some() {
            *id == 12
        } else if std::env::var_os("WINOPT_TEST_STARTUP").is_some() {
            matches!(*id, 13 | 14)
        } else if std::env::var_os("WINOPT_TEST_UPGRADES").is_some() {
            *id == 11
        } else if std::env::var_os("WINOPT_TEST_TRANSFER").is_some() {
            *id == 32
        } else if std::env::var_os("WINOPT_TEST_PROGRAMS").is_some() {
            *id == 31
        } else if std::env::var_os("WINOPT_TEST_SECURITY").is_some() {
            *id == 21
        } else if std::env::var_os("WINOPT_TEST_POWER").is_some() {
            *id == 20
        } else if std::env::var_os("WINOPT_TEST_TOOLS").is_some() {
            matches!(*id, 29 | 30)
        } else if std::env::var_os("WINOPT_TEST_BACKUPS").is_some() {
            *id == 23
        } else if journals {
            *id == 24
        } else if driver {
            *id == 19
        } else {
            !compact || *id == 28
        }
    })
    .find(|(page, _)| !dir.join(format!("screen-{page}.png")).exists());
    let Some((page, light)) = next.filter(|_| elapsed < if all { 120. } else { 45. }) else {
        ctx.send_viewport_cmd(ViewportCommand::Close);
        return None;
    };
    let last =
        ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(Id::new(("capture", page)), || elapsed));
    // Let the first completed frame reach the swap chain before capturing it.
    // Early-close tests intentionally exercise an unfinished overview scan.
    let ready = if page == 22 && std::env::var_os("WINOPT_TEST_PROFILE_RESULT").is_some() {
        profile_ready
    } else {
        !all || ready_for_capture(page, overview_ready, audited)
    };
    let was_ready = ctx.data_mut(|d| {
        let flag = d.get_temp_mut_or_insert_with(Id::new(("ready", page)), || false);
        std::mem::replace(flag, ready)
    });
    if !ready && elapsed - last > 40. {
        eprintln!("Visual test timed out waiting for page {page}");
        ctx.send_viewport_cmd(ViewportCommand::Close);
        return None;
    }
    let delay = if all {
        0.45
    } else if page == 0 && std::env::var_os("WINOPT_TEST_OVERVIEW").is_some() {
        if std::env::var_os("WINOPT_TEST_EARLY_CLOSE").is_some() {
            0.8
        } else if overview_ready {
            1.
        } else {
            40.
        }
    } else if page == 1 {
        7.
    } else if matches!(page, 2..=7) {
        if audited == Some(page) { 1. } else { 40. }
    } else if matches!(page, 12..=16) {
        9.
    } else if matches!(page, 10 | 11) {
        16.
    } else if page == 21 || page == 31 {
        9.
    } else if matches!(page, 0 | 9 | 28 | 19 | 20 | 23 | 24 | 30 | 33 | 26) {
        6.
    } else {
        1.
    };
    if (page != 15 || files_ready || std::env::var_os("WINOPT_TEST_FILES").is_none())
        && ready
        && was_ready
        && elapsed - last > delay
        && ctx.input(|i| {
            i.viewport().minimized != Some(true)
                && i.viewport().inner_rect.is_some_and(|r| r.is_positive())
        })
    {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(page)));
    }
    ctx.request_repaint_after(Duration::from_millis(150));
    Some((
        page,
        light || std::env::var_os("WINOPT_TEST_LIGHT").is_some(),
    ))
}
