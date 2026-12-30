//! Progress on the taskbar button and round corners.

#[derive(Default)]
pub struct Taskbar {
    #[cfg(windows)]
    list: Option<(windows::Win32::UI::Shell::ITaskbarList3, windows::Win32::Foundation::HWND)>,
    last: Option<Option<u64>>,
}

#[cfg(windows)]
impl Taskbar {
    pub fn prepare(&mut self, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::{
            Foundation::HWND,
            Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND},
            System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            UI::Shell::TaskbarList,
        };
        let Ok(handle) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        // SAFETY: the handle belongs to the window of this thread, and the
        // attribute is passed with its real size.
        unsafe {
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                size_of_val(&round) as u32,
            );
            self.list = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok().map(|l| (l, hwnd));
        }
    }

    /// `None` shows nothing, otherwise parts of a thousand.
    pub fn show(&mut self, progress: Option<u64>) {
        use windows::Win32::UI::Shell::{TBPF_NOPROGRESS, TBPF_NORMAL};
        if self.last == Some(progress) {
            return;
        }
        self.last = Some(progress);
        let Some((list, hwnd)) = &self.list else { return };
        // SAFETY: both were created by `prepare` on this thread.
        unsafe {
            let _ = list.SetProgressState(*hwnd, if progress.is_some() { TBPF_NORMAL } else { TBPF_NOPROGRESS });
            if let Some(n) = progress {
                let _ = list.SetProgressValue(*hwnd, n, 1000);
            }
        }
    }
}

#[cfg(not(windows))]
impl Taskbar {
    pub fn prepare(&mut self, _: &eframe::Frame) {}
    pub fn show(&mut self, _: Option<u64>) {}
}
