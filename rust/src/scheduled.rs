//! Task Scheduler COM operations, scoped to the exact local task path.
use serde_json::{Value, json};
use windows::{
    Win32::System::{Com::*, TaskScheduler::*, Variant::VARIANT},
    core::{BSTR, Result as ComResult},
};

fn with_folder<T>(path: &str, run: impl FnOnce(ITaskFolder) -> ComResult<T>) -> Result<T, String> {
    let _guard = crate::wmi::Apartment::enter()?;
    let normalized = path.trim_end_matches('\\');
    let root = if normalized.is_empty() {
        r"\"
    } else {
        normalized
    };
    // SAFETY: the empty variants request only the current local user and machine.
    // All returned interfaces are used within this apartment and dropped before it.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| e.to_string())?;
        let empty = VARIANT::default();
        service
            .Connect(&empty, &empty, &empty, &empty)
            .map_err(|e| e.to_string())?;
        let folder = service
            .GetFolder(&BSTR::from(root))
            .map_err(|e| e.to_string())?;
        run(folder).map_err(|e| format!("{path} • {e}"))
    }
}

pub fn expand(path: &str) -> Result<Vec<Value>, String> {
    with_folder(path, |root| {
        let mut rows = Vec::new();
        let mut folders = vec![root];
        // SAFETY: Task Scheduler collections have one-based VARIANT indices.
        unsafe {
            while let Some(folder) = folders.pop() {
                let path = format!("{}\\", folder.Path()?.to_string().trim_end_matches('\\'));
                let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
                for i in 1..=tasks.Count()? {
                    let task = tasks.get_Item(&VARIANT::from(i))?;
                    rows.push(json!({"name":task.Name()?.to_string(),"path":path}));
                }
                let children = folder.GetFolders(0)?;
                for i in (1..=children.Count()?).rev() {
                    folders.push(children.get_Item(&VARIANT::from(i))?);
                }
            }
        }
        Ok(rows)
    })
}
pub fn startup_tasks() -> Result<(), String> {
    with_folder(r"\", |root| {
        let mut folders = vec![root];
        // SAFETY: enumerate local, one-based task collections while COM is initialized.
        unsafe {
            while let Some(folder) = folders.pop() {
                let path = folder.Path()?.to_string();
                if path.eq_ignore_ascii_case(r"\Microsoft") {
                    continue;
                }
                let children = folder.GetFolders(0)?;
                for i in (1..=children.Count()?).rev() {
                    folders.push(children.get_Item(&VARIANT::from(i))?)
                }
                let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
                for i in 1..=tasks.Count()? {
                    let task = tasks.get_Item(&VARIANT::from(i))?;
                    let Ok(triggers) = task.Definition().and_then(|d| d.Triggers()) else {
                        println!("Görev bilgisi okunamadı • {path}");
                        continue;
                    };
                    let mut count = 0;
                    triggers.Count(&mut count)?;
                    for j in 1..=count {
                        let mut kind = TASK_TRIGGER_TYPE2::default();
                        triggers.get_Item(j)?.Type(&mut kind)?;
                        if matches!(kind, TASK_TRIGGER_BOOT | TASK_TRIGGER_LOGON) {
                            let state = match task.State()? {
                                TASK_STATE_DISABLED => "Devre dışı",
                                TASK_STATE_READY => "Hazır",
                                TASK_STATE_RUNNING => "Çalışıyor",
                                TASK_STATE_QUEUED => "Sırada",
                                _ => "Bilinmiyor",
                            };
                            println!("{} • {path} • {state}", task.Name()?);
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    })
}
pub fn state(path: &str, name: &str, desired: Option<bool>) -> Result<bool, String> {
    if name.is_empty() || name.contains(['\\', '/', '\0']) {
        return Err("Geçersiz görev adı".into());
    }
    with_folder(path, |folder| {
        // SAFETY: this only reads or changes the enabled flag. Tasks are never run.
        unsafe {
            let task = folder.GetTask(&BSTR::from(name))?;
            if let Some(enabled) = desired {
                task.SetEnabled(enabled.into())?
            }
            Ok(task.Enabled()?.as_bool())
        }
    })
}
