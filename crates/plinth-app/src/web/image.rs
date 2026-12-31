//! Document previews only. Leave imports and other public downloads on strict DNS checks.
use super::fetch_public_to_file_with;
use plinth_preview::import::{is_public_ip, remote_image_endpoint};
use plinth_typeset::RemoteImageFailure as Failure;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub(crate) fn fetch(url: &str, dest: &Path, limit: u64, timeout: Duration) -> Result<(), Failure> {
    let mut blocked = None;
    fetch_public_to_file_with(url, dest, limit, timeout, |target, _, cmd| {
        validate(target, cmd, |host, port| {
            (host, port)
                .to_socket_addrs()
                .map(|addrs| addrs.map(|a| a.ip()))
        })
        .map_err(|reason| {
            blocked = Some(reason);
            String::new()
        })
    })
    .map_err(|err| {
        blocked.unwrap_or(match err.as_str() {
            "Remote resource exceeds size limit" => Failure::Size,
            "HTTP error 401" | "HTTP error 403" => Failure::Denied,
            "HTTP error 404" | "HTTP error 410" => Failure::Missing,
            _ => Failure::Network,
        })
    })
}

fn validate<I: Iterator<Item = IpAddr>>(
    url: &str,
    cmd: &Command,
    resolve: impl FnOnce(&str, u16) -> std::io::Result<I>,
) -> Result<(), Failure> {
    let (host, port) = remote_image_endpoint(url).map_err(|_| Failure::Address)?;
    // As in the public downloader, DNS can be available only on the proxy.
    let Ok(addrs) = resolve(&host, port) else {
        return Ok(());
    };
    let mut synthetic = false;
    for addr in addrs {
        if matches!(addr.to_canonical(), IpAddr::V4(ip) if matches!(ip.octets(), [198, 18 | 19, _, _]))
        {
            synthetic = true;
        } else if !is_public_ip(addr) {
            return Err(Failure::Address);
        }
    }
    if !synthetic {
        return Ok(());
    }
    // Never allow an IP literal, a local name, plain HTTP or an arbitrary port.
    // curl must send the hostname to the configured proxy and verify its TLS certificate.
    if !url
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || port != 443
        || !host.contains('.')
        || !host.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || !host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().any(|b| b.is_ascii_alphabetic()))
    {
        return Err(Failure::Address);
    }
    if !proxy_resolves(cmd, &host) {
        return Err(Failure::Proxy);
    }
    Ok(())
}

// Follow curl's per-scheme precedence, including inherited settings and bypasses.
// A SOCKS proxy doing local DNS would still connect to the reserved address.
fn proxy_resolves(cmd: &Command, host: &str) -> bool {
    let env = |key: &str| {
        match cmd.get_envs().find(|(name, _)| *name == key) {
            Some((_, v)) => v.map(|v| v.to_owned()),
            None => std::env::var_os(key),
        }
        .filter(|v| !v.is_empty())
    };
    if let Some(skip) = env("no_proxy").or_else(|| env("NO_PROXY"))
        && skip.to_string_lossy().split([',', ' ', '\t']).any(|entry| {
            let suffix = entry.trim_matches('.').to_ascii_lowercase();
            suffix == "*"
                || host == suffix
                || host
                    .strip_suffix(&suffix)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    {
        return false;
    }
    let Some(proxy) = ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]
        .into_iter()
        .find_map(env)
    else {
        return false;
    };
    proxy.to_str().is_some_and(|url| {
        let scheme = url.split_once("://").map_or("http", |(s, _)| s);
        matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https" | "socks5h" | "socks4a"
        ) && plinth_editor::proxy::validate_custom_proxy(url).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_dns_requires_proxied_https_on_each_hop() {
        let mut cmd = super::super::command("curl");
        for key in [
            "https_proxy",
            "HTTPS_PROXY",
            "all_proxy",
            "ALL_PROXY",
            "no_proxy",
            "NO_PROXY",
        ] {
            cmd.env_remove(key);
        }
        let check = |cmd: &Command, url: &str, ips: &[&str]| {
            validate(url, cmd, |_, _| Ok(ips.iter().map(|s| s.parse().unwrap())))
        };
        let url = "https://cdn.example.org/image.png";
        let fake = &["198.18.1.1", "::ffff:198.19.2.1"];
        assert_eq!(check(&cmd, url, fake), Err(Failure::Proxy));
        cmd.env("all_proxy", "socks5://127.0.0.1:1080");
        assert_eq!(check(&cmd, url, fake), Err(Failure::Proxy));
        cmd.env("https_proxy", "http://127.0.0.1:8080");
        assert_eq!(check(&cmd, url, fake), Ok(()));
        for target in [
            "https://198.18.1.1/i",
            "https://localhost/i",
            "https://intranet/i",
            "http://cdn.example.org/i",
            "https://cdn.example.org:444/i",
        ] {
            assert_eq!(check(&cmd, target, fake), Err(Failure::Address));
        }
        assert_eq!(
            check(&cmd, url, &["198.18.1.1", "10.0.0.1"]),
            Err(Failure::Address)
        );
        cmd.env("no_proxy", ".example.org,localhost");
        assert_eq!(check(&cmd, url, fake), Err(Failure::Proxy));
        assert_eq!(check(&cmd, url, &["1.1.1.1"]), Ok(()));
    }
}
