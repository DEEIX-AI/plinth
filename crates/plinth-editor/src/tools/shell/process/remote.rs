//! 经 SSH 连接运行命令，只转发显式指定的环境变量。
use super::*;
use std::path::Path;

/// 把 `command` 的程序、参数和显式设置的环境变量换成在远端运行的命令，标准输入为 `input`。
///
/// 调用方不能把本机的环境整个设置到 `command` 上再交到这里：那样本机的变量会发到远端。
pub(super) fn remote_exec(command: &Command, input: Vec<u8>) -> plinth_backend::remote::Exec {
    let mut exec =
        plinth_backend::remote::Exec::new(command.get_program().as_encoded_bytes()).stdin(input);
    for arg in command.get_args() {
        exec = exec.arg(arg.as_encoded_bytes());
    }
    // 值为 `None` 的是要从环境中移除的变量：本机的环境原本就不传递，无需处理。本机的 askpass
    // 程序和它的端点在远端没有意义，不传：远端的输入请求另经连接转回（见 `Askpass`）。
    for (name, value) in command.get_envs() {
        if let Some(value) = value.filter(|_| !ASKPASS_VARS.iter().any(|var| name == *var)) {
            exec = exec.env(name.as_encoded_bytes(), value.as_encoded_bytes());
        }
    }
    exec
}

/// 为本机的 `git` 设置 askpass 程序的各个环境变量，见 `Git::ask_through`。
const ASKPASS_VARS: [&str; 4] = [
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "SSH_ASKPASS_REQUIRE",
    crate::git::ASKPASS_ENDPOINT,
];

/// `command` 上设置的本机 askpass 程序及其端点：远端运行的命令需要用户输入时，由它在本机
/// 询问用户。
struct Askpass {
    program: std::ffi::OsString,
    endpoint: std::ffi::OsString,
}

impl Askpass {
    /// 取出 `command` 上设置的 askpass 程序；没有设置时返回 `None`。
    fn of(command: &Command) -> Option<Self> {
        let value = |wanted: &str| {
            let found = command.get_envs().find(|(name, _)| *name == wanted)?;
            found.1.map(std::ffi::OsStr::to_os_string)
        };
        Some(Self {
            program: value("GIT_ASKPASS")?,
            endpoint: value(crate::git::ASKPASS_ENDPOINT)?,
        })
    }

    /// 运行本机的 askpass 程序回答远端的一次提问，方式与 `git` 运行它相同：提示作为参数，
    /// 答复取自标准输出；用户取消（程序以失败状态退出）时返回 `None`。
    fn answer(&self, ask: &plinth_backend::remote::Ask) -> Option<Vec<u8>> {
        let mut program = Command::new(&self.program);
        program
            .arg(String::from_utf8_lossy(&ask.prompt).as_ref())
            .env(crate::git::ASKPASS_ENDPOINT, &self.endpoint)
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        // Windows 上图形程序启动命令行工具时默认弹出控制台窗口：`CREATE_NO_WINDOW`
        // （0x0800_0000）使其不创建窗口。
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut program, 0x0800_0000);
        if !ask.mode.is_empty() {
            program.env(
                "SSH_ASKPASS_PROMPT",
                String::from_utf8_lossy(&ask.mode).as_ref(),
            );
        }
        let output = program
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        let mut reply = output.stdout;
        if reply.last() == Some(&b'\n') {
            reply.pop();
        }
        Some(reply)
    }
}

/// 在目录 `dir` 所在的远端主机上运行 `command`，以 `dir` 为工作目录。
///
/// 传给远端的是 `command` 的程序、参数和显式设置的环境变量；本机的环境不传递，命令继承远端
/// 服务进程的环境。超时和取消由远端强制结束命令（连同它启动的子进程）。输出超过
/// [`MAX_OUTPUT`] 时结束命令，不继续接收。
pub(super) fn run_remote(
    command: &Command,
    dir: &Path,
    input: Vec<u8>,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<Output, RunError> {
    use plinth_backend::remote;

    let mut exec = remote_exec(command, input).limit(MAX_OUTPUT);
    let askpass = Askpass::of(command);
    if askpass.is_some() {
        exec = exec.asking();
    }
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let deadline = Instant::now() + timeout;
    let stop = || cancel.is_cancelled() || Instant::now() >= deadline;
    let answer = |ask: &remote::Ask| askpass.as_ref().and_then(|askpass| askpass.answer(ask));
    let output = match remote::exec_asking(dir, &exec, &stop, &answer) {
        Ok(output) => output,
        Err(_) if cancel.is_cancelled() => return Err(RunError::Cancelled),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(RunError::Timeout),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => return Err(RunError::TooLarge),
        Err(e) => return Err(RunError::Spawn(e)),
    };
    Ok(Output {
        status: exit_status(output.code),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}

/// 把远端命令的退出码换成本机的退出状态；被信号结束（没有退出码）时是一个表示失败的状态。
fn exit_status(code: Option<i32>) -> ExitStatus {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        // 等待状态的低 7 位是结束进程的信号，为 0 时第 8 到 15 位是退出码。
        ExitStatus::from_raw(code.map_or(libc::SIGKILL, |code| (code & 0xFF) << 8))
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::ExitStatusExt;
        ExitStatus::from_raw(code.map_or(1, i32::cast_unsigned))
    }
}
