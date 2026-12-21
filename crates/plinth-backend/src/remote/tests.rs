//! 连接的登记与取用、界面线程的限制，以及 `ssh` 命令的组成。

use super::*;

#[test]
fn the_ssh_command_passes_the_program_as_one_quoted_word() {
    let target = Target::new("alice@devbox").unwrap();
    let command = ssh_command(
        &target,
        "/home/alice/.plinth-server/it's here/plinth-server",
        Ssh::default(),
    );
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(command.get_program(), "ssh");
    assert_eq!(
        args,
        [
            "-T",
            "-o",
            "RemoteCommand=none",
            "alice@devbox",
            "--",
            r"'/home/alice/.plinth-server/it'\''s here/plinth-server'",
        ]
    );
    // 端口由 `-p` 给出，主机参数中不含端口。
    let with_port = Target::new("alice@devbox:22022").unwrap();
    let command = ssh_command(&with_port, "server", Ssh::default());
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(args[3..], ["-p", "22022", "alice@devbox", "--", "'server'"]);
    // IPv6 地址作为主机参数时不带方括号。
    let ipv6 = Target::new("root@[2001:db8::1]:22022").unwrap();
    let command = ssh_command(&ipv6, "server", Ssh::default());
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(
        args[3..],
        ["-p", "22022", "root@2001:db8::1", "--", "'server'"]
    );
    // 不向用户提问的选项写在主机之前：主机之后的参数属于远端的命令。
    let options = Ssh {
        batch: true,
        keep_alive: true,
        connect_timeout: true,
        share: false,
    };
    let command = ssh_command(&target, "server", options);
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(
        args,
        [
            "-T",
            "-o",
            "RemoteCommand=none",
            "-o",
            "BatchMode=yes",
            "-o",
            "ServerAliveInterval=60",
            "-o",
            "ConnectTimeout=15",
            "alice@devbox",
            "--",
            "'server'"
        ]
    );
}

/// 读取配置的命令有时限：没有结束的进程被结束，按读不到处理。
#[cfg(unix)]
#[test]
fn a_command_that_outlives_its_limit_is_stopped() {
    let sh = |script: &str| {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]).stdin(Stdio::null());
        command
    };
    let limit = Duration::from_secs(5);
    assert_eq!(output_within(&mut sh("echo hi"), limit).unwrap(), b"hi\n");
    assert_eq!(output_within(&mut sh("echo hi; exit 3"), limit), None);
    let started = Instant::now();
    let brief = Duration::from_millis(100);
    assert_eq!(output_within(&mut sh("exec sleep 30"), brief), None);
    assert!(started.elapsed() < limit);
}

#[cfg(unix)]
#[test]
fn remote_commit_legacy_peer_never_receives_an_unconditional_overwrite() {
    use std::os::unix::ffi::OsStrExt;
    let dir = crate::test_scratch("plinth-save", "legacy");
    let local = dir.join("note.md");
    std::fs::write(&local, b"original").unwrap();
    let (mut input, to_peer) = io::pipe().unwrap();
    let (from_peer, mut output) = io::pipe().unwrap();
    let other = local.clone();
    let peer = thread::spawn(move || {
        while let Some(frame) = wire::read_frame(&mut input).unwrap() {
            let (kind, body) = match frame.kind {
                kind::HELLO => (kind::OK, frame.payload),
                kind::SAVE_BEGIN | kind::SAVE_DATA => continue,
                kind::SAVE_END => {
                    if frame.payload == [1] {
                        std::fs::write(&other, b"mine").unwrap();
                    }
                    (
                        kind::OK,
                        wire::write_metadata(
                            Writer::default().u8(kind::SAVED),
                            &crate::fs::metadata(&other).unwrap(),
                        )
                        .finish(),
                    )
                }
                _ => (
                    kind::ERROR,
                    wire::encode_error(&io::Error::new(
                        io::ErrorKind::Unsupported,
                        "unknown request",
                    )),
                ),
            };
            wire::write_frame(&mut output, kind, frame.id, &body).unwrap();
        }
    });
    let target = Target::new("legacy-save").unwrap();
    register(
        target.clone(),
        Connection::over(from_peer, to_peer).unwrap(),
    );
    let path = crate::virtual_path(&target, local.as_os_str().as_bytes());
    let result = crate::fs::save(path, &Default::default(), |out| out.write_all(b"mine"));
    disconnect(&target);
    peer.join().unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), b"original");
    assert!(matches!(result,Err(SaveError::Io(e)) if e.kind()==io::ErrorKind::Unsupported));
}

#[cfg(unix)]
#[test]
fn remote_commit_lost_receipt_is_explicitly_unconfirmed_and_not_replayed() {
    use std::os::unix::ffi::OsStrExt;
    let dir = crate::test_scratch("plinth-save", "lost-receipt");
    let local = dir.join("note.md");
    std::fs::write(&local, b"original").unwrap();
    let (requests, to_server) = io::pipe().unwrap();
    let (mut responses, from_server) = io::pipe().unwrap();
    let (replies, mut to_client) = io::pipe().unwrap();
    let server = thread::spawn(move || serve(requests, from_server));
    let forward = thread::spawn(move || {
        while let Some(frame) = wire::read_frame(&mut responses).unwrap() {
            if frame.kind == kind::OK
                && frame.payload.first() == Some(&kind::SAVED)
                && frame.payload.len() > 4
            {
                break; // 服务器已落盘，丢弃最终回执。
            }
            wire::write_frame(&mut to_client, frame.kind, frame.id, &frame.payload).unwrap();
        }
    });
    let target = Target::new("lost-save-reply").unwrap();
    register(
        target.clone(),
        Connection::over(replies, to_server).unwrap(),
    );
    let path = crate::virtual_path(&target, local.as_os_str().as_bytes());
    let error =
        crate::fs::save(&path, &Default::default(), |out| out.write_all(b"mine")).unwrap_err();
    disconnect(&target);
    forward.join().unwrap();
    server.join().unwrap().unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), b"mine");
    assert!(matches!(error, SaveError::Unconfirmed(_)), "{error}");
}

#[cfg(unix)]
#[test]
fn remote_commit_uses_the_client_original_not_a_new_snapshot_at_upload() {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt;
    let dir = crate::test_scratch("plinth-save", "expected-version");
    let local = dir.join("note.md");
    std::fs::write(&local, b"original").unwrap();
    let expected = crate::fs::symlink_metadata(&local).unwrap();
    let stamp = local.metadata().unwrap().modified().unwrap();
    let (requests, to_server) = io::pipe().unwrap();
    let (replies, from_server) = io::pipe().unwrap();
    let server = thread::spawn(move || serve(requests, from_server));
    let target = Target::new("expected-version").unwrap();
    register(
        target.clone(),
        Connection::over(replies, to_server).unwrap(),
    );
    let path = crate::virtual_path(&target, local.as_os_str().as_bytes());
    std::fs::write(&local, b"external").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&local)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert_eq!(crate::fs::symlink_metadata(&local).unwrap(), expected);
    let options = crate::fs::SaveOptions {
        remote_version: Some((expected, Sha256::digest(b"original").into())),
        ..Default::default()
    };
    let result = crate::fs::save(&path, &options, |out| out.write_all(b"mine"));
    assert!(matches!(result, Err(SaveError::Changed)));
    assert_eq!(std::fs::read(&local).unwrap(), b"external");
    // 在提交意图发出前断开，服务端必须丢弃已经收到的分段。
    let options = crate::fs::SaveOptions {
        before_publish: Some(&|_| {
            connection(&target)?.link.close();
            Ok(())
        }),
        ..Default::default()
    };
    let result = crate::fs::save(&path, &options, |out| out.write_all(b"not committed"));
    assert!(matches!(result,Err(SaveError::Io(e)) if e.kind()==io::ErrorKind::BrokenPipe));
    disconnect(&target);
    server.join().unwrap().unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), b"external");
}
