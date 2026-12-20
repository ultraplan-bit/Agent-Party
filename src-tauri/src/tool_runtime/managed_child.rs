//! Native background child-process management with process-tree cleanup and
//! Windows `CREATE_NO_WINDOW` + JobObject binding.
//!
//! Replaces `process-wrap` 8.2.x, whose `TokioCommandWrap::spawn()` takes
//! `self.wrappers` before running `pre_spawn`/`wrap_child`, causing `JobObject`
//! to miss `CreationFlags(CREATE_NO_WINDOW)` and `KillOnDrop` on Windows.

use std::{io, process::ExitStatus};

use tokio::process::{Child, Command};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A spawned background child process bound to a Windows Job Object (with
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) or a Unix process group (`pgid = pid`).
pub(crate) struct ManagedChild {
    #[cfg(windows)]
    job: Option<WindowsJob>,
    child: Child,
}

impl ManagedChild {
    /// Spawn a background child process without a console window on Windows and
    /// bind its lifetime to a Job Object (Windows) or process group (Unix).
    pub(crate) fn spawn_background(mut command: Command) -> io::Result<Self> {
        command.kill_on_drop(true);
        #[cfg(windows)]
        {
            command.creation_flags(CREATE_NO_WINDOW);
            let mut child = command.spawn()?;
            let job = match attach_child_to_job(&child) {
                Ok(job) => Some(job),
                Err(error) => {
                    // If the process already exited before job assignment, there is nothing left to manage.
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        None
                    } else {
                        let _ = child.start_kill();
                        return Err(error);
                    }
                }
            };
            Ok(Self { job, child })
        }

        #[cfg(unix)]
        {
            command.process_group(0);
            let child = command.spawn()?;
            Ok(Self { child })
        }

        #[cfg(not(any(windows, unix)))]
        {
            let child = command.spawn()?;
            Ok(Self { child })
        }
    }

    pub(crate) fn id(&self) -> Option<u32> {
        self.child.id()
    }

    pub(crate) fn inner_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub(crate) async fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait().await
    }

    /// Request graceful termination of the child process group on Unix.
    #[cfg(unix)]
    pub(crate) fn send_sigterm(&self) {
        if let Some(pid) = self.child.id() {
            // SAFETY: pid is a live child process group leader created via process_group(0).
            unsafe {
                libc::kill(-(pid as libc::pid_t), libc::SIGTERM);
            }
        }
    }

    /// Forcefully terminate the child and all descendants in its Job Object / process group.
    pub(crate) fn start_kill(&mut self) -> io::Result<()> {
        #[cfg(windows)]
        {
            if let Some(job) = &self.job {
                let _ = job.terminate(1);
            }
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return Ok(());
            }
            self.child.start_kill()
        }

        #[cfg(unix)]
        {
            if let Some(pid) = self.child.id() {
                // SAFETY: pid is a child process group leader created via process_group(0).
                unsafe {
                    libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
                }
            }
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return Ok(());
            }
            self.child.start_kill()
        }

        #[cfg(not(any(windows, unix)))]
        {
            self.child.start_kill()
        }
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Closing the Job Object handle terminates every process in the job
            // because JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE is enabled.
            let _ = self.job.take();
        }
        #[cfg(unix)]
        {
            if matches!(self.child.try_wait(), Ok(None)) {
                if let Some(pid) = self.child.id() {
                    // SAFETY: pid is a live child process group leader created via process_group(0).
                    unsafe {
                        libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
struct WindowsJob(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: Win32 Job Object handles are kernel objects safe to transfer/share across threads.
#[cfg(windows)]
unsafe impl Send for WindowsJob {}
#[cfg(windows)]
unsafe impl Sync for WindowsJob {}

#[cfg(windows)]
impl WindowsJob {
    fn terminate(&self, exit_code: u32) -> io::Result<()> {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: self.0 is a valid Job Object handle owned by self.
        if unsafe { TerminateJobObject(self.0, exit_code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for WindowsJob {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        if !self.0.is_null() {
            // SAFETY: self.0 is a valid kernel handle owned exclusively by this WindowsJob.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn attach_child_to_job(child: &Child) -> io::Result<WindowsJob> {
    use std::{mem, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
    };

    let process_handle = child.raw_handle().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Spawned child process handle is unavailable",
        )
    })? as HANDLE;

    // SAFETY: Win32 Job Object calls operate on freshly created job handle and live child handle.
    unsafe {
        let job = CreateJobObjectW(ptr::null(), ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            let err = io::Error::last_os_error();
            CloseHandle(job);
            return Err(err);
        }

        if AssignProcessToJobObject(job, process_handle) == 0 {
            let err = io::Error::last_os_error();
            CloseHandle(job);
            return Err(err);
        }

        Ok(WindowsJob(job))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[tokio::test]
    async fn spawn_background_runs_and_cleans_up_child() {
        #[cfg(windows)]
        let mut command = {
            let mut cmd = Command::new("cmd");
            cmd.args(["/C", "exit 0"]);
            cmd
        };
        #[cfg(unix)]
        let mut command = {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", "exit 0"]);
            cmd
        };

        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let mut child = ManagedChild::spawn_background(command).expect("spawn background child");
        let status = child.wait().await.expect("wait child");
        assert!(status.success());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_job_object_terminates_live_child_on_drop() {
        use std::time::Duration;
        use windows_sys::Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
        };

        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = ManagedChild::spawn_background(command).expect("spawn sleeping child");
        let pid = child.id().expect("child pid");
        assert!(
            child.job.is_some(),
            "live Windows child must be attached to a Job Object"
        );

        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null(), "open child process for synchronization");

        drop(child);

        let wait_result = unsafe { WaitForSingleObject(handle, 5_000) };
        unsafe { CloseHandle(handle) };
        assert_eq!(
            wait_result, WAIT_OBJECT_0,
            "dropping ManagedChild must terminate the child via JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE"
        );

        // Give Windows a brief moment to settle process handles cleanly.
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
