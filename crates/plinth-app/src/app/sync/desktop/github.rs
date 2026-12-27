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
        let clean = super::curl::encode_path(key.trim_start_matches('/'));
        if with_ref {
            format!(
                "{}/repos/{}/contents/{clean}?ref={}",
                self.api_base,
                self.repo,
                super::curl::encode_component(&self.branch)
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
    fn dataset_id(&self) -> Result<String, String> {
        Ok(plinth_config::sync::engine::dataset_fingerprint(&[
            "github",
            &self.api_base,
            &self.repo,
            &self.branch,
        ]))
    }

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
        let size = obj.get("size").and_then(Json::as_number);
        let content = obj.get("content").and_then(Json::as_str);
        let bytes = match content {
            Some(data) if !data.is_empty() || size == Some(0.) => decode_base64(data),
            _ => {
                let id = sha
                    .as_deref()
                    .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or("Missing GitHub blob SHA")?;
                let url = format!("{}/repos/{}/git/blobs/{id}", self.api_base, self.repo);
                let blob = http_request("GET", &url, &self.headers(), None)?;
                if blob.status != 200 {
                    return Err(format!("GitHub blob GET returned HTTP {}", blob.status));
                }
                let json = std::str::from_utf8(&blob.body)
                    .ok()
                    .and_then(Json::parse)
                    .ok_or("Invalid GitHub blob response")?;
                if json.get("sha").and_then(Json::as_str) != Some(id)
                    || json.get("encoding").and_then(Json::as_str) != Some("base64")
                {
                    return Err("Unexpected GitHub blob identity or encoding".into());
                }
                json.get("content")
                    .and_then(Json::as_str)
                    .and_then(decode_base64)
            }
        }
        .ok_or("Invalid base64 payload from GitHub")?;
        if size.is_some_and(|n| n != bytes.len() as f64) || (bytes.is_empty() && size != Some(0.)) {
            return Err("Unexpected GitHub object length".into());
        }
        Ok(Some((bytes, sha)))
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        let mut fields = vec![
            ("message", Json::String(format!("sync: update {key}"))),
            ("content", Json::String(encode_base64(data))),
            ("branch", Json::String(self.branch.clone())),
        ];
        if let Some(sha) = if_match {
            fields.push(("sha", Json::String(sha.to_owned())));
        }
        let payload = Json::object(fields).write(0).into_bytes();
        let mut headers = self.headers();
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        let resp = http_request("PUT", &self.url_for(key, false), &headers, Some(&payload))?;
        match resp.status {
            200..=299 => {
                // GET 和下一次条件写都使用文件的 sha，响应头及 commit.sha 指向其他对象。
                let json = std::str::from_utf8(&resp.body).ok().and_then(Json::parse);
                let sha = json
                    .as_ref()
                    .and_then(Json::as_object)
                    .and_then(|obj| obj.get("content"))
                    .and_then(Json::as_object)
                    .and_then(|obj| obj.get("sha"))
                    .and_then(Json::as_str)
                    .filter(|sha| !sha.is_empty())
                    .ok_or_else(|| format!("Missing GitHub file version for {key}"))?;
                Ok(Some(sha.to_owned()))
            }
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

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    use base64ct::{Base64, Encoding};
    Base64::decode_vec(&input.replace(['\r', '\n'], "")).ok()
}

#[test]
fn publication_github_receipt_uses_the_same_file_version_as_get() {
    use std::io::{BufRead, BufReader, Read, Write};
    let (receipt, count) = crate::web::serve(
        |stream| {
            let mut request = BufReader::new(&*stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(request.read_line(&mut headers).unwrap(), 0);
            }
            assert!(headers.starts_with("PUT /repos/o/r/contents/manifest.json "));
            let len: usize = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .unwrap();
            let mut body = vec![0; len];
            request.read_exact(&mut body).unwrap();
            let json = Json::parse(std::str::from_utf8(&body).unwrap()).unwrap();
            assert_eq!(json.as_object().unwrap()["sha"].as_str(), Some("previous"));
            let response = r#"{"content":{"sha":"new-file"},"commit":{"sha":"commit"}}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nETag: \"response\"\r\nContent-Length: {}\r\n\r\n{response}",
                response.len()
            )
            .unwrap();
        },
        |url| {
            GithubApiStore {
                api_base: url.to_owned(),
                repo: "o/r".into(),
                branch: "main".into(),
                token: "fixture".into(),
            }
            .put_object("manifest.json", b"{}", Some("previous"))
        },
    );
    assert_eq!(count, 1);
    assert_eq!(receipt.unwrap().as_deref(), Some("new-file"));
}

#[test]
fn sync_urls_escape_paths_and_refs_independently() {
    let store = GithubApiStore {
        repo: "o/r".into(),
        branch: "feat/a&b".into(),
        api_base: "https://example.invalid".into(),
        token: String::new(),
    };
    assert_eq!(
        store.url_for("a/图 #?%.png", true),
        "https://example.invalid/repos/o/r/contents/a/%E5%9B%BE%20%23%3F%25.png?ref=feat%2Fa%26b"
    );
}

#[test]
fn github_reads_blob_for_nonempty_file_without_inline_bytes() {
    use std::io::{BufRead, BufReader, Write};
    let data = vec![42u8; 1_100_000];
    let encoded = encode_base64(&data);
    for inline in ["", r#","content":"""#] {
        let (result, requests) = crate::web::serve(
            |stream| {
                let mut reader = BufReader::new(&*stream);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut request).unwrap(), 0);
                }
                let body = if request.starts_with("GET /repos/o/r/git/blobs/abc ") {
                    format!(r#"{{"sha":"abc","encoding":"base64","content":"{encoded}"}}"#)
                } else {
                    assert!(request.starts_with("GET /repos/o/r/contents/big.bin?ref=main "));
                    format!(r#"{{"sha":"abc","size":1100000,"encoding":"none"{inline}}}"#)
                };
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            },
            |url| {
                GithubApiStore {
                    repo: "o/r".into(),
                    branch: "main".into(),
                    api_base: url.into(),
                    token: "fixture".into(),
                }
                .get_object("big.bin")
            },
        );
        assert_eq!(requests, 2);
        let (bytes, sha) = result.unwrap().unwrap();
        assert_eq!(sha.as_deref(), Some("abc"));
        assert!(bytes == data);
    }
}
