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
        redact("see https://github.com/Loosand/plinth/x?a=b@c"),
        "see https://github.com/Loosand/plinth/x?a=b@c"
    );
    assert_eq!(
        Failure::from_curl(Some(3), "curl: (3) http://u:p@x", false),
        Failure::Other("curl: (3) http://x".to_owned())
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn extension_downloads_require_https_and_a_public_host() {
    let timeout = std::time::Duration::from_secs(1);
    let err = fetch_public_https_bytes("http://127.0.0.1:9/test.zip", 1024, timeout).unwrap_err();
    assert!(err.contains("HTTPS"), "{err}");
    let err = fetch_public_https_bytes("https://127.0.0.1:9/test.zip", 1024, timeout).unwrap_err();
    assert!(err.contains("Blocked"), "{err}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn fetch_public_blocks_initial_and_redirected_loopback_targets() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let dest = std::env::temp_dir().join(format!("plinth-ssrf-test-{}.bin", std::process::id()));
    let _ = std::fs::remove_file(&dest);

    // 1. Direct loopback / metadata URLs are blocked before running curl.
    assert!(
        fetch_public_to_file(
            "http://127.0.0.1:9/a.png",
            &dest,
            1024,
            Duration::from_secs(5)
        )
        .is_err()
    );
    assert!(
        fetch_public_to_file(
            "http://169.254.169.254/latest/meta-data/",
            &dest,
            1024,
            Duration::from_secs(5)
        )
        .is_err()
    );

    // 2. A 302 redirect targeting 127.0.0.1 must be blocked on hop 1 before the target is ever requested.
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let port = listener.local_addr().unwrap().port();
    let secret_reached = Arc::new(AtomicBool::new(false));
    let secret_flag = Arc::clone(&secret_reached);

    let handle = std::thread::spawn(move || {
        let _ = listener.set_nonblocking(false);
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let req = String::from_utf8_lossy(&buf);
            if req.starts_with("GET /secret") {
                secret_flag.store(true, Ordering::SeqCst);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret");
            } else {
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/secret\r\nContent-Length: 0\r\n\r\n"
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let start_url = format!("http://127.0.0.1:{port}/start");
    let err = fetch_public_to_file_with(
        &start_url,
        &dest,
        1024,
        Duration::from_secs(5),
        |hop_url, hop| {
            if hop == 0 {
                Ok(())
            } else {
                plinth_preview::import::validate_remote_image_url_with_dns(hop_url)
            }
        },
    )
    .unwrap_err();
    let _ = handle.join();

    assert!(
        err.contains("Blocked")
            || err.contains("non-public")
            || err.contains("loopback")
            || !err.is_empty()
    );
    assert!(!secret_reached.load(Ordering::SeqCst));
    assert!(!dest.exists());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn fetch_public_aborts_chunked_stream_exceeding_max_bytes() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let port = listener.local_addr().unwrap().port();
    let dest = std::env::temp_dir().join(format!("plinth-chunked-cap-{}.bin", std::process::id()));
    let _ = std::fs::remove_file(&dest);

    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 512];
            let _ = stream.read(&mut req);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: image/png\r\n\r\n",
            );
            let chunk_body = vec![b'A'; 4096];
            let header = format!("{:x}\r\n", chunk_body.len());
            for _ in 0..200 {
                if stream.write_all(header.as_bytes()).is_err()
                    || stream.write_all(&chunk_body).is_err()
                    || stream.write_all(b"\r\n").is_err()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = stream.write_all(b"0\r\n\r\n");
        }
    });

    let started = Instant::now();
    let url = format!("http://127.0.0.1:{port}/stream");
    let err = fetch_public_to_file_with(&url, &dest, 1024, Duration::from_secs(10), |_, _| Ok(()))
        .unwrap_err();
    let elapsed = started.elapsed();
    let _ = handle.join();

    assert!(err.contains("size limit"), "{err}");
    assert!(
        elapsed < Duration::from_secs(3),
        "chunked stream should be killed mid-flight, took {elapsed:?}"
    );
    assert!(!dest.exists());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn post_json_roundtrip_preserves_status_and_rejects_oversize() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // 1. Reject disallowed URL schemes cleanly
    assert_eq!(
        post_json("http://example.com/v1/license/activate", b"{}", 5, 4096),
        Err(Failure::Invalid)
    );

    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let port = listener.local_addr().unwrap().port();

    let server = std::thread::spawn(move || {
        for _ in 0..3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut req_bytes = Vec::new();
            let mut buf = [0u8; 2048];
            let header_end;
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    header_end = None;
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
                if let Some(pos) = req_bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    break;
                }
            }
            let Some(hdr_end) = header_end else { continue };
            let headers = String::from_utf8_lossy(&req_bytes[..hdr_end]).to_string();
            let content_len = headers
                .lines()
                .find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while req_bytes.len() < hdr_end + content_len {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                req_bytes.extend_from_slice(&buf[..n]);
            }
            let req_body =
                String::from_utf8_lossy(&req_bytes[hdr_end..hdr_end + content_len]).to_string();

            if headers.starts_with("POST /ok ") {
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("content-type: application/json")
                );
                assert_eq!(req_body, r#"{"key":"PLINTH-TEST"}"#);
                let body = r#"{"schema_version":1,"ok":true}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if headers.starts_with("POST /forbidden ") {
                let body = r#"{"error":{"code":"ACTIVATION_LIMIT_REACHED"}}"#;
                let resp = format!(
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else {
                let body = "x".repeat(256);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let ok_res = post_json(
        &format!("http://127.0.0.1:{port}/ok"),
        br#"{"key":"PLINTH-TEST"}"#,
        5,
        4096,
    )
    .expect("200 ok");
    assert_eq!(ok_res.status, 200);
    assert_eq!(ok_res.body, br#"{"schema_version":1,"ok":true}"#);

    let err_res = post_json(
        &format!("http://127.0.0.1:{port}/forbidden"),
        b"{}",
        5,
        4096,
    )
    .expect("403 preserves error body");
    assert_eq!(err_res.status, 403);
    assert_eq!(
        err_res.body,
        br#"{"error":{"code":"ACTIVATION_LIMIT_REACHED"}}"#
    );

    let big_err = post_json(&format!("http://127.0.0.1:{port}/big"), b"{}", 5, 64)
        .expect_err("must reject response exceeding max_bytes");
    assert_eq!(big_err, Failure::Invalid);

    let _ = server.join();
}
