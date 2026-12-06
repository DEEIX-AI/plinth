//! 按工作区目录记录远端同步配置：持久化于配置目录下的 `sync-profiles.json`。
//!
//! 凭据（Token、S3 Secret、WebDAV 密码、E2EE 主口令）绝不写入本文件，只存入受权限保护的 [`super::credentials::CredentialStore`]。

use std::path::{Path, PathBuf};

use crate::files::{canonicalize, config_dir, write_atomic};
use crate::json::Json;

/// 返回同步配置文件路径（`<config_dir>/sync-profiles.json`）。
pub fn sync_profiles_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("sync-profiles.json"))
}

/// 同步通道类型（非系统云盘的自托管或版本库同步）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncChannelKind {
    /// 本地已有 `.git` 版本库。
    GitLocal,
    /// 无 `.git` 目录的 GitHub 私有仓库 Contents API 直连同步。
    GithubApi,
    /// S3 兼容对象存储（Cloudflare R2、OSS、COS、MinIO 等）或 Cloudflare Workers 自托管网关。
    S3,
    /// 标准 WebDAV（坚果云、NAS 等）。
    WebDav,
}

impl SyncChannelKind {
    /// 全部选项。
    pub const ALL: [Self; 4] = [Self::GitLocal, Self::GithubApi, Self::S3, Self::WebDav];

    /// 配置文件中的序列化字符串。
    pub fn name(self) -> &'static str {
        match self {
            Self::GitLocal => "git-local",
            Self::GithubApi => "github-api",
            Self::S3 => "s3",
            Self::WebDav => "webdav",
        }
    }

    fn from_name(raw: &str) -> Option<Self> {
        match raw {
            "git-local" => Some(Self::GitLocal),
            "github-api" => Some(Self::GithubApi),
            "s3" => Some(Self::S3),
            "webdav" => Some(Self::WebDav),
            _ => None,
        }
    }
}

/// 单个本地目录绑定的远端同步配置（不含敏感凭据）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSyncProfile {
    /// 本地工作区根目录。
    pub folder: PathBuf,
    /// 同步通道类型。
    pub channel: SyncChannelKind,
    /// 是否启用该目录的同步绑定。
    pub enabled: bool,
    /// 远端服务地址（S3 endpoint、WebDAV 根 URL 或 GitHub API 基准地址）。
    pub remote_url: String,
    /// 存储桶名或 GitHub `owner/repo`。
    pub bucket_or_repo: String,
    /// 远端对象前缀或 Git 分支名。
    pub prefix_or_branch: String,
    /// S3 区域名（如 `auto`、`us-east-1`、`cn-hangzhou`）。
    pub region: String,
    /// 是否开启客户端端到端加密（E2EE）。
    pub e2ee_enabled: bool,
    /// 上次同步完成时的 Unix 秒级时间戳。
    pub last_synced_unix: Option<u64>,
}

/// 全部目录的同步配置集合。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncProfiles {
    /// 已配置的同步目录列表。
    pub profiles: Vec<FolderSyncProfile>,
}

impl SyncProfiles {
    /// 返回空配置列表（供测试和 `wasm32` 使用）。
    pub fn defaults() -> Self {
        Self::default()
    }

    /// 从默认路径读取 `sync-profiles.json`。
    pub fn load() -> Self {
        let Some(path) = sync_profiles_path() else {
            return Self::defaults();
        };
        match plinth_backend::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::defaults(),
        }
    }

    /// 解析 `sync-profiles.json` 文本。
    pub fn parse(text: &str) -> Self {
        let Some((root, _)) = Json::parse_jsonc(text) else {
            return Self::defaults();
        };
        let Some(obj) = root.as_object() else {
            return Self::defaults();
        };
        let Some(arr) = obj.get("profiles").and_then(Json::as_array) else {
            return Self::defaults();
        };
        let mut profiles = Vec::new();
        for item in arr {
            if let Some(p) = parse_profile(item) {
                profiles.push(p);
            }
        }
        Self { profiles }
    }

    /// 序列化为格式化 JSON。
    pub fn to_json(&self) -> String {
        let items: Vec<Json> = self.profiles.iter().map(profile_to_json).collect();
        let root = Json::object([("profiles", Json::Array(items))]);
        format!("{}\n", root.write(0))
    }

    /// 写入到指定路径。
    ///
    /// # Errors
    /// 创建父目录或原子写盘失败时返回 I/O 错误。
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &self.to_json())
    }

    /// 写入默认配置文件路径。
    ///
    /// # Errors
    /// 无法确定配置目录或写盘失败时返回 I/O 错误。
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = sync_profiles_path() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "config dir unavailable",
            ));
        };
        self.save_to(&path)
    }

    /// 查找指定工作区目录对应的同步配置（自动规范化比较）。
    pub fn for_folder(&self, folder: &Path) -> Option<&FolderSyncProfile> {
        let target = canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        self.profiles
            .iter()
            .find(|p| p.folder == folder || p.folder == target)
    }

    /// 新增或更新一个工作区的同步配置。
    pub fn upsert(&mut self, mut profile: FolderSyncProfile) {
        profile.folder = canonicalize(&profile.folder).unwrap_or(profile.folder);
        if let Some(slot) = self
            .profiles
            .iter_mut()
            .find(|p| p.folder == profile.folder)
        {
            *slot = profile;
        } else {
            self.profiles.push(profile);
        }
    }

    /// 移除指定工作区的同步配置，返回是否实际删除了条目。
    pub fn remove(&mut self, folder: &Path) -> bool {
        let target = canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let before = self.profiles.len();
        self.profiles
            .retain(|p| p.folder != folder && p.folder != target);
        self.profiles.len() != before
    }
}

fn parse_profile(item: &Json) -> Option<FolderSyncProfile> {
    let obj = item.as_object()?;
    let folder = obj
        .get("folder")
        .and_then(Json::as_str)
        .map(PathBuf::from)?;
    let channel = obj
        .get("channel")
        .and_then(Json::as_str)
        .and_then(SyncChannelKind::from_name)?;
    Some(FolderSyncProfile {
        folder,
        channel,
        enabled: obj.get("enabled").and_then(Json::as_bool).unwrap_or(true),
        remote_url: obj
            .get("remoteUrl")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned(),
        bucket_or_repo: obj
            .get("bucketOrRepo")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned(),
        prefix_or_branch: obj
            .get("prefixOrBranch")
            .and_then(Json::as_str)
            .unwrap_or("")
            .to_owned(),
        region: obj
            .get("region")
            .and_then(Json::as_str)
            .unwrap_or("auto")
            .to_owned(),
        e2ee_enabled: obj
            .get("e2eeEnabled")
            .and_then(Json::as_bool)
            .unwrap_or(true),
        last_synced_unix: obj
            .get("lastSyncedUnix")
            .and_then(Json::as_number)
            .filter(|n| *n >= 0.0)
            .map(|n| n as u64),
    })
}

fn profile_to_json(p: &FolderSyncProfile) -> Json {
    let mut fields = vec![
        ("folder", Json::String(p.folder.display().to_string())),
        ("channel", Json::String(p.channel.name().to_owned())),
        ("enabled", Json::Bool(p.enabled)),
        ("remoteUrl", Json::String(p.remote_url.clone())),
        ("bucketOrRepo", Json::String(p.bucket_or_repo.clone())),
        ("prefixOrBranch", Json::String(p.prefix_or_branch.clone())),
        ("region", Json::String(p.region.clone())),
        ("e2eeEnabled", Json::Bool(p.e2ee_enabled)),
    ];
    if let Some(ts) = p.last_synced_unix {
        fields.push(("lastSyncedUnix", Json::Number(ts as f64)));
    }
    Json::object(fields)
}
