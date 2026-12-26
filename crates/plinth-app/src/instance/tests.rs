//! 单实例转交的测试：消息编解码与版本兼容、套接字路径、规范路径与目录权限。

use super::*;

fn target(path: &str, line: Option<usize>, col: Option<usize>) -> Target {
    Target {
        path: PathBuf::from(path),
        line,
        col,
    }
}

#[test]
fn windows_pipe_identity_follows_the_runtime_directory() {
    let pipe = app_pipe_name().unwrap();
    assert_eq!(app_pipe_name().unwrap(), pipe);
    // 测试线程各有独立的 PLINTH_DATA_ROOT，用户名和可执行文件保持不变。
    let other = std::thread::spawn(|| app_pipe_name().unwrap())
        .join()
        .unwrap();
    assert_ne!(pipe, other);
    assert_eq!(
        path_tag(Path::new(r"C:\Data")),
        path_tag(Path::new(r"c:\data"))
    );
}

#[test]
fn messages_round_trip() {
    let targets = vec![
        target("/p/a b.rs", Some(9), Some(2)),
        target("/p/中文:名字.txt", None, None),
        target("/p", None, None),
    ];
    let launch = |targets: &[Target], token: Option<&str>| Launch {
        targets: targets.to_vec(),
        token: token.map(str::to_owned),
    };
    assert_eq!(
        decode(&encode(&targets, None)),
        Some(launch(&targets, None))
    );
    assert_eq!(decode(&encode(&[], None)), Some(Launch::default()));
    let token = "plinth-1234_TIME5678";
    assert_eq!(
        decode(&encode(&targets, Some(token))),
        Some(launch(&targets, Some(token)))
    );
    assert_eq!(
        decode(&encode(&[], Some(token))),
        Some(launch(&[], Some(token)))
    );
    // 没有令牌时发第 1 版消息，较早版本的 plinth 也能收下。
    assert!(encode(&targets, None).starts_with(HELLO.as_bytes()));
    // 不合法的令牌不写入消息。
    for bad in ["", "a\nb", "a\0b"] {
        assert_eq!(
            encode(&targets, Some(bad)),
            encode(&targets, None),
            "{bad:?}"
        );
    }
    assert_eq!(decode(b"plinth-open 2\n"), None);
    assert_eq!(decode(b"plinth-open 2\ntoken"), None);
    assert_eq!(decode(b"plinth-open 1\n/p\0x\0\0"), None);
    assert_eq!(decode(b"plinth-open 3\n"), None);
}

#[cfg(unix)]
#[test]
fn only_private_runtime_dirs_are_used() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("plinth-runtime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o700);
    assert!(private_dir(&dir));
    // 别人能进的目录（例如大家共用的 /tmp）不用。
    mode(0o755);
    assert!(!private_dir(&dir));
    assert!(!private_dir(Path::new("/tmp")));
    assert!(!private_dir(&dir.join("missing")));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn unix_message_limit_accepts_the_boundary_and_rejects_one_extra_byte() {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    // 两条消息都有完整的路径、行号和列号。只改变字节数，不依赖监听路径或系统目录。
    let limit = imp::MESSAGE_LIMIT as usize;
    for size in [limit, limit + 1] {
        let (mut from, mut to) = UnixStream::pair().unwrap();
        let writer = std::thread::spawn(move || {
            let mut message = HELLO.as_bytes().to_vec();
            message.resize(size - 3, b'a');
            message.extend_from_slice(b"\0\0\0");
            to.write_all(&message).unwrap();
        });
        let launch = imp::read_message(&mut from);
        writer.join().unwrap();
        assert_eq!(launch.is_some(), size == limit, "message size {size}");
    }
}

#[cfg(unix)]
#[test]
fn invalid_listener_address_reports_the_bind_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x".repeat(128));
    let error = imp::Listener::bind_at(path, |_, _| {}).err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}

#[cfg(unix)]
fn private_socket_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    // 隔离同名端点，同时给 Unix 套接字的地址长度留出余量。
    tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")
        .unwrap()
}

#[cfg(unix)]
#[test]
fn listener_preserves_existing_regular_file() {
    let dir = private_socket_dir();
    let path = dir.path().join("app.sock");
    std::fs::write(&path, b"original").unwrap();
    assert!(imp::Listener::bind_at(path.clone(), |_, _| {}).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"original");
}

#[cfg(unix)]
#[test]
fn listener_preserves_existing_symlink() {
    let dir = private_socket_dir();
    let path = dir.path().join("app.sock");
    let target = dir.path().join("note.md");
    std::fs::write(&target, b"original").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    assert!(imp::Listener::bind_at(path.clone(), |_, _| {}).is_err());
    assert_eq!(std::fs::read_link(path).unwrap(), target);
    assert_eq!(std::fs::read(target).unwrap(), b"original");
}

#[cfg(unix)]
#[test]
fn oversized_messages_are_dropped() {
    use std::io::{Read, Write};
    let runtime = private_socket_dir();
    let path = runtime.path().join("app.sock");
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = imp::Listener::bind_at(path.clone(), move |launch: Launch, answer| {
        if answer.send(true).is_ok() {
            let _ = tx.send(launch.targets);
        }
    })
    .unwrap();

    // 回归：消息不限长度时全部读进内存。超过上限的消息不交给界面线程，也不答复。
    let mut stream = std::os::unix::net::UnixStream::connect(&path).unwrap();
    // 前 `MESSAGE_LIMIT + 1` 字节和整条消息都是格式正确的消息，只能靠长度拒绝。
    let mut message = HELLO.as_bytes().to_vec();
    message.resize(imp::MESSAGE_LIMIT as usize + 1 - 3, b'a');
    message.extend_from_slice(b"\0\0\0/b\0\0\0");
    let _ = stream.write_all(&message);
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    assert!(reply.is_empty());
    // 超长消息之后的正常消息仍然收下，且是收到的第一条。
    let targets = vec![target("/p/q", Some(1), None)];
    assert!(imp::forward_to(&path, &targets, None));
    let got = rx.recv_timeout(std::time::Duration::from_secs(2));
    assert_eq!(got, Ok(targets));
    drop(listener);
}

/// 回归：消息不限长度时会全部读进内存；管道上的长度前缀超过上限时不读消息，也不交给界面线程。
#[cfg(windows)]
#[test]
fn oversized_pipe_messages_are_dropped() {
    let message = encode(&[target(r"C:\p", None, None)], None);
    let framed = |length: u64| {
        let mut bytes = length.to_le_bytes().to_vec();
        bytes.extend_from_slice(&message);
        std::io::Cursor::new(bytes)
    };
    let read = |mut bytes| imp::read_message(&mut bytes);
    assert_eq!(read(framed(message.len() as u64)).unwrap().targets.len(), 1);
    assert_eq!(read(framed(imp::MESSAGE_LIMIT + 1)), None);
    assert_eq!(read(framed(message.len() as u64 + 1)), None, "读不全");
}
