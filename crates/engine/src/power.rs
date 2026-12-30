//! Signs that the PC is needed for something else. Windows is asked for one
//! state at a time; no program names or windows are looked at.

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

#[cfg(windows)]
pub fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: the structure is plain data and only written by the call.
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0
    }
}

#[cfg(not(windows))]
pub fn fullscreen() -> bool {
    false
}

#[cfg(not(windows))]
pub fn on_battery() -> bool {
    false
}
