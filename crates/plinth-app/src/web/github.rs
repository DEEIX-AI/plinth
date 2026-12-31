//! Only desktop catalog requests constructed from validated GitHub components.
//! Never use this path for document URLs or links found in repository content.
use super::{fetch_public_to_file_with, read_download};
use std::net::{IpAddr, ToSocketAddrs};
use std::time::Duration;

pub(crate) const INDEX_API: &str =
    "https://api.github.com/repos/DEEIX-AI/plinth-registry/contents/index.json?ref=main";
pub(crate) const BLOCKED_ADDRESS: &str = "Blocked GitHub address";

fn host_for_hop(url: &str, hop: usize) -> Result<&str, String> {
    let Some((host, _)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return Err("Expected an HTTPS download".into());
    };
    // Match the entire authority, excluding credentials, aliases and port overrides.
    match host {
        "raw.githubusercontent.com" | "github.com" => Ok(host),
        "api.github.com" if url == INDEX_API => Ok(host),
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com" if hop > 0 => {
            Ok(host)
        }
        _ => Err("Unexpected GitHub download host".into()),
    }
}

fn allowed_address(ip: IpAddr) -> bool {
    // TUN proxies can synthesize benchmark addresses for these fixed HTTPS
    // hosts. curl still verifies the original hostname through the proxy.
    plinth_preview::import::is_public_ip(ip)
        || matches!(ip.to_canonical(), IpAddr::V4(v4) if matches!(v4.octets(), [198, 18 | 19, _, _]))
}

pub(crate) fn fetch(url: &str, limit: u64, timeout: Duration) -> Result<Vec<u8>, String> {
    read_download(|dest| {
        fetch_public_to_file_with(url, dest, limit, timeout, |target, hop, cmd| {
            let host = host_for_hop(target, hop)?;
            // As for other downloads, the proxy may be the only DNS resolver.
            if let Ok(mut addrs) = (host, 443).to_socket_addrs()
                && addrs.any(|addr| !allowed_address(addr.ip()))
            {
                return Err(BLOCKED_ADDRESS.into());
            }
            if target == INDEX_API {
                cmd.args(["--header", "Accept: application/vnd.github.raw+json"]);
            }
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_checks_the_entire_authority_at_each_hop() {
        assert!(host_for_hop(plinth_plugin::catalog::INDEX, 0).is_ok());
        assert!(host_for_hop(INDEX_API, 0).is_ok());
        let asset = "https://release-assets.githubusercontent.com/a.zip?token=example";
        assert!(host_for_hop(asset, 0).is_err());
        assert!(host_for_hop(asset, 1).is_ok());
        for url in [
            "http://github.com/x",
            "https://127.0.0.1:9/x",
            "https://198.18.0.1/x",
            "https://github.com@localhost/x",
            "https://github.com.example.org/x",
            "https://github.com:444/x",
            "https://api.github.com/other",
        ] {
            assert!(host_for_hop(url, 0).is_err(), "{url}");
            assert!(host_for_hop(url, 1).is_err(), "{url}");
        }
    }

    #[test]
    fn proxy_resolution_is_scoped_to_catalog_hosts() {
        for address in ["198.18.0.1", "198.19.255.254", "::ffff:198.18.0.2"] {
            let ip = address.parse().unwrap();
            assert!(allowed_address(ip));
            assert!(!plinth_preview::import::is_public_ip(ip));
        }
        for address in [
            "::1",
            "127.0.0.1",
            "10.0.0.1",
            "169.254.1.2",
            "192.0.2.1",
            "fd00::1",
        ] {
            assert!(!allowed_address(address.parse().unwrap()));
        }
    }
}
