//! 标准 WebDAV（坚果云、NAS 等）远端存储后端，支持 Basic / Bearer 鉴权与 `If-Match` 条件写。

use plinth_config::sync::{FolderSyncProfile, RemoteStore, SyncCredentials};

use super::curl::http_request;
use super::github::encode_base64;

pub(crate) struct WebDavStore {
    base_url: String,
    username: String,
    auth_header: String,
}

impl WebDavStore {
    pub(crate) fn from_profile(
        profile: &FolderSyncProfile,
        cred: &SyncCredentials,
    ) -> Result<Self, String> {
        let base = profile.remote_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err("Missing WebDAV URL in sync profile.".to_owned());
        }
        let prefix = profile.prefix_or_branch.trim_matches('/');
        let base_url = if prefix.is_empty() {
            base.to_owned()
        } else {
            format!("{base}/{prefix}")
        };

        let auth_header = if let Some(user) = cred.username.as_deref().filter(|s| !s.is_empty()) {
            let pass = cred.password.as_deref().unwrap_or("");
            let raw = format!("{user}:{pass}");
            format!("Basic {}", encode_base64(raw.as_bytes()))
        } else if let Some(token) = cred.token.as_deref().filter(|s| !s.is_empty()) {
            format!("Bearer {token}")
        } else {
            return Err(
                "Missing WebDAV username/password or token in credentials store.".to_owned(),
            );
        };

        Ok(Self {
            base_url,
            username: cred.username.clone().unwrap_or_default(),
            auth_header,
        })
    }

    fn url_for(&self, key: &str) -> String {
        format!("{}/{}", self.base_url, key.trim_start_matches('/'))
    }

    fn headers(&self, extra: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut list = vec![("Authorization".to_owned(), self.auth_header.clone())];
        for (k, v) in extra {
            list.push(((*k).to_owned(), (*v).to_owned()));
        }
        list
    }
}

impl RemoteStore for WebDavStore {
    fn dataset_id(&self) -> Result<String, String> {
        Ok(plinth_config::sync::engine::dataset_fingerprint(&[
            "webdav",
            &self.base_url,
            &self.username,
        ]))
    }

    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let url = self.url_for(key);
        let resp = http_request("GET", &url, &self.headers(&[]), None)?;
        match resp.status {
            200..=299 => Ok(Some((resp.body, resp.etag))),
            404 => Ok(None),
            code => Err(format!("WebDAV GET {key} returned HTTP {code}")),
        }
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        if let Some((parent, _)) = key.rsplit_once('/') {
            let mkcol_url = self.url_for(parent);
            let _ = http_request("MKCOL", &mkcol_url, &self.headers(&[]), None);
        }
        let mut headers = self.headers(&[("Content-Type", "application/octet-stream")]);
        if let Some(etag) = if_match {
            headers.push(("If-Match".to_owned(), format!("\"{etag}\"")));
        } else {
            headers.push(("If-None-Match".to_owned(), "*".to_owned()));
        }
        let resp = http_request("PUT", &self.url_for(key), &headers, Some(data))?;
        match resp.status {
            200..=299 => Ok(resp.etag),
            412 => Err(format!("WebDAV conditional write conflict (412) on {key}")),
            code => Err(format!("WebDAV PUT {key} returned HTTP {code}")),
        }
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let resp = http_request("DELETE", &self.url_for(key), &self.headers(&[]), None)?;
        match resp.status {
            200..=299 | 404 => Ok(()),
            code => Err(format!("WebDAV DELETE {key} returned HTTP {code}")),
        }
    }
}
