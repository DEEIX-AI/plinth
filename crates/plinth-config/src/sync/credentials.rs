//! 独立凭据隔离存储：绝不写入 `config.json`、`state.json` 或任何日志，Unix 下强制 `0600` 权限。

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[cfg(not(unix))]
use crate::files::write_atomic_bytes;
use crate::files::{canonicalize, config_dir};
use crate::json::Json;

/// 返回独立凭据文件路径（`<config_dir>/credentials.json`）。
pub fn credentials_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("credentials.json"))
}

/// 单个同步绑定对应的敏感凭据；`Debug` 输出对所有字段自动脱敏。
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SyncCredentials {
    /// GitHub OAuth / Personal Access Token。
    pub token: Option<String>,
    /// `WebDAV` 用户名。
    pub username: Option<String>,
    /// `WebDAV` 密码。
    pub password: Option<String>,
    /// S3 Access Key ID。
    pub access_key: Option<String>,
    /// S3 Secret Access Key。
    pub secret_key: Option<String>,
    /// 客户端端到端加密（E2EE）主口令。
    pub e2ee_passphrase: Option<String>,
}

impl fmt::Debug for SyncCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let redact = |v: &Option<String>| {
            if v.is_some() {
                Some("[REDACTED]")
            } else {
                None
            }
        };
        f.debug_struct("SyncCredentials")
            .field("token", &redact(&self.token))
            .field("username", &self.username)
            .field("password", &redact(&self.password))
            .field("access_key", &redact(&self.access_key))
            .field("secret_key", &redact(&self.secret_key))
            .field("e2ee_passphrase", &redact(&self.e2ee_passphrase))
            .finish()
    }
}

/// 按规范化目录键索引的隔离凭据库。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CredentialStore {
    entries: BTreeMap<String, SyncCredentials>,
}

impl CredentialStore {
    /// 从默认路径读取隔离凭据。
    pub fn load() -> Self {
        let Some(path) = credentials_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    /// 从指定路径读取隔离凭据。
    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = plinth_backend::fs::read_to_string(path) else {
            return Self::default();
        };
        let Some(root) = Json::parse(&text) else {
            return Self::default();
        };
        let Some(obj) = root.as_object() else {
            return Self::default();
        };
        let mut entries = BTreeMap::new();
        for (k, v) in obj {
            if let Some(cred) = parse_cred(v) {
                entries.insert(k.clone(), cred);
            }
        }
        Self { entries }
    }

    /// 查询工作区对应的凭据。
    pub fn get(&self, folder: &Path) -> Option<&SyncCredentials> {
        let key = folder_key(folder);
        self.entries
            .get(&key)
            .or_else(|| self.entries.get(&folder.display().to_string()))
    }

    /// 写入或更新工作区对应的凭据。
    pub fn set(&mut self, folder: &Path, cred: SyncCredentials) {
        self.entries.insert(folder_key(folder), cred);
    }

    /// 删除工作区对应的凭据。
    pub fn remove(&mut self, folder: &Path) -> bool {
        let removed_norm = self.entries.remove(&folder_key(folder)).is_some();
        let removed_raw = self.entries.remove(&folder.display().to_string()).is_some();
        removed_norm || removed_raw
    }

    /// 以严格的受限权限（Unix `0600`）原子写入指定路径。
    ///
    /// # Errors
    /// 创建父目录、设置 `0600` 权限或写盘失败时返回 I/O 错误。
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let map = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), cred_to_json(v)));
        let json = format!("{}\n", Json::Object(map.collect()).write(0));
        write_secret_file(path, json.as_bytes())
    }

    /// 写入默认隔离凭据路径。
    ///
    /// # Errors
    /// 无法确定配置目录、设置权限或写盘失败时返回 I/O 错误。
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = credentials_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "config dir unavailable",
            ));
        };
        self.save_to(&path)
    }
}

fn folder_key(folder: &Path) -> String {
    canonicalize(folder)
        .unwrap_or_else(|_| folder.to_path_buf())
        .display()
        .to_string()
}

fn write_secret_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        use std::sync::atomic::{AtomicU64, Ordering};

        static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;
        let temp = parent.join(format!(
            ".credentials.{}.{}.tmp",
            std::process::id(),
            TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true).mode(0o600);
        let result = (|| {
            let mut file = opts.open(&temp)?;
            file.write_all(bytes)?;
            crate::files::sync_file(&file)?;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
            crate::files::replace_file(&temp, path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            crate::files::sync_dir(parent);
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }
    #[cfg(not(unix))]
    {
        write_atomic_bytes(path, bytes)
    }
}

fn parse_cred(val: &Json) -> Option<SyncCredentials> {
    let obj = val.as_object()?;
    let str_opt = |k: &str| obj.get(k).and_then(Json::as_str).map(str::to_owned);
    Some(SyncCredentials {
        token: str_opt("token"),
        username: str_opt("username"),
        password: str_opt("password"),
        access_key: str_opt("accessKey"),
        secret_key: str_opt("secretKey"),
        e2ee_passphrase: str_opt("e2eePassphrase"),
    })
}

fn cred_to_json(c: &SyncCredentials) -> Json {
    let mut fields = Vec::new();
    let mut push = |k: &'static str, v: &Option<String>| {
        if let Some(s) = v {
            fields.push((k, Json::String(s.clone())));
        }
    };
    push("token", &c.token);
    push("username", &c.username);
    push("password", &c.password);
    push("accessKey", &c.access_key);
    push("secretKey", &c.secret_key);
    push("e2eePassphrase", &c.e2ee_passphrase);
    Json::object(fields)
}
