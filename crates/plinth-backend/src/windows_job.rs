//! 用独立的 Windows 作业对象管理一次命令及其后代进程。

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Child;

use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};

/// 一次命令的作业对象。即使命令已经退出，仍可通过作业句柄结束留在其中的子进程。
#[derive(Debug)]
pub struct WindowsJob(OwnedHandle);

impl WindowsJob {
    /// 将刚启动的命令加入独立作业。释放句柄时允许正常启动的后台进程继续运行。
    ///
    /// 应在启动命令后立即调用。加入作业前已经启动的后代进程不受此作业管理。
    ///
    /// # Errors
    ///
    /// 无法创建作业或将命令加入作业时返回系统错误。调用方仍负责回收命令。
    pub fn attach(child: &Child) -> io::Result<Self> {
        Self::attach_with_policy(child, false)
    }

    /// 远端服务退出时必须一并终止命令，即使连接中断后没能显式取消。
    pub(crate) fn attach_kill_on_close(child: &Child) -> io::Result<Self> {
        Self::attach_with_policy(child, true)
    }

    #[allow(unsafe_code, reason = "creates and assigns a Windows job object")]
    fn attach_with_policy(child: &Child, kill_on_close: bool) -> io::Result<Self> {
        // SAFETY: 两个参数都可以为空：默认的安全属性，不命名。失败时返回空句柄。
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` 是刚建立、尚未交给别处的句柄，由 `OwnedHandle` 负责关闭。
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        if kill_on_close {
            // SAFETY: 全零是这个结构的合法值（没有任何限制）。
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(std::mem::size_of_val(&limits)).map_err(io::Error::other)?;
            // SAFETY: 指针指向大小为 `size` 的有效结构，调用期间不被别处修改。
            let set = unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    size,
                )
            };
            if set == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        // SAFETY: 两个句柄都有效：作业对象由 `job` 持有，进程句柄由 `child` 持有。
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(job))
    }

    /// 结束作业中的全部进程。调用方仍须回收自己启动的命令。
    ///
    /// # Errors
    ///
    /// 系统未能终止作业时返回系统错误。
    #[allow(unsafe_code, reason = "terminates a Windows job object")]
    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: 句柄在 `self` 存续期间有效，结束作业只影响其中的进程。
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
