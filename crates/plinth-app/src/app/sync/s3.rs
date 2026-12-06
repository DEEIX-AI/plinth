//! S3 兼容对象存储后端（Cloudflare R2、阿里云 OSS、腾讯云 COS、`MinIO` 等）：基于 AWS `SigV4` 与 `ETag` 条件写。

use plinth_config::sync::e2ee::sigv4_headers;
use plinth_config::sync::{FolderSyncProfile, RemoteStore, SyncCredentials};

use super::curl::http_request;

pub(crate) struct S3Store {
    scheme: String,
    host: String,
    base_prefix: String,
    region: String,
    access_key: String,
    secret_key: String,
}

impl S3Store {
    pub(crate) fn from_profile(
        profile: &FolderSyncProfile,
        cred: &SyncCredentials,
    ) -> Result<Self, String> {
        let parsed = url::Url::parse(profile.remote_url.trim())
            .map_err(|e| format!("Invalid S3 endpoint URL: {e}"))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| "S3 endpoint URL missing host".to_owned())?;
        let host_header = match parsed.port() {
            Some(p) => format!("{host}:{p}"),
            None => host.to_owned(),
        };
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

        let path_prefix = parsed.path().trim_matches('/');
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

        Ok(Self {
            scheme: parsed.scheme().to_owned(),
            host: host_header,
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
        let clean_key = key.trim_start_matches('/');
        let canonical_uri = format!("{}/{clean_key}", self.base_prefix);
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
    let (y, m, d, hh, mm, ss) = crate::system::local_time();
    format!("{y:04}{m:02}{d:02}T{hh:02}{mm:02}{ss:02}Z")
}
