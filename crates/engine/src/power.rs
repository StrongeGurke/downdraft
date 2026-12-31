//! Signs that the PC is needed for something else. Windows is asked for one
//! state at a time. The name of the program in front is only read if the user
//! has listed programs, and it is neither kept nor sent anywhere.

/// A game, presentation or other program fills the screen.
#[cfg(windows)]
pub fn fullscreen() -> bool {
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    let mut state = 0;
    // SAFETY: the call only writes to the given value.
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
    ok && [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state)
}

/// File name of the program the user is working with.
#[cfg(windows)]
pub fn foreground_program() -> Option<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    let mut name = [0u16; 1024];
    let mut len = name.len() as u32;
    // SAFETY: a missing window gives no process, which cannot be opened; the
    // buffer is as long as said and the handle is closed once.
    let ok = unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok
    };
    let path = String::from_utf16_lossy(name.get(..len as usize)?);
    ok.then(|| path.rsplit('\\').next().unwrap_or(&path).to_owned())
}

#[cfg(not(windows))]
pub fn foreground_program() -> Option<String> {
    None
}

#[cfg(windows)]
pub fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: the structure is plain data and only written by the call.
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0
    }
}

/// The connection is paid by volume, roaming or past its data limit.
#[cfg(windows)]
pub fn metered() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    /// `NL_NETWORK_CONNECTIVITY_HINT`; cost 2 is fixed and 3 is by volume.
    #[repr(C)]
    #[derive(Default)]
    struct Hint {
        level: i32,
        cost: i32,
        approaching_limit: u8,
        over_limit: u8,
        roaming: u8,
    }
    let dll: Vec<u16> = "iphlpapi.dll\0".encode_utf16().collect();
    let mut hint = Hint::default();
    // Looked up at run time: Windows 10 before 2004 does not have the call,
    // and linking it would keep the program from starting there.
    // SAFETY: the name ends with a zero, the function has this signature and
    // only writes to the structure, whose layout matches the documented one.
    unsafe {
        let module = GetModuleHandleW(dll.as_ptr());
        let Some(f) = GetProcAddress(module, c"GetNetworkConnectivityHint".as_ptr().cast()) else { return false };
        let f: unsafe extern "system" fn(*mut Hint) -> u32 = std::mem::transmute(f);
        f(&mut hint) == 0 && (hint.cost == 2 || hint.cost == 3 || hint.roaming != 0 || hint.over_limit != 0)
    }
}

/// Free and total bytes of the drive that holds `path`.
#[cfg(windows)]
pub fn disk_space(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    // The folder may not exist yet, its drive does.
    let path = path.ancestors().find(|p| p.is_dir())?;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: the name ends with a zero and the other pointers are valid or null.
    let ok = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some((free, total))
}

#[cfg(not(windows))]
pub fn metered() -> bool {
    false
}

#[cfg(not(windows))]
pub fn disk_space(_: &std::path::Path) -> Option<(u64, u64)> {
    None
}

#[cfg(not(windows))]
pub fn fullscreen() -> bool {
    false
}

#[cfg(not(windows))]
pub fn on_battery() -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn asks_windows_about_disk_and_network() {
        let (free, total) = super::disk_space(&std::env::temp_dir().join("not yet there")).unwrap();
        assert!(free <= total && total > 0);
        // Only that the call works; what it says depends on the PC.
        let _ = super::metered();
    }
}

#[cfg(test)]
mod program_tests {
    #[test]
    fn listed_programs_are_matched_without_case() {
        let focus = crate::model::Focus { programs: vec!["Game.exe".into()], ..Default::default() };
        assert!(focus.is_listed("game.EXE"));
        assert!(!focus.is_listed("game"));
        // Only that the call works; which program is in front depends on the PC.
        let _ = super::foreground_program();
    }
}
