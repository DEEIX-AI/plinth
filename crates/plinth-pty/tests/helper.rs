//! `plinth-pty` 的端到端测试：启动真正的 `plinth-pty`，通过协议让它在伪终端里运行真实程序，
//! 再按帧还原屏幕。

#![cfg(unix)]

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::{Client, SIZE, WAIT};
use plinth_pty::protocol::{FromHelper, Line, Size, ToHelper};

#[test]
fn runs_a_program_and_reports_its_exit_code() {
    let mut c = Client::start();
    c.spawn(
        1,
        "/bin/sh",
        &["-c", r"printf 'hi\033[31mred\033[0m'; exit 3"],
    );
    assert_eq!(c.until_exit_showing(|t| t == "hired"), 3);
    assert_eq!(
        c.screen[0].runs[1].style.fg,
        plinth_pty::protocol::Color::Indexed(1)
    );
}

#[test]
fn input_reaches_the_program_and_echoes() {
    let mut c = Client::start();
    c.spawn(1, "cat", &[]);
    c.send(ToHelper::Input {
        tab: 1,
        bytes: b"hello\r".to_vec(),
        rest: 0,
    });
    c.until_text("hello\nhello");
    c.send(ToHelper::Input {
        tab: 1,
        bytes: vec![4],
        rest: 0,
    });
    assert_eq!(c.until_exit(), 0);
}

#[test]
fn resizing_reaches_the_program() {
    let mut c = Client::start();
    c.spawn(1, "/bin/sh", &["-c", "stty size; read x; stty size"]);
    c.until_text("6 40");
    c.send(ToHelper::Resize {
        tab: 1,
        size: Size {
            cols: 50,
            rows: 8,
            ..SIZE
        },
    });
    c.send(ToHelper::Input {
        tab: 1,
        bytes: b"\r".to_vec(),
        rest: 0,
    });
    c.until_text("8 50");
}

/// 回归：关闭标签时 SIGHUP、SIGKILL 曾只发给 shell 及其进程组，开启了作业控制的前台程序
/// 在自己的进程组里收不到；忽略 SIGHUP 的程序在 shell 退出后成为孤儿并一直运行。
#[test]
fn closing_a_tab_also_ends_a_foreground_job_that_ignores_hangup() {
    let mut c = Client::start();
    let job = r#"$SIG{HUP} = "IGNORE"; $| = 1; print "$$\n"; sleep 100"#;
    c.spawn(1, "/bin/sh", &["-c", &format!("set -m; perl -e '{job}'")]);
    // 系统没有安装环境中指定的区域设置时 perl 会先输出警告，进程号在最后一行。
    let last = |c: &Client| c.text().trim().lines().last().map(str::to_owned);
    c.until(|c, _| last(c).is_some_and(|l| l.parse::<i32>().is_ok()));
    let pid: i32 = last(&c).unwrap().parse().unwrap();

    c.send(ToHelper::Close { tab: 1 });
    // 挂断之后过一段时间才发 SIGKILL；辅助进程要等它们全部退出才结束。
    let deadline = Instant::now() + WAIT + Duration::from_secs(2);
    let status = loop {
        if let Some(status) = c.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "辅助进程没有退出");
        thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success());
    assert!(!alive(pid), "忽略 SIGHUP 的前台作业还活着");
}

#[test]
fn history_comes_back_on_request() {
    let mut c = Client::start();
    c.spawn(
        1,
        "/bin/sh",
        &["-c", "for i in 1 2 3 4 5 6 7 8 9 10; do echo line$i; done"],
    );
    c.until_exit();
    c.send(ToHelper::History {
        tab: 1,
        id: 42,
        start: 0,
        end: 100,
    });
    let message = c.until(|_, m| matches!(m, FromHelper::History { .. }));
    let FromHelper::History {
        id, start, lines, ..
    } = message
    else {
        unreachable!()
    };
    assert_eq!((id, start), (42, 0));
    let text: Vec<&str> = lines.iter().map(Line::trimmed).collect();
    assert_eq!(text, ["line1", "line2", "line3", "line4", "line5"]);
}

fn alive(pid: i32) -> bool {
    // 进程退出后可能留下僵尸进程（父进程是 sh 时由它回收）；kill(pid, 0) 返回失败说明进程
    // 已不存在。检查进程是否存在只能用 libc。
    #[allow(unsafe_code, reason = "calls native POSIX PTY FFI")]
    // SAFETY: 信号 0 只检查进程在不在，不发信号。
    let result = unsafe { libc::kill(pid, 0) };
    result == 0
}
