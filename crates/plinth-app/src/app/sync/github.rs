//! 无 `.git` 目录的 GitHub Contents API 私有仓库同步适配器。

use plinth_config::Json;
use plinth_config::sync::{FolderSyncProfile, RemoteStore, SyncCredentials};

use super::curl::http_request;

pub(crate) struct GithubApiStore {
    api_base: String,
    repo: String,
    branch: String,
    token: String,
}

impl GithubApiStore {
    pub(crate) fn from_profile(
        profile: &FolderSyncProfile,
        cred: &SyncCredentials,
    ) -> Result<Self, String> {
        let token = cred
            .token
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing GitHub access token in credentials store.".to_owned())?;
        let repo = profile.bucket_or_repo.trim_matches('/').to_owned();
        if !repo.contains('/') {
            return Err("GitHub bucketOrRepo must look like owner/repo.".to_owned());
        }
        let api_base = if profile.remote_url.trim().is_empty() {
            "https://api.github.com".to_owned()
        } else {
            profile.remote_url.trim().trim_end_matches('/').to_owned()
        };
        let branch = if profile.prefix_or_branch.trim().is_empty() {
            "main".to_owned()
        } else {
            profile.prefix_or_branch.trim().to_owned()
        };
        Ok(Self {
            api_base,
            repo,
            branch,
            token,
        })
    }

    fn url_for(&self, key: &str, with_ref: bool) -> String {
        let clean = key.trim_start_matches('/');
        if with_ref {
            format!(
                "{}/repos/{}/contents/{clean}?ref={}",
                self.api_base, self.repo, self.branch
            )
        } else {
            format!("{}/repos/{}/contents/{clean}", self.api_base, self.repo)
        }
    }

    fn headers(&self) -> Vec<(String, String)> {
        vec![
            ("Authorization".to_owned(), format!("Bearer {}", self.token)),
            (
                "Accept".to_owned(),
                "application/vnd.github+json".to_owned(),
            ),
            ("User-Agent".to_owned(), "Plinth".to_owned()),
            ("X-GitHub-Api-Version".to_owned(), "2022-11-28".to_owned()),
        ]
    }
}

impl RemoteStore for GithubApiStore {
    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let resp = http_request("GET", &self.url_for(key, true), &self.headers(), None)?;
        if resp.status == 404 {
            return Ok(None);
        }
        if !(200..=299).contains(&resp.status) {
            return Err(format!("GitHub GET {key} returned HTTP {}", resp.status));
        }
        let text = std::str::from_utf8(&resp.body)
            .map_err(|e| format!("Invalid UTF-8 from GitHub API: {e}"))?;
        let json = Json::parse(text).ok_or_else(|| "Invalid JSON from GitHub API".to_owned())?;
        let obj = json
            .as_object()
            .ok_or_else(|| "Unexpected GitHub API payload".to_owned())?;
        let sha = obj.get("sha").and_then(Json::as_str).map(str::to_owned);
        let b64 = obj
            .get("content")
            .and_then(Json::as_str)
            .ok_or_else(|| "Missing content field in GitHub response".to_owned())?;
        let bytes =
            decode_base64(b64).ok_or_else(|| "Invalid base64 payload from GitHub".to_owned())?;
        Ok(Some((bytes, sha)))
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        let existing_sha = match if_match {
            Some(sha) => Some(sha.to_owned()),
            None => self.get_object(key)?.and_then(|(_, sha)| sha),
        };
        let mut fields = vec![
            ("message", Json::String(format!("sync: update {key}"))),
            ("content", Json::String(encode_base64(data))),
            ("branch", Json::String(self.branch.clone())),
        ];
        if let Some(sha) = existing_sha {
            fields.push(("sha", Json::String(sha)));
        }
        let payload = Json::object(fields).write(0).into_bytes();
        let mut headers = self.headers();
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        let resp = http_request("PUT", &self.url_for(key, false), &headers, Some(&payload))?;
        match resp.status {
            200..=299 => Ok(resp.etag),
            409 | 422 => Err(format!(
                "GitHub conflict updating {key} (HTTP {})",
                resp.status
            )),
            code => Err(format!("GitHub PUT {key} returned HTTP {code}")),
        }
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let Some((_, Some(sha))) = self.get_object(key)? else {
            return Ok(());
        };
        let payload = Json::object([
            ("message", Json::String(format!("sync: remove {key}"))),
            ("sha", Json::String(sha)),
            ("branch", Json::String(self.branch.clone())),
        ])
        .write(0)
        .into_bytes();
        let mut headers = self.headers();
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        let resp = http_request(
            "DELETE",
            &self.url_for(key, false),
            &headers,
            Some(&payload),
        )?;
        match resp.status {
            200..=299 | 404 => Ok(()),
            code => Err(format!("GitHub DELETE {key} returned HTTP {code}")),
        }
    }
}

pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(crate) fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() > 3 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    Some(out)
}
