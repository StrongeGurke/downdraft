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

/// A program with everything it starts itself. All of it ends with this value.
pub struct Tree {
    #[cfg(windows)]
    job: usize,
}

impl Tree {
    #[cfg(windows)]
    pub fn new() -> Self {
        Self { job: job::create() }
    }

    #[cfg(windows)]
    pub fn spawn(&self, c: &mut Command) -> std::io::Result<Child> {
        let child = c.spawn()?;
        // Jobs nest: it also belongs to the one of the whole app.
        job::adopt(&child);
        job::assign(self.job, &child);
        Ok(child)
    }

    #[cfg(not(windows))]
    pub fn new() -> Self {
        Self {}
    }

    #[cfg(not(windows))]
    pub fn spawn(&self, c: &mut Command) -> std::io::Result<Child> {
        c.spawn()
    }
}

#[cfg(windows)]
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `new` and is used nowhere else.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.job as _) };
    }
}

/// A job object that ends its members when this process ends, even if it
/// crashes or is killed.
#[cfg(windows)]
mod job {
    use std::{mem, ptr::null, sync::OnceLock};
    use tokio::process::Child;
    use windows_sys::Win32::System::JobObjects::*;

    static JOB: OnceLock<usize> = OnceLock::new();

    pub fn create() -> usize {
        // SAFETY: the structure is plain data for which zero is valid, its size
        // is passed along, and the handle stays open for the whole process.
        unsafe {
            let job = CreateJobObjectW(null(), null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = mem::size_of_val(&info) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size);
            job as usize
        }
    }

    pub fn adopt(child: &Child) {
        assign(*JOB.get_or_init(create), child);
    }

    pub fn assign(job: usize, child: &Child) {
        if let Some(handle) = child.raw_handle() {
            // SAFETY: both handles are open. Failing only means the child has
            // to be stopped by `kill_on_drop`.
            unsafe { AssignProcessToJobObject(job as _, handle.cast()) };
        }
    }
}
