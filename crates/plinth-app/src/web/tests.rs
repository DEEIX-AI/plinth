//! `web` 的测试：联网失败的归类，以及错误输出里的用户名和密码不外露。

use super::*;

#[test]
fn credentials_in_addresses_are_hidden() {
    assert_eq!(
        redact("curl: (5) bad proxy http://u:p@proxy.corp:8080/ and https://a@b"),
        "curl: (5) bad proxy http://proxy.corp:8080/ and https://b"
    );
    assert_eq!(redact("mail me at a@b.c"), "mail me at a@b.c");
    assert_eq!(
        redact("see https://github.com/DEEIX-AI/plinth/x?a=b@c"),
        "see https://github.com/DEEIX-AI/plinth/x?a=b@c"
    );
    assert_eq!(
        Failure::from_curl(None, "curl: (3) http://u:p@x", false),
        Failure::Other("curl: (3) http://x".to_owned())
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod http {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    // 一直监听到客户端结束，记录所有连接。即使客户端提前失败或 panic，也不会卡在 accept。
    pub(crate) fn serve<T>(
        respond: impl Fn(&mut TcpStream) + Send,
        client: impl FnOnce(&str) -> T,
    ) -> (T, usize) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        std::thread::scope(|scope| {
            let (done, stop) = std::sync::mpsc::channel::<()>();
            let server = scope.spawn(move || {
                let mut count = 0;
                loop {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            let timeout = Some(Duration::from_secs(5));
                            stream.set_read_timeout(timeout).unwrap();
                            stream.set_write_timeout(timeout).unwrap();
                            count += 1;
                            respond(&mut stream);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            if !matches!(
                                stop.recv_timeout(Duration::from_millis(5)),
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                            ) {
                                break count;
                            }
                        }
                        Err(e) => panic!("accept: {e}"),
                    }
                }
            });
            let result = client(&url);
            drop(done);
            (result, server.join().unwrap())
        })
    }

    fn get(stream: &mut TcpStream, path: &str) {
        use std::io::{BufRead, BufReader};
        let mut lines = BufReader::new(stream).lines().map(Result::unwrap);
        assert!(lines.next().unwrap().starts_with(&format!("GET {path} ")));
        assert!(lines.any(|line| line.is_empty()));
    }

    #[test]
    fn fetch_public_blocks_initial_non_public_targets() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("image");
        for ip in ["127.0.0.1", "169.254.169.254"] {
            assert_eq!(
                fetch_public_to_file(
                    &format!("http://{ip}/a.png"),
                    &dest,
                    1024,
                    Duration::from_secs(5)
                ),
                Err(format!("Blocked non-public IPv4 remote image host: {ip}"))
            );
            assert!(!dest.exists());
        }
    }

    #[test]
    fn fetch_public_revalidates_redirect_before_contacting_target() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("image");
        // 阳性对照使用相同的服务和下载路径，确认第二跳确实能观测到请求。
        for block in [true, false] {
            let ((result, starts), targets) = serve(
                |stream| {
                    get(stream, "/secret");
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret")
                        .unwrap();
                },
                |target| {
                    let location = format!("{target}/secret");
                    serve(
                        |stream| {
                            get(stream, "/start");
                            write!(stream, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 3\r\n\r\nold").unwrap();
                        },
                        |source| {
                            let start = format!("{source}/start");
                            let mut checked = Vec::new();
                            let result = fetch_public_to_file_with(
                                &start,
                                &dest,
                                1024,
                                Duration::from_secs(5),
                                |url, hop, _| {
                                    checked.push((hop, url.to_owned()));
                                    if block && hop != 0 {
                                        plinth_preview::import::validate_remote_image_url_with_dns(
                                            url,
                                        )
                                    } else {
                                        Ok(())
                                    }
                                },
                            );
                            (result, checked, start, location.clone())
                        },
                    )
                },
            );
            let (download, checked, start, target) = result;
            assert_eq!(starts, 1);
            assert_eq!(targets, usize::from(!block));
            assert_eq!(checked, [(0, start), (1, target)]);
            if block {
                assert_eq!(
                    download,
                    Err("Blocked non-public IPv4 remote image host: 127.0.0.1".to_owned())
                );
                assert!(!dest.exists());
            } else {
                download.unwrap();
                assert_eq!(std::fs::read(&dest).unwrap(), b"secret");
            }
        }
    }

    #[test]
    fn failed_memory_download_keeps_an_unowned_file() {
        let mut existing = None;
        let result = read_download(|path| {
            std::fs::write(path, b"other owner").unwrap();
            existing = Some(path.to_owned());
            Err("destination already exists".to_owned())
        });
        assert_eq!(result.unwrap_err(), "destination already exists");
        let path = existing.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"other owner");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn download_never_unlinks_an_existing_destination() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("image");
        std::fs::write(&dest, b"keep").unwrap();
        let (result, requests) = serve(
            |_| panic!("destination collision must prevent the request"),
            |url| fetch_public_to_file_with(url, &dest, 1024, Duration::ZERO, |_, _, _| Ok(())),
        );
        assert_eq!(requests, 0);
        assert_eq!(result, Err("Remote download timed out".to_owned()));
        assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
        let (result, requests) = serve(
            |_| panic!("destination collision must prevent the request"),
            |url| {
                fetch_public_to_file_with(
                    url,
                    &dest,
                    1024,
                    Duration::from_secs(5),
                    |_, _, _| Ok(()),
                )
            },
        );
        assert_eq!(requests, 0);
        assert!(
            result
                .unwrap_err()
                .starts_with("Failed to create download file")
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
    }

    #[test]
    fn invalid_redirects_stop_and_remove_partial_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("image");
        for (header, reason, count) in [
            ("", "Redirect (307) missing Location header", 1),
            // One initial request and at most five redirects.
            ("Location: /loop\r\n", "Too many redirects", 6),
        ] {
            let (result, requests) = serve(
                |stream| {
                    get(stream, "/loop");
                    write!(
                        stream,
                        "HTTP/1.1 307 Temporary Redirect\r\n{header}Content-Length: 3\r\n\r\nold"
                    )
                    .unwrap();
                },
                |url| {
                    fetch_public_to_file_with(
                        &format!("{url}/loop"),
                        &dest,
                        1024,
                        Duration::from_secs(5),
                        |_, _, _| Ok(()),
                    )
                },
            );
            assert_eq!(result, Err(reason.to_owned()));
            assert_eq!(requests, count);
            assert!(!dest.exists());
        }
    }

    #[test]
    fn fetch_public_aborts_chunked_stream_exceeding_max_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("image");
        let ((result, elapsed), requests) = serve(
            |stream| {
                get(stream, "/stream");
                stream.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: image/png\r\n\r\n").unwrap();
                let chunk = format!("1000\r\n{}\r\n", "A".repeat(4096));
                for _ in 0..200 {
                    if stream.write_all(chunk.as_bytes()).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let _ = stream.write_all(b"0\r\n\r\n");
            },
            |url| {
                let started = Instant::now();
                let result = fetch_public_to_file_with(
                    &format!("{url}/stream"),
                    &dest,
                    1024,
                    Duration::from_secs(10),
                    |_, _, _| Ok(()),
                );
                (result, started.elapsed())
            },
        );
        assert_eq!(requests, 1);
        assert_eq!(result, Err("Remote resource exceeds size limit".to_owned()));
        assert!(
            elapsed < Duration::from_secs(3),
            "chunked stream took {elapsed:?}"
        );
        assert!(!dest.exists());
    }
}

#[test]
fn update_transport_errors_keep_only_safe_diagnostics() {
    let error = Failure::from_curl(Some(3), "private/path?token=test", false);
    assert_eq!(error.public_reason(), Some(Failure::ToolExit("curl", 3)));
    assert_eq!(Failure::from_curl(Some(35), "", false), Failure::Tls);
    assert_eq!(
        Failure::from_curl(Some(60), "", false),
        Failure::Certificate
    );
    assert_eq!(
        Failure::from_wget(Some(2), ""),
        Failure::ToolExit("wget", 2)
    );
}
