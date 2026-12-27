//! S3 兼容对象存储后端（Cloudflare R2、阿里云 OSS、腾讯云 COS、`MinIO` 等）：基于 AWS `SigV4` 与 `ETag` 条件写。

use plinth_config::sync::e2ee::sigv4_headers;
use plinth_config::sync::{FolderSyncProfile, RemoteStore, SyncCredentials};

use super::curl::http_request;

pub(crate) struct S3Store {
    scheme: String,
    host: String,
    base_prefix: String,
    request_prefix: String,
    region: String,
    access_key: String,
    secret_key: String,
}

impl S3Store {
    pub(crate) fn from_profile(
        profile: &FolderSyncProfile,
        cred: &SyncCredentials,
    ) -> Result<Self, String> {
        let parsed = parse_endpoint_url(&profile.remote_url)?;
        let access_key = cred
            .access_key
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing S3 accessKey in credentials store.".to_owned())?;
        let secret_key = cred
            .secret_key
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing S3 secretKey in credentials store.".to_owned())?;

        let path_prefix = parsed.path.trim_matches('/');
        let bucket = profile.bucket_or_repo.trim_matches('/');
        let key_prefix = profile.prefix_or_branch.trim_matches('/');
        let parts: Vec<&str> = [path_prefix, bucket, key_prefix]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        let base_prefix = if parts.is_empty() {
            String::new()
        } else {
            format!("/{}", parts.join("/"))
        };

        // Keep the original dataset identity when upgrading an existing profile.
        let request_prefix = format!(
            "{}{}",
            &base_prefix[..base_prefix.len() - key_prefix.len()],
            super::curl::encode_path(key_prefix)
        );
        Ok(Self {
            request_prefix,
            scheme: parsed.scheme,
            host: parsed.host_header,
            base_prefix,
            region: if profile.region.is_empty() {
                "auto".to_owned()
            } else {
                profile.region.clone()
            },
            access_key,
            secret_key,
        })
    }

    fn signed(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
        extra_headers: &[(String, String)],
    ) -> (String, Vec<(String, String)>) {
        let clean_key = super::curl::encode_path(key.trim_start_matches('/'));
        let canonical_uri = format!("{}/{clean_key}", self.request_prefix);
        let url = format!("{}://{}{canonical_uri}", self.scheme, self.host);
        let amz_date = now_amz_date();
        let mut headers = sigv4_headers(
            method,
            &canonical_uri,
            "",
            &self.host,
            &self.region,
            "s3",
            &self.access_key,
            &self.secret_key,
            payload,
            &amz_date,
        );
        headers.extend_from_slice(extra_headers);
        (url, headers)
    }
}

impl RemoteStore for S3Store {
    fn dataset_id(&self) -> Result<String, String> {
        Ok(plinth_config::sync::engine::dataset_fingerprint(&[
            "s3",
            &self.scheme,
            &self.host,
            &self.region,
            &self.base_prefix,
        ]))
    }

    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let (url, headers) = self.signed("GET", key, b"", &[]);
        let resp = http_request("GET", &url, &headers, None)?;
        match resp.status {
            200..=299 => Ok(Some((resp.body, resp.etag))),
            404 => Ok(None),
            code => Err(format!("S3 GET {key} returned HTTP {code}")),
        }
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        let mut extra = vec![(
            "Content-Type".to_owned(),
            "application/octet-stream".to_owned(),
        )];
        if let Some(etag) = if_match {
            extra.push(("If-Match".to_owned(), format!("\"{etag}\"")));
        } else {
            extra.push(("If-None-Match".to_owned(), "*".to_owned()));
        }
        let (url, headers) = self.signed("PUT", key, data, &extra);
        let resp = http_request("PUT", &url, &headers, Some(data))?;
        match resp.status {
            200..=299 => Ok(resp.etag),
            412 => Err(format!("S3 conditional write conflict (412) on {key}")),
            code => Err(format!("S3 PUT {key} returned HTTP {code}")),
        }
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let (url, headers) = self.signed("DELETE", key, b"", &[]);
        let resp = http_request("DELETE", &url, &headers, None)?;
        match resp.status {
            200..=299 | 404 => Ok(()),
            code => Err(format!("S3 DELETE {key} returned HTTP {code}")),
        }
    }
}

fn now_amz_date() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    amz_date(seconds as i64)
}

fn amz_date(seconds: i64) -> String {
    let (y, m, d, hh, mm, ss) = crate::system::civil_from_unix_secs(seconds);
    format!("{y:04}{m:02}{d:02}T{hh:02}{mm:02}{ss:02}Z")
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedEndpoint {
    scheme: String,
    host_header: String,
    path: String,
}

fn parse_endpoint_url(raw: &str) -> Result<ParsedEndpoint, String> {
    let trimmed = raw.trim();
    let (scheme_raw, rest) = trimmed
        .split_once("://")
        .ok_or_else(|| "Invalid S3 endpoint URL: missing scheme".to_owned())?;
    let scheme = scheme_raw.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return Err(format!("Unsupported S3 endpoint URL scheme: {scheme}"));
    }

    let without_query = rest.find(['?', '#']).map_or(rest, |idx| &rest[..idx]);
    let (authority, path) = match without_query.find('/') {
        Some(idx) => (&without_query[..idx], &without_query[idx..]),
        None => (without_query, ""),
    };

    if authority.is_empty() {
        return Err("S3 endpoint URL missing host".to_owned());
    }
    if authority.contains('@') {
        return Err("S3 endpoint URL must not include userinfo".to_owned());
    }
    if authority.chars().any(char::is_whitespace) {
        return Err("Invalid S3 endpoint URL: whitespace in host".to_owned());
    }

    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let close = after_open
            .find(']')
            .ok_or_else(|| "Invalid S3 endpoint URL: unclosed IPv6 host".to_owned())?;
        let inner = &after_open[..close];
        if inner.is_empty() || inner.contains('[') {
            return Err("Invalid S3 endpoint URL: empty IPv6 host".to_owned());
        }
        let trailing = &after_open[close + 1..];
        let port = if trailing.is_empty() {
            None
        } else if let Some(port_str) = trailing.strip_prefix(':') {
            Some(parse_port(port_str)?)
        } else {
            return Err("Invalid S3 endpoint URL: invalid authority after IPv6 host".to_owned());
        };
        (format!("[{}]", inner.to_ascii_lowercase()), port)
    } else {
        if authority.contains(['[', ']']) {
            return Err("Invalid S3 endpoint URL: unexpected bracket in host".to_owned());
        }
        match authority.split_once(':') {
            Some((host_raw, port_str)) => {
                if host_raw.is_empty() {
                    return Err("S3 endpoint URL missing host".to_owned());
                }
                if port_str.contains(':') {
                    return Err("Invalid S3 endpoint URL: multiple colons in host".to_owned());
                }
                (host_raw.to_ascii_lowercase(), Some(parse_port(port_str)?))
            }
            None => (authority.to_ascii_lowercase(), None),
        }
    };

    let host_header = match port {
        Some(p) if p != default_port => format!("{host}:{p}"),
        _ => host,
    };

    Ok(ParsedEndpoint {
        scheme,
        host_header,
        path: path.to_owned(),
    })
}

fn parse_port(raw: &str) -> Result<u16, String> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("Invalid S3 endpoint URL port: {raw}"));
    }
    let port = raw
        .parse::<u16>()
        .map_err(|_| format!("Invalid S3 endpoint URL port: {raw}"))?;
    if port == 0 {
        return Err("Invalid S3 endpoint URL port: 0".to_owned());
    }
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::{ParsedEndpoint, parse_endpoint_url};

    #[test]
    fn parses_standard_and_custom_s3_endpoints() {
        assert_eq!(
            parse_endpoint_url("https://account.r2.cloudflarestorage.com").unwrap(),
            ParsedEndpoint {
                scheme: "https".to_owned(),
                host_header: "account.r2.cloudflarestorage.com".to_owned(),
                path: String::new(),
            }
        );
        assert_eq!(
            parse_endpoint_url("  https://account.r2.cloudflarestorage.com:443/prefix/  ").unwrap(),
            ParsedEndpoint {
                scheme: "https".to_owned(),
                host_header: "account.r2.cloudflarestorage.com".to_owned(),
                path: "/prefix/".to_owned(),
            }
        );
        assert_eq!(
            parse_endpoint_url("http://127.0.0.1:9000/minio?foo=bar#baz").unwrap(),
            ParsedEndpoint {
                scheme: "http".to_owned(),
                host_header: "127.0.0.1:9000".to_owned(),
                path: "/minio".to_owned(),
            }
        );
        assert_eq!(
            parse_endpoint_url("http://[::1]:9000/bucket").unwrap(),
            ParsedEndpoint {
                scheme: "http".to_owned(),
                host_header: "[::1]:9000".to_owned(),
                path: "/bucket".to_owned(),
            }
        );
    }

    #[test]
    fn rejects_invalid_s3_endpoints() {
        for invalid in [
            "account.r2.cloudflarestorage.com",
            "ftp://example.com",
            "https:///path",
            "https://example.com:abc",
            "https://example.com:0",
            "https://user@example.com",
            "https://[::1/bucket",
        ] {
            assert!(
                parse_endpoint_url(invalid).is_err(),
                "expected error for {invalid}"
            );
        }
    }
}

#[test]
fn object_requests_use_utc_and_encoded_keys() {
    assert_eq!(amz_date(1704067200), "20240101T000000Z");
    let store = S3Store {
        scheme: "https".into(),
        host: "example.invalid".into(),
        region: "auto".into(),
        base_prefix: "/bucket".into(),
        request_prefix: "/bucket".into(),
        access_key: "fixture".into(),
        secret_key: "fixture".into(),
    };
    let (url, _) = store.signed("GET", "a/图 #?%.png", b"", &[]);
    assert_eq!(
        url,
        "https://example.invalid/bucket/a/%E5%9B%BE%20%23%3F%25.png"
    );
}
