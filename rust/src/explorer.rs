//! Restart only the interactive shell and only when Restart Manager can bring it back.
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    System::{
        RestartManager::*,
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};
type Result<T = ()> = std::result::Result<T, String>;
fn check(code: u32) -> Result {
    if code == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code as i32).to_string())
    }
}
struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this session was successfully started and is uniquely owned.
        unsafe {
            RmEndSession(self.0);
        }
    }
}
fn identity() -> Result<RM_UNIQUE_PROCESS> {
    // SAFETY: the window belongs to this desktop. Query process creation time
    // with a read-only handle to prevent targeting an unrelated reused PID.
    unsafe {
        let hwnd = GetShellWindow();
        let mut pid = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return Err("Oturumda Gezgin bulunamadı.".into());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut times = [FILETIME::default(); 4];
        let ok = GetProcessTimes(
            process,
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        );
        let err = std::io::Error::last_os_error();
        CloseHandle(process);
        if ok == 0 {
            return Err(err.to_string());
        }
        Ok(RM_UNIQUE_PROCESS {
            dwProcessId: pid,
            ProcessStartTime: times[0],
        })
    }
}
fn same(a: &RM_UNIQUE_PROCESS, b: &RM_UNIQUE_PROCESS) -> bool {
    a.dwProcessId == b.dwProcessId
        && a.ProcessStartTime.dwLowDateTime == b.ProcessStartTime.dwLowDateTime
        && a.ProcessStartTime.dwHighDateTime == b.ProcessStartTime.dwHighDateTime
}
fn prepare() -> Result<(Session, RM_UNIQUE_PROCESS)> {
    let shell = identity()?;
    let mut id = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: all buffers are sized to the counts passed. No files or services
    // are registered. Refuse the operation if the affected process set expands.
    unsafe {
        check(RmStartSession(&mut id, 0, key.as_mut_ptr()))?;
        let session = Session(id);
        check(RmRegisterResources(
            id,
            0,
            std::ptr::null(),
            1,
            &shell,
            0,
            std::ptr::null(),
        ))?;
        let mut info = RM_PROCESS_INFO::default();
        let (mut needed, mut count, mut reason) = (0, 1, 0);
        check(RmGetList(
            id,
            &mut needed,
            &mut count,
            &mut info,
            &mut reason,
        ))?;
        if count != 1
            || reason != 0
            || info.ApplicationType != RmExplorer
            || info.bRestartable == 0
            || !same(&info.Process, &shell)
        {
            return Err("Gezgin güvenle yeniden başlatılamıyor. Oturumu kapatıp açın.".into());
        }
        Ok((session, shell))
    }
}
pub fn restart() -> Result {
    let (session, shell) = prepare()?;
    if !same(&identity()?, &shell) {
        return Err("Gezgin işlemi değişti.".into());
    }
    // SAFETY: the session includes only the verified shell. No forced shutdown.
    unsafe {
        let stop = RmShutdown(session.0, RmShutdownOnlyRegistered as u32, None);
        let resume = RmRestart(session.0, 0, None);
        check(stop)?;
        check(resume)?;
    }
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if identity().is_ok_and(|new| !same(&shell, &new)) {
            return Ok(());
        }
    }
    Err("Gezgin yeniden başlatması doğrulanamadı.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_creation_time_not_only_pid() {
        let a = RM_UNIQUE_PROCESS {
            dwProcessId: 17,
            ..Default::default()
        };
        let mut b = a;
        assert!(same(&a, &b));
        b.ProcessStartTime.dwLowDateTime = 9;
        assert!(!same(&a, &b));
    }
    #[test]
    #[ignore = "Requires an interactive Windows shell. Does not stop or restart it."]
    fn shell_registration() {
        let (session, shell) = prepare().unwrap();
        drop(session);
        assert!(same(&shell, &identity().unwrap()))
    }
}
