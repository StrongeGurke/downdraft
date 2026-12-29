//! Helper programs: started without a window and never outliving the app.

use std::{ffi::OsStr, process::Stdio};
use tokio::process::{Child, Command};

pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

pub fn spawn(c: &mut Command) -> std::io::Result<Child> {
    let child = c.spawn()?;
    #[cfg(windows)]
    job::adopt(&child);
    Ok(child)
}

/// A job object that ends its members when this process ends, even if it
/// crashes or is killed.
#[cfg(windows)]
mod job {
    use std::{mem, ptr::null, sync::OnceLock};
    use tokio::process::Child;
    use windows_sys::Win32::System::JobObjects::*;

    static JOB: OnceLock<usize> = OnceLock::new();

    pub fn adopt(child: &Child) {
        // SAFETY: the structure is plain data for which zero is valid, its size
        // is passed along, and the handle stays open for the whole process.
        let job = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(null(), null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = mem::size_of_val(&info) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size);
            job as usize
        });
        if let Some(handle) = child.raw_handle() {
            // SAFETY: both handles are open. Failing only means the child has
            // to be stopped by `kill_on_drop`.
            unsafe { AssignProcessToJobObject(job as _, handle.cast()) };
        }
    }
}
