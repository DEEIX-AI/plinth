//! 供后台任务使用的 SSH 连接、服务部署和路径解析。连接按目标共享，显式断开。
//!
//! 用 [`Client::from_dir`] 读取 `cargo xtask server` 的产物，调用 [`Client::open`] 后将
//! [`Resolved::Folder`] 中的路径交给 [`crate::Workspace::open`]、[`crate::ProjectSearch`]
//! 或 [`crate::git::Git::remote`]。文件、命令和端口转发共用同一个连接。
//!
//! ```no_run
//! use plinth_editor::{Workspace, git::Git, shell::Cancel};
//! use plinth_editor::ssh::{self, Abort, Client, Resolved};
//! use std::path::Path;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let client = Client::from_dir(Path::new("target/remote-server"))?;
//! let (host, path) = ssh::parse_destination("devbox:2222:~/project").ok_or("invalid host")?;
//! let result = client.open(&host, path, &Abort::default(), &|_| {});
//! let inspect = || -> Result<(), Box<dyn std::error::Error>> {
//!     if let Resolved::Folder(root) = result? {
//!         let workspace = Workspace::open(&root)?;
//!         let status = Git::remote().status(&root, &Cancel::default())?;
//!         println!("{} rows, {} changes", workspace.rows().len(), status.entries.len());
//!     }
//!     Ok(())
//! };
//! let inspected = inspect();
//! ssh::disconnect(&host);
//! inspected
//! # }
//! ```

mod config;
mod mounts;
mod ports;

pub use config::{config_hosts, hosts_from, parse_destination, ssh_config};
pub use mounts::local_folder;
pub use plinth_backend::remote::{
    PortForward, forward_manual, forward_port, port_forwards, stop_port_forward, stop_port_forwards,
};
pub use ports::Loopback;

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError, TryLockError, Weak};
use std::time::Duration;

pub use plinth_backend::Target;
use plinth_backend::remote::{self, Connection, Deploy, Exec, Program, Ssh};
pub use plinth_backend::remote::{Abort, ConnectError, Stage};
use sha2::{Digest, Sha256};

use crate::git::{ASKPASS_ENDPOINT, Askpass};

/// 路径为虚拟路径。文件和不存在的路径保留各自的语义，由调用方决定是否打开父目录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// 实际存在的目录。
    Folder(PathBuf),
    /// 普通文件。
    File(PathBuf),
    /// 路径不存在时给出主目录和最近可用的父目录。
    Missing {
        /// 远端用户的主目录。
        home: PathBuf,
        /// 解析后的目标路径。
        wanted: PathBuf,
        /// 存在的最近一级目录。
        nearest: PathBuf,
    },
}

/// SSH 客户端。默认使用 OpenSSH 的主机配置和批处理模式。交互认证须显式提供 askpass 程序。
#[derive(Clone)]
pub struct Client {
    /// 可用服务程序与远端安装目录。
    pub deploy: Deploy,
    /// 使用调用方提供的交互认证通道，缺省时仅使用批处理认证。
    pub askpass: Option<Askpass>,
}

const SYSTEMS: [&str; 6] = [
    "Linux-x86_64",
    "Linux-aarch64",
    "Darwin-arm64",
    "Darwin-x86_64",
    "Windows-x86_64",
    "Windows-aarch64",
];

impl Client {
    /// 从明确指定的本地目录构造部署清单。读入后同一摘要对应的字节不随磁盘变化。
    ///
    /// # Errors
    /// 目录无可用程序、程序为空或读取失败。
    pub fn from_dir(dir: &Path) -> io::Result<Self> {
        plinth_backend::ensure_local(dir)?;
        let mut programs = Vec::new();
        for system in SYSTEMS {
            let path = dir.join(format!("plinth-server-{system}"));
            let bytes = match plinth_backend::fs::read(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            if bytes.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    path.display().to_string(),
                ));
            }
            let digest = format!("{:x}", Sha256::digest(&bytes));
            programs.push(Program::with_content(system.to_owned(), digest, bytes));
        }
        if programs.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no plinth-server binaries in {}", dir.display()),
            ));
        }
        Ok(Self {
            deploy: Deploy {
                dir: String::new(),
                programs,
            },
            askpass: None,
        })
    }

    /// 连接并解析路径。并发请求复用同一条连接，已有连接在请求时中断则重新连接一次。
    /// 仅重试无副作用的路径解析。进度回调在调用线程上运行。
    ///
    /// # Errors
    /// 登录、部署或解析失败，或者被调用方取消。
    pub fn open(
        &self,
        target: &Target,
        path: &str,
        abort: &Abort,
        report: &dyn Fn(Stage),
    ) -> Result<Resolved, ConnectError> {
        let turn = turn(target);
        let _held = loop {
            if abort.is_aborted() {
                return Err(ConnectError::Aborted);
            }
            match turn.try_lock() {
                Ok(held) => break held,
                Err(TryLockError::Poisoned(held)) => break held.into_inner(),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        if remote::is_connected(target) {
            match resolve(target, path, abort) {
                Err(ConnectError::Io(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::BrokenPipe | io::ErrorKind::NotConnected
                    ) => {}
                result => return result,
            }
        }
        let connection = self.connect(target, abort, report)?;
        if abort.is_aborted() {
            return Err(ConnectError::Aborted);
        }
        crate::remote_env::forget_host(target);
        remote::register(target.clone(), connection);
        resolve(target, path, abort)
    }

    /// 建立独立连接，不登记到共享表。可在登记前配置断线和无响应回调。
    ///
    /// # Errors
    /// SSH 启动、服务部署或协议握手失败，或操作已取消。
    pub fn connect(
        &self,
        target: &Target,
        abort: &Abort,
        report: &dyn Fn(Stage),
    ) -> Result<Connection, ConnectError> {
        if abort.is_aborted() {
            return Err(ConnectError::Aborted);
        }
        let options = Ssh {
            batch: self.askpass.is_none(),
            ..Ssh::filling(target)
        };
        let prepare = |mut command: Command| {
            if let Some(ask) = &self.askpass {
                command
                    .env("SSH_ASKPASS", &ask.program)
                    .env("SSH_ASKPASS_REQUIRE", "force")
                    .env(ASKPASS_ENDPOINT, &ask.endpoint);
            }
            command
        };
        let command = self.deploy.ssh_command(target, options)?;
        match Connection::deploy_reporting(prepare(command), &self.deploy, abort, report) {
            Err(ConnectError::Windows(shell)) if !abort.is_aborted() => {
                let command = self.deploy.windows_ssh_command(target, options)?;
                Connection::deploy_windows(prepare(command), &self.deploy, shell, abort, report)
            }
            other => other,
        }
    }
}

// 锁只在连接过程中持有，不阻塞其他主机，也不为曾经用过的主机永久保留锁。
static TURNS: Mutex<Vec<(Target, Weak<Mutex<()>>)>> = Mutex::new(Vec::new());

fn turn(target: &Target) -> Arc<Mutex<()>> {
    let mut connecting = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    connecting.retain(|(_, lock)| lock.strong_count() != 0);
    if let Some(held) = connecting
        .iter()
        .find(|(host, _)| host == target)
        .and_then(|(_, lock)| lock.upgrade())
    {
        return held;
    }
    let held = Arc::default();
    connecting.push((target.clone(), Arc::downgrade(&held)));
    held
}

/// 断开连接、停止转发并清除远端环境缓存。
pub fn disconnect(target: &Target) {
    remote::disconnect(target);
    crate::remote_env::forget_host(target);
}

/// 经已登记的连接解析主目录、相对路径或绝对路径。路径作为单个参数传给服务进程。
///
/// # Errors
/// 连接不可用、操作取消或服务端未按约定返回路径。
pub fn resolve(target: &Target, path: &str, abort: &Abort) -> Result<Resolved, ConnectError> {
    if abort.is_aborted() {
        return Err(ConnectError::Aborted);
    }
    let cmd = Exec::this_server().arg("resolve").arg(path).limit(1 << 20);
    let result = remote::exec(&plinth_backend::virtual_path(target, b"/"), &cmd, &|| {
        abort.is_aborted()
    });
    if abort.is_aborted() {
        return Err(ConnectError::Aborted);
    }
    let output = result?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid remote path response");
    let text = output.stdout.strip_suffix(b"\n").ok_or_else(invalid);
    let virtual_path = |value: &[u8]| {
        if !value.starts_with(b"/")
            || value.contains(&0)
            || value.split(|&b| b == b'/').any(|s| s == b"..")
        {
            return Err(invalid());
        }
        Ok(plinth_backend::virtual_path(target, value))
    };
    Ok(match output.code {
        Some(0) => Resolved::Folder(virtual_path(text?)?),
        Some(4) => Resolved::File(virtual_path(text?)?),
        Some(3) => {
            let mut lines = text?.split(|&b| b == b'\n');
            let mut next = || virtual_path(lines.next().ok_or_else(invalid)?);
            let missing = Resolved::Missing {
                home: next()?,
                wanted: next()?,
                nearest: next()?,
            };
            if lines.next().is_some() {
                return Err(invalid().into());
            }
            missing
        }
        _ => {
            return Err(ConnectError::Failed(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ));
        }
    })
}

#[cfg(all(test, unix))]
mod tests;
