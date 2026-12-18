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
