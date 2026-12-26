//! 运行外部程序的测试：大输入输出不会死锁、超时与取消会终止整个进程组、遗留的子进程不阻塞
//! 返回、输出超过上限即停止。

use super::*;
use crate::test_util::scratch;

fn sh(script: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script]).stderr(Stdio::piped());
    command
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// 进程是否在 1 秒内消失：被终止的进程需要等系统回收，每 20 毫秒检查一次，最多 50 次。
fn gone(pid: &str) -> bool {
    (0..50).any(|_| {
        thread::sleep(Duration::from_millis(20));
        !alive(pid)
    })
}

#[test]
fn large_input_and_output_do_not_deadlock() {
    let input = "0123456789\n".repeat(1 << 20);
    let output = run(
        &mut sh("cat"),
        input.clone().into_bytes(),
        Duration::from_secs(20),
        &Cancel::default(),
    )
    .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), input.len());

    let output = run(
        &mut sh("echo oops >&2; exit 3"),
        Vec::new(),
        Duration::from_secs(5),
        &Cancel::default(),
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stderr, b"oops\n");
}

#[test]
fn timeouts_kill_the_whole_group() {
    let dir = scratch("timeout");
    let pid = dir.join("pid");
    let script = format!("sleep 30 & echo $! > '{}'; wait", pid.display());
    let started = Instant::now();
    let result = run(
        &mut sh(&script),
        Vec::new(),
        Duration::from_millis(300),
        &Cancel::default(),
    );
    assert!(matches!(result, Err(RunError::Timeout)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(
        gone(&std::fs::read_to_string(&pid).unwrap()),
        "孙进程也要杀掉"
    );
}

#[test]
fn cancel_stops_a_running_program() {
    let cancel = Cancel::default();
    let canceller = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        canceller.cancel();
    });
    let started = Instant::now();
    let result = run(
        &mut sh("sleep 30"),
        Vec::new(),
        Duration::from_secs(20),
        &cancel,
    );
    assert!(matches!(result, Err(RunError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));

    // 启动之前就已取消：程序启动后立即被终止，结果为 `Cancelled`。
    let cancel = Cancel::default();
    cancel.cancel();
    let result = run(
        &mut sh("sleep 30"),
        Vec::new(),
        Duration::from_secs(20),
        &cancel,
    );
    assert!(matches!(result, Err(RunError::Cancelled)), "{result:?}");
}

#[test]
fn incomplete_output_is_not_a_successful_file_list() {
    struct FailedPipe;
    impl Read for FailedPipe {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("pipe failed"))
        }
    }

    let pipe = b"notes.md\0".as_slice().chain(FailedPipe);
    let result = read_capped(pipe, None, 1024);
    assert!(matches!(result, Err(RunError::Spawn(error)) if error.kind() == io::ErrorKind::Other));
}

#[test]
fn capture_local_respects_the_callers_stdout_limit() {
    let capture = |limit| capture_local(&mut sh("printf abc"), Duration::from_secs(5), limit);
    assert_eq!(capture(3).unwrap().stdout, b"abc");
    assert!(matches!(capture(2), Err(RunError::TooLarge)));
}
