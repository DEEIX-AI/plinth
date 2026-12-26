//! HTTPS transports share bounded delivery and response checks. Provider
//! adapters only construct requests and describe the successful receipt.
use super::*;
use crate::app::image_upload::profiles::random_id;
use base64ct::{Base64, Encoding};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::app::image_upload) struct Plugin {
    version: u8,
    name: String,
    pub(in crate::app::image_upload) endpoint: String,
    #[serde(default)]
    file_field: String,
    #[serde(default)]
    url_pointer: String,
    #[serde(default)]
    auth_header: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    fields: std::collections::BTreeMap<String, String>,
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && s != "."
        && s != ".."
}
fn header_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "authorization"
        || (lower.starts_with("x-") && identifier(name) && !lower.starts_with("x-amz-"))
}

impl Plugin {
    pub(in crate::app::image_upload) fn validate(&self) -> Result<(), Failure> {
        base_url(&self.endpoint)?;
        if self.version != 1
            || self.name.is_empty()
            || self.name.len() > 80
            || !matches!(self.method.as_str(), "" | "POST" | "PUT")
            || !self.file_field.is_empty() && !identifier(&self.file_field)
            || !self.auth_header.is_empty() && !header_name(&self.auth_header)
            || !self.url_pointer.is_empty() && !self.url_pointer.starts_with('/')
            || self.fields.len() > 16
            || self
                .fields
                .iter()
                .any(|(k, v)| !identifier(k) || v.len() > 512 || v.chars().any(char::is_control))
        {
            return Err(Failure::Config);
        }
        Ok(())
    }
}

pub(in crate::app::image_upload) fn base_url(url: &str) -> Result<&str, Failure> {
    let clean = url.trim_end_matches('/');
    if !clean.is_ascii()
        || clean.contains(['?', '#', '@', '%'])
        || clean.split('/').any(|p| p == ".." || p == ".")
        || link(clean).is_err()
    {
        return Err(Failure::Config);
    }
    Ok(clean)
}

fn secret(p: &Profile) -> Result<String, Failure> {
    vault::read(&p.account()?)
}

struct Request {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    receipt: Receipt,
}

enum Receipt {
    Public(String),
    Json(String),
    Github(Option<String>),
}

impl Request {
    fn finish(&self, reply: &[u8]) -> Outcome {
        let at = reply
            .iter()
            .rposition(|b| *b == b'\n')
            .ok_or(Failure::Unknown)?;
        let status = &reply[at + 1..];
        if matches!(
            status,
            b"400" | b"401" | b"403" | b"404" | b"405" | b"413" | b"415" | b"422" | b"429"
        ) {
            return Err(Failure::Rejected);
        }
        if !matches!(status, [b'2', b'0'..=b'9', b'0'..=b'9']) {
            return Err(Failure::Unknown);
        }
        let body = &reply[..at];
        let pointer = match &self.receipt {
            Receipt::Public(url) => {
                if !matches!(status, b"200" | b"201" | b"204")
                    || !body.iter().all(u8::is_ascii_whitespace)
                {
                    return Err(Failure::Unknown);
                }
                return link(url);
            }
            Receipt::Github(_) if status != b"201" => return Err(Failure::Unknown),
            Receipt::Github(Some(url)) => return link(url),
            Receipt::Github(None) => "/content/download_url",
            Receipt::Json(pointer) => pointer.as_str(),
        };
        let data: Value = serde_json::from_slice(body).map_err(|_| Failure::Invalid)?;
        if data.get("success") == Some(&Value::Bool(false)) {
            return Err(Failure::Rejected);
        }
        // Private repository download URLs may carry temporary access tokens.
        if matches!(self.receipt, Receipt::Github(_))
            && data
                .pointer(pointer)
                .and_then(Value::as_str)
                .is_some_and(|url| url.contains('?'))
        {
            return Err(Failure::Invalid);
        }
        link(
            data.pointer(pointer)
                .and_then(Value::as_str)
                .ok_or(Failure::Invalid)?,
        )
    }

    fn send(&self, p: &Profile, cancelled: &AtomicBool, curl: Command) -> Outcome {
        self.deliver(cancelled, curl, || {
            if Book::load()?.current() == p {
                Ok(())
            } else {
                Err(Failure::Changed)
            }
        })
    }
    fn deliver(
        &self,
        cancelled: &AtomicBool,
        mut curl: Command,
        authorize: impl FnOnce() -> Result<(), Failure>,
    ) -> Outcome {
        let mut headers = String::new();
        for (name, value) in &self.headers {
            if value.chars().any(char::is_control) {
                return Err(Failure::Config);
            }
            headers.push_str(&format!("{name}: {value}\n"));
        }
        let snapshot = Snapshot::stage(&self.body, "bin").map_err(|_| Failure::Source)?;
        let path = snapshot.0.to_str().ok_or(Failure::Source)?;
        // Send headers over stdin, never argv, environment variables or a config file.
        curl.args([
            "--silent",
            "--globoff",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "90",
            "--max-redirs",
            "0",
            "--max-filesize",
            &MAX_REPLY.to_string(),
            "--request",
            self.method,
            "--header",
            "@-",
            "--data-binary",
            &format!("@{path}"),
            "--write-out",
            "\n%{http_code}",
            "--url",
            &self.url,
        ]);
        authorize()?;
        let (code, reply) =
            transfer(curl, headers.as_bytes(), cancelled).map_err(|err| match err {
                Failure::Unavailable => Failure::Transport,
                _ => err,
            })?;
        match code {
            0 => self.finish(&reply),
            5..=7 | 35 | 60 => Err(Failure::Transport),
            _ => Err(Failure::Unknown),
        }
    }
}

fn content_type(ext: &str) -> Result<&'static str, Failure> {
    match ext {
        "png" => Ok("image/png"),
        "jpeg" | "jpg" => Ok("image/jpeg"),
        "webp" => Ok("image/webp"),
        "gif" => Ok("image/gif"),
        "avif" => Ok("image/avif"),
        "bmp" => Ok("image/bmp"),
        _ => Err(Failure::Source),
    }
}

fn key(p: &Profile, name: &str) -> Result<String, Failure> {
    let prefix = p.value(Field::Prefix).trim_matches('/');
    if prefix.is_empty() {
        return Ok(name.into());
    }
    if !prefix.split('/').all(identifier) || prefix.len() > 512 {
        return Err(Failure::Config);
    }
    Ok(format!("{prefix}/{name}"))
}

fn storage_target(p: &Profile, object: &str) -> Result<(String, String, String), Failure> {
    let bucket = p.value(Field::Bucket);
    let region = if p.provider == Provider::R2 {
        "auto"
    } else {
        p.value(Field::Region)
    };
    if !identifier(bucket) || !identifier(region) || bucket.contains("..") || region.contains('.') {
        return Err(Failure::Config);
    }
    let mut path = format!("/{object}");
    let host = match p.provider {
        Provider::S3 => format!("{bucket}.s3.{region}.amazonaws.com"),
        Provider::Oss => format!("{bucket}.oss-{region}.aliyuncs.com"),
        Provider::Cos => format!("{bucket}.cos.{region}.myqcloud.com"),
        Provider::Qiniu => format!("{bucket}.s3.{region}.qiniucs.com"),
        Provider::R2 => {
            let id = p.value(Field::Account);
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Failure::Config);
            }
            path = format!("/{bucket}/{object}");
            format!("{id}.r2.cloudflarestorage.com")
        }
        Provider::Compatible => {
            let endpoint = base_url(p.value(Field::Endpoint))?.trim_start_matches("https://");
            if endpoint.contains('/') {
                return Err(Failure::Config);
            }
            path = format!("/{bucket}/{object}");
            endpoint.into()
        }
        _ => return Err(Failure::Config),
    };
    Ok((host, path, region.into()))
}

fn timestamp(seconds: i64) -> String {
    let (y, m, d, h, min, s) = crate::system::civil_from_unix_secs(seconds);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{s:02}Z")
}

fn storage(
    p: &Profile,
    bytes: &[u8],
    mime: &str,
    object: &str,
    token: &str,
    stamp: &str,
) -> Result<Request, Failure> {
    let access = p.value(Field::Access);
    if !identifier(access) {
        return Err(Failure::Config);
    }
    let (host, path, region) = storage_target(p, object)?;
    let url = format!("https://{host}{path}");
    base_url(&url)?;
    let domain = p.value(Field::Domain);
    let public = if !domain.is_empty() {
        format!("{}/{object}", base_url(domain)?)
    } else if matches!(p.provider, Provider::R2 | Provider::Qiniu) {
        return Err(Failure::Config);
    } else {
        url.clone()
    };
    let receipt = Receipt::Public(link(&public)?);
    let mut headers = plinth_config::sync::e2ee::sigv4_headers(
        "PUT", &path, "", &host, &region, "s3", access, token, bytes, stamp,
    );
    headers.push(("Content-Type".into(), mime.into()));
    Ok(Request {
        method: "PUT",
        url,
        headers,
        body: bytes.to_vec(),
        receipt,
    })
}

fn github(p: &Profile, bytes: &[u8], object: &str, token: &str) -> Result<Request, Failure> {
    let repo = p.value(Field::Repo);
    if repo.split('/').count() != 2 || !repo.split('/').all(identifier) {
        return Err(Failure::Config);
    }
    let mut data =
        json!({"message":"Upload image with Plinth","content":Base64::encode_string(bytes)});
    let branch = p.value(Field::Branch);
    if !branch.is_empty() {
        data["branch"] = Value::String(branch.into())
    }
    let domain = p.value(Field::Domain);
    let public = if domain.is_empty() {
        None
    } else {
        Some(link(&format!("{}/{object}", base_url(domain)?))?)
    };
    Ok(Request {
        method: "PUT",
        url: format!("https://api.github.com/repos/{repo}/contents/{object}"),
        headers: vec![
            ("Authorization".into(), format!("Bearer {token}")),
            ("Content-Type".into(), "application/json".into()),
            ("Accept".into(), "application/vnd.github+json".into()),
            ("User-Agent".into(), "Plinth".into()),
        ],
        body: serde_json::to_vec(&data).map_err(|_| Failure::Source)?,
        receipt: Receipt::Github(public),
    })
}

fn api(
    p: &Profile,
    bytes: &[u8],
    mime: &str,
    name: &str,
    token: Option<&str>,
) -> Result<Request, Failure> {
    let plugin = if p.provider == Provider::Plugin {
        p.plugin.clone().ok_or(Failure::Config)?
    } else {
        Plugin {
            version: 1,
            name: "HTTP".into(),
            endpoint: p.value(Field::Endpoint).into(),
            file_field: p.value(Field::Part).into(),
            auth_header: p.value(Field::Header).into(),
            url_pointer: p.value(Field::Pointer).into(),
            method: String::new(),
            fields: Default::default(),
        }
    };
    plugin.validate()?;
    let boundary = format!("Plinth{}", random_id()?);
    let mut body = vec![];
    for (key, value) in &plugin.fields {
        write!(
            body,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
        )
        .map_err(|_| Failure::Source)?;
    }
    let field = if plugin.file_field.is_empty() {
        "file"
    } else {
        &plugin.file_field
    };
    write!(body,"--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: {mime}\r\n\r\n").map_err(|_|Failure::Source)?;
    body.extend_from_slice(bytes);
    write!(body, "\r\n--{boundary}--\r\n").map_err(|_| Failure::Source)?;
    let mut headers = vec![(
        "Content-Type".into(),
        format!("multipart/form-data; boundary={boundary}"),
    )];
    if let Some(token) = token {
        let auth = if plugin.auth_header.is_empty() {
            "Authorization"
        } else {
            &plugin.auth_header
        };
        headers.push((
            auth.to_owned(),
            if auth.eq_ignore_ascii_case("authorization") {
                format!("Bearer {token}")
            } else {
                token.to_owned()
            },
        ));
    }
    let pointer = if plugin.url_pointer.is_empty() {
        "/url".into()
    } else {
        plugin.url_pointer
    };
    Ok(Request {
        method: if plugin.method == "PUT" {
            "PUT"
        } else {
            "POST"
        },
        url: plugin.endpoint,
        headers,
        body,
        receipt: Receipt::Json(pointer),
    })
}

pub(super) fn upload(p: &Profile, bytes: &[u8], ext: &str, cancelled: &AtomicBool) -> Outcome {
    let name = format!("{}.{ext}", random_id()?);
    let mime = content_type(ext)?;
    let req = match p.provider {
        Provider::Github => github(p, bytes, &key(p, &name)?, &secret(p)?)?,
        Provider::Http | Provider::Plugin => {
            let token = p.credential.as_ref().map(|_| secret(p)).transpose()?;
            api(p, bytes, mime, &name, token.as_deref())?
        }
        _ => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Failure::Config)?;
            storage(
                p,
                bytes,
                mime,
                &key(p, &name)?,
                &secret(p)?,
                &timestamp(now.as_secs() as i64),
            )?
        }
    };
    req.send(p, cancelled, crate::web::curl())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile(provider: Provider) -> Profile {
        Profile {
            provider,
            ..Profile::default()
        }
    }
    #[test]
    fn native_providers_sign_the_exact_utc_path_and_return_public_urls() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(timestamp(0), "19700101T000000Z");
        let clock = timestamp(1704067200);
        assert_eq!(clock, "20240101T000000Z");
        for (provider, region, host, uri) in [
            (
                Provider::S3,
                "us-west-2",
                "photos.s3.us-west-2.amazonaws.com",
                "/notes/a.png",
            ),
            (
                Provider::Oss,
                "cn-hangzhou",
                "photos.oss-cn-hangzhou.aliyuncs.com",
                "/notes/a.png",
            ),
            (
                Provider::Cos,
                "ap-guangzhou",
                "photos.cos.ap-guangzhou.myqcloud.com",
                "/notes/a.png",
            ),
            (
                Provider::Qiniu,
                "cn-east-1",
                "photos.s3.cn-east-1.qiniucs.com",
                "/notes/a.png",
            ),
            (
                Provider::R2,
                "auto",
                "0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com",
                "/photos/notes/a.png",
            ),
            (
                Provider::Compatible,
                "custom-1",
                "objects.example.org",
                "/photos/notes/a.png",
            ),
        ] {
            let mut p = profile(provider);
            for (field, value) in [
                (Field::Region, region),
                (Field::Account, id),
                (Field::Endpoint, "https://objects.example.org"),
                (Field::Domain, "https://cdn.example.org/base/"),
                (Field::Bucket, "photos"),
                (Field::Access, "EXAMPLE"),
                (Field::Prefix, "notes/"),
            ] {
                p.set(field, value).unwrap();
            }
            let object = key(&p, "a.png").unwrap();
            let request = storage(&p, b"image", "image/png", &object, "test-key", &clock).unwrap();
            assert_eq!(request.method, "PUT");
            assert_eq!(request.url, format!("https://{host}{uri}"));
            assert!(request.headers.contains(&("Host".into(), host.into())));
            let signature = &request
                .headers
                .iter()
                .find(|(k, _)| k == "Authorization")
                .unwrap()
                .1;
            assert!(signature.contains(&format!("EXAMPLE/20240101/{region}/s3/aws4_request")));
            assert_eq!(
                request.finish(b"\n200").unwrap(),
                "https://cdn.example.org/base/notes/a.png"
            );
            assert_eq!(request.finish(b"\n202"), Err(Failure::Unknown));
            assert_eq!(request.finish(b"<Error/>\n200"), Err(Failure::Unknown));
            assert_eq!(request.finish(b"\n403"), Err(Failure::Rejected));
            assert_eq!(request.finish(b"\n302"), Err(Failure::Unknown));
            assert_eq!(request.finish(b"\n500"), Err(Failure::Unknown));
        }
    }

    #[test]
    fn github_creates_one_file_without_reading_or_overwriting_existing_contents() {
        let mut p = profile(Provider::Github);
        p.set(Field::Repo, "owner/photos").unwrap();
        p.set(Field::Branch, "notes").unwrap();
        let req = github(&p, b"abc", "demo/a.png", "example").unwrap();
        assert_eq!(
            req.url,
            "https://api.github.com/repos/owner/photos/contents/demo/a.png"
        );
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        assert_eq!(body["content"], "YWJj");
        assert_eq!(body["branch"], "notes");
        assert!(body.get("sha").is_none());
        assert!(!req.url.contains("example"));
        assert_eq!(
            req.finish(b"{\"content\":{\"download_url\":\"https://cdn.example.org/a.png\"}}\n201")
                .unwrap(),
            "https://cdn.example.org/a.png"
        );
        assert_eq!(req.finish(b"{}\n201"), Err(Failure::Invalid));
        p.set(Field::Repo, "owner/../bad").unwrap();
        assert!(github(&p, b"abc", "demo/a.png", "example").is_err());
    }

    #[test]
    fn http_and_plugin_multipart_use_only_the_configured_field_and_pointer() {
        for provider in [Provider::Http, Provider::Plugin] {
            let mut p = profile(provider);
            if provider == Provider::Plugin {
                p.plugin=Some(serde_json::from_value(json!({
                    "version":1,"name":"Demo","endpoint":"https://images.example.org/upload",
                    "fields":{"folder":"notes"},"fileField":"photo","urlPointer":"/data/0/src","authHeader":"X-Key"
                })).unwrap());
            } else {
                for (f, v) in [
                    (Field::Endpoint, "https://images.example.org/upload"),
                    (Field::Header, "X-Key"),
                    (Field::Part, "photo"),
                    (Field::Pointer, "/data/0/src"),
                ] {
                    p.set(f, v).unwrap();
                }
            }
            let req = api(
                &p,
                b"sample",
                "image/png",
                "demo.png",
                Some("example-token"),
            )
            .unwrap();
            assert!(
                req.headers
                    .contains(&("X-Key".into(), "example-token".into()))
            );
            let form = std::str::from_utf8(&req.body).unwrap();
            assert!(form.contains("name=\"photo\"; filename=\"demo.png\""));
            assert!(!form.contains("example-token"));
            assert_eq!(
                form.contains("name=\"folder\""),
                provider == Provider::Plugin
            );
            assert_eq!(
                req.finish(b"{\"data\":[{\"src\":\"https://cdn.example.org/test\"}]}\n200")
                    .unwrap(),
                "https://cdn.example.org/test"
            );
            assert_eq!(
                req.finish(b"{\"data\":[{\"src\":\"file:///local\"}]}\n200"),
                Err(Failure::Invalid)
            );
        }
        assert!(serde_json::from_value::<Plugin>(json!({"name":"bad","version":1,"endpoint":"https://images.example.org","command":"run"})).is_err());
        for invalid in [
            "http://images.example.org",
            "https://localhost/",
            "https://user:password@example.org",
            "https://example.org/?key=secret",
        ] {
            assert!(base_url(invalid).is_err(), "{invalid}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn http_transport_keeps_credentials_out_of_arguments() {
        let mut p = profile(Provider::Http);
        p.set(Field::Endpoint, "https://images.example.org/upload")
            .unwrap();
        let req = api(&p, b"test", "image/png", "a.png", Some("sample-token")).unwrap();
        let mut stub = Command::new("/bin/sh");
        stub.arg("-c")
            .arg(
                r#"
            case "$*" in *sample-token*) exit 8;; esac
            grep -q 'Authorization: Bearer sample-token' || exit 9
            for arg in "$@"; do
              case "$arg" in @-);; @*) file=$(echo "$arg" | cut -c2-);; esac
            done
            test -f "$file" && grep -q 'filename="a.png"' "$file" || exit 10
            printf '{"url":"https://images.example.org/a.png"}\n201'
        "#,
            )
            .arg("stub");
        assert_eq!(
            req.deliver(&AtomicBool::new(false), stub, || Ok(()))
                .unwrap(),
            "https://images.example.org/a.png"
        );
    }
}
