#![cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
//! Plinth 私有字库。目录随应用发布，只有点击下载才访问上游。
use std::collections::BTreeMap;

pub(crate) mod advice;

use crate::app::settings::FontFilter;
use plinth_render::FontFamily;

#[cfg(not(target_arch = "wasm32"))]
mod catalog;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
mod imports;
#[cfg(not(target_arch = "wasm32"))]
mod storage;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::desktop::{Change, Download, PACKAGES, import, specimens};
#[cfg(target_arch = "wasm32")]
pub(crate) static PACKAGES: &[Package] = &[];

pub(crate) fn size_label(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

#[derive(Debug)]
pub(crate) struct Asset {
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug)]
enum License {
    Remote(Asset),
    Bundled(&'static [&'static str]),
}

#[derive(Debug)]
pub(crate) struct Package {
    id: &'static str,
    pub family: &'static str,
    pub label: &'static str,
    pub tags: &'static [FontFilter],
    pub source: Asset,
    license: License,
    member: Option<&'static str>,
    filename: &'static str,
    pub bytes: u64,
    sha256: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    Network,
    Integrity,
    Archive,
    Disk,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Progress(u8),
    Failed(Failure),
}

#[derive(Debug)]
pub(crate) enum Managed {
    Download(usize),
    Import(String),
}

/// 所有窗口共享同一份下载进度。关闭设置窗口不会丢弃后台任务的结果。
#[derive(Default, Debug)]
pub(crate) struct Library {
    pub tag_edits: advice::TagEdits,
    pub imported: BTreeMap<String, FontFamily>,
    pub importing: bool,
    pub installed: BTreeMap<usize, FontFamily>,
    pub transfers: BTreeMap<usize, Status>,
    /// 关闭设置窗口后也能完成应用。改选只取消对应位置的意图，不终止共享下载。
    #[cfg(not(target_arch = "wasm32"))]
    pub pending: std::collections::HashMap<crate::layout::QuickFont, usize>,
}

impl Library {
    // 只按已注册的字族名查找私有副本，避免别名命中同名的其他字体。
    pub fn owns(&self, family: &str) -> bool {
        self.imported.contains_key(family) || self.installed.values().any(|f| f.name == family)
    }
}
