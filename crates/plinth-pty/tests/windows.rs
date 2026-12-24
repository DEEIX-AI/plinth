//! Windows 的端到端测试：启动真正的 `plinth-pty` 在 ConPTY 中运行 `cmd.exe`，按帧还原屏幕。

#![allow(unsafe_code, reason = "calls native Windows FFI")] // 查询是否运行在 Wine 中
#![cfg(windows)]

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{Client, SIZE, WAIT};
use plinth_pty::protocol::ToHelper;

/// 是否运行在 Wine 中。
///
/// Wine 的伪终端不转发程序的输出，这些测试需要在真实的 Windows 上运行。
fn under_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    // SAFETY: 两个参数都是以 NUL 结尾的字符串常量，在整个调用期间有效；只查询模块句柄和
    // 函数地址，不调用找到的函数。
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        !ntdll.is_null() && GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

/// 运行在 Wine 中时输出提示并返回 `true`。
fn skip_under_wine() -> bool {
    let wine = under_wine();
    if wine {
        eprintln!("跳过：Wine 的伪终端不转发程序的输出，需要在 Windows 上运行");
    }
    wine
}

/// 在标签 1 里用测试进程的完整环境启动 `program`。
///
/// [`Client::spawn`] 只给最小的环境：`PATH` 查不到系统程序，`ping`、PowerShell 也无法初始化。
fn spawn_with_full_env(c: &mut Client, program: &str, args: &[&str]) {
    c.send(ToHelper::Spawn {
        tab: 1,
        program: Some(program.into()),
        args: args.iter().map(|arg| arg.as_bytes().to_vec()).collect(),
        login: false,
        cwd: b"/".to_vec(),
        env: std::env::vars()
            .map(|(k, v)| (k.into_bytes(), v.into_bytes()))
            .collect(),
        scrollback: 100,
        size: SIZE,
        integration: None,
        banner: Vec::new(),
    });
}

/// 系统 `cmd.exe` 的路径。
fn cmd() -> String {
    std::env::var("COMSPEC").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into())
}

/// `plinth-pty` 旁边有发布的 `conpty.dll` 和 `OpenConsole.exe` 时，控制台运行在这个程序中。
///
/// 这两个文件不随 `cargo` 构建，由 CI 用 `release/windows/conpty.ps1` 放好后单独运行本测试。
#[test]
fn the_bundled_console_host_runs_when_it_is_present() {
    let dir = Path::new(env!("CARGO_BIN_EXE_plinth-pty"))
        .parent()
        .unwrap();
    let host = dir.join("OpenConsole.exe");
    if skip_under_wine() {
        return;
    }
    if !host.is_file() || !dir.join("conpty.dll").is_file() {
        eprintln!("跳过：plinth-pty 旁边没有 conpty.dll 和 OpenConsole.exe");
        return;
    }
    let script = format!(
        "if (Get-Process OpenConsole | Where-Object Path -eq '{}') {{ 'found' }} else {{ exit 4 }}",
        host.display()
    );
    let mut c = Client::start();
    spawn_with_full_env(
        &mut c,
        "powershell.exe",
        &["-NoProfile", "-Command", &script],
    );
    assert_eq!(c.until_exit_showing(|t| t.contains("found")), 0);
}

#[test]
fn a_program_runs_in_a_pseudo_console_and_reports_its_exit_code() {
    if skip_under_wine() {
        return;
    }
    let mut c = Client::start();
    c.spawn(1, &cmd(), &["/c", "echo hello from conpty& exit 3"]);
    assert_eq!(c.until_exit_showing(|t| t.contains("hello from conpty")), 3);
}

#[test]
fn a_native_shell_receives_the_project_python_environment() {
    if skip_under_wine() {
        return;
    }
    let root = std::env::temp_dir().join(format!("plinth-python-native-{}", std::process::id()));
    let venv = root.join(".venv");
    std::fs::create_dir_all(venv.join("Scripts")).unwrap();
    std::fs::write(venv.join("pyvenv.cfg"), "home = C:\\Python\n").unwrap();
    std::fs::write(venv.join("Scripts/python.exe"), []).unwrap();
    std::fs::write(
        venv.join("Scripts/Activate.ps1"),
        "Write-Output PROJECT_SCRIPT_EXECUTED",
    )
    .unwrap();
    let env = std::env::vars()
        .filter(|(key, _)| {
            !["VIRTUAL_ENV", "CONDA_PREFIX", "PYTHONHOME"]
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
        })
        .map(|(key, value)| (key.into_bytes(), value.into_bytes()))
        .collect();
    let mut c = Client::start();
    c.send(ToHelper::Spawn {
        tab: 1,
        program: Some(cmd().into_bytes()),
        args: Vec::new(),
        login: false,
        cwd: root.to_str().unwrap().as_bytes().to_vec(),
        env,
        scrollback: 100,
        size: plinth_pty::protocol::Size {
            cols: 240,
            rows: 20,
            width: 1920,
            height: 320,
        },
        integration: Some(root.join("shell").to_str().unwrap().as_bytes().to_vec()),
        banner: Vec::new(),
    });
    c.send(ToHelper::Input {
        tab: 1,
        bytes: b"echo env=%VIRTUAL_ENV%& where python& exit\r".to_vec(),
        rest: 0,
    });
    let expected = format!("env={}", venv.display());
    // 临时目录在环境变量中可以是 8.3 短名，`where` 输出的是长名：只比较与上级目录的写法无关的
    // 末尾部分。
    let folder = root.file_name().unwrap().to_str().unwrap();
    let python = format!(r"{folder}\.venv\Scripts\python.exe");
    assert_eq!(
        c.until_exit_showing(|text| text.contains(&expected) && text.contains(&python)),
        0
    );
    assert!(!c.text().contains("PROJECT_SCRIPT_EXECUTED"));
    drop(c);
    std::fs::remove_dir_all(root).unwrap();
}

/// 等到辅助进程退出，返回退出状态。
fn until_helper_exits(c: &mut Client) -> std::process::ExitStatus {
    let deadline = Instant::now() + WAIT + Duration::from_secs(2);
    loop {
        if let Some(status) = c.child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "辅助进程没有退出");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 关闭标签：伪终端随之关闭，其中的程序以及它启动的程序一同结束，辅助进程随后退出。
#[test]
fn closing_a_tab_ends_everything_in_it() {
    if skip_under_wine() {
        return;
    }
    let mut c = Client::start();
    // `cmd` 中再启动一个等待输入的 `cmd`：关闭标签时两层都要结束。
    c.spawn(1, &cmd(), &["/q", "/k", "cmd /q /k"]);
    c.send(ToHelper::Input {
        tab: 1,
        bytes: b"echo ready\r".to_vec(),
        rest: 0,
    });
    c.until_text("ready");
    c.send(ToHelper::Close { tab: 1 });
    assert!(until_helper_exits(&mut c).success());
}
