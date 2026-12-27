//! 标准 WebDAV（坚果云、NAS 等）远端存储后端，支持 Basic / Bearer 鉴权与 `If-Match` 条件写。

use plinth_config::sync::{FolderSyncProfile, RemoteStore, SyncCredentials};

use super::curl::{encode_path, http_request};
use super::github::encode_base64;

pub(crate) struct WebDavStore {
    base_url: String,
    prefix: String,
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
            base_url: base.to_owned(),
            prefix: prefix.to_owned(),
            username: cred.username.clone().unwrap_or_default(),
            auth_header,
        })
    }

    fn collection(&self) -> String {
        if self.prefix.is_empty() {
            self.base_url.clone()
        } else {
            format!("{}/{}", self.base_url, encode_path(&self.prefix))
        }
    }

    fn url_for(&self, key: &str) -> String {
        format!(
            "{}/{}",
            self.collection(),
            encode_path(key.trim_start_matches('/'))
        )
    }

    fn ensure_parents(&self, key: &str) -> Result<(), String> {
        let mut url = self.base_url.clone();
        let parents = key.rsplit_once('/').map_or("", |(p, _)| p);
        for part in self
            .prefix
            .split('/')
            .chain(parents.split('/'))
            .filter(|s| !s.is_empty())
        {
            if matches!(part, "." | "..") {
                return Err("Invalid WebDAV path segment".into());
            }
            url.push('/');
            url.push_str(&super::curl::encode_component(part));
            let response = http_request("MKCOL", &url, &self.headers(&[]), None)?;
            match response.status {
                200..=299 | 405 => {}
                status => return Err(format!("WebDAV MKCOL returned HTTP {status}")),
            }
        }
        Ok(())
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
            &if self.prefix.is_empty() {
                self.base_url.clone()
            } else {
                format!("{}/{}", self.base_url, self.prefix)
            },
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
        self.ensure_parents(key)?;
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

#[test]
fn webdav_creates_parents_in_order_and_stops_on_error() {
    use std::io::{BufRead, BufReader, Write};
    for failure in [true, false] {
        let seen = std::sync::Mutex::new(Vec::new());
        let (result, _) = crate::web::serve(
            |stream| {
                let mut reader = BufReader::new(&*stream);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut request).unwrap(), 0);
                }
                let mut paths = seen.lock().unwrap();
                paths.push(request.lines().next().unwrap().to_owned());
                let code = match paths.len() {
                    1 => 405,
                    2 if failure => 409,
                    _ => 201,
                };
                write!(stream, "HTTP/1.1 {code} Test\r\nContent-Length: 0\r\n\r\n").unwrap();
            },
            |url| {
                let store = WebDavStore {
                    base_url: url.into(),
                    prefix: "notes".into(),
                    username: String::new(),
                    auth_header: "Bearer test".into(),
                };
                assert!(
                    store
                        .url_for("a/b/c#?.txt")
                        .ends_with("/notes/a/b/c%23%3F.txt")
                );
                store.ensure_parents("a/b/note.md")
            },
        );
        assert_eq!(result.is_err(), failure);
        let paths = seen.into_inner().unwrap();
        assert_eq!(paths.len(), if failure { 2 } else { 3 });
        for (actual, path) in paths.iter().zip(["/notes", "/notes/a", "/notes/a/b"]) {
            assert!(actual.starts_with(&format!("MKCOL {path} ")));
        }
    }
}
