//! 查找的核心：匹配器、按打开文件的规则解码、遍历工作区目录，以及并行地逐块搜索文件。
//!
//! 文档、工作区和远端服务共用匹配与扫描。原生平台还提供目录遍历与服务端协议。

#[cfg(not(target_arch = "wasm32"))]
mod engine;
#[cfg(not(target_arch = "wasm32"))]
mod exclude;
mod file;
#[cfg(not(target_arch = "wasm32"))]
pub mod host;
mod lines;
mod matcher;
#[cfg(not(target_arch = "wasm32"))]
mod query;
mod queue;
mod scan;
pub mod text;
#[cfg(not(target_arch = "wasm32"))]
mod walk;

#[cfg(not(target_arch = "wasm32"))]
pub use engine::{Budget, MAX_THREADS, Scope, Searcher, search_parallel};
#[cfg(not(target_arch = "wasm32"))]
pub use exclude::{DEFAULT_EXCLUDE, Rules, excluded, rules_for, set_exclude};
pub use file::{
    BINARY_SNIFF, LARGE_FILE, LINE_CAP, OPEN_LIMIT, complete_prefix, looks_binary, visible_len,
};
pub use lines::{LineMatch, for_each_line, preview as match_preview, search_lines};
pub use matcher::*;
#[cfg(not(target_arch = "wasm32"))]
pub use query::{Filter, GlobError, Query};
pub use queue::SearchQueue;
pub use scan::{LocalMatches, search_file, search_local_file, search_local_versioned};
#[cfg(not(target_arch = "wasm32"))]
pub use walk::{
    DEPENDENCY_FOLDERS, MATCHER_DIRS, Probe, dependency_folders, descend, gather, is_repository,
    natural_cmp, nested_repositories, probe, slashed, walker, walker_with_ignored,
};

/// 目录遍历已排除工作区元数据。仅符号链接还需检查解析后的路径和文件类型。
pub fn is_listed_file(kind: impl Into<plinth_backend::fs::Kind>, path: &std::path::Path) -> bool {
    let kind = kind.into();
    #[cfg(not(target_arch = "wasm32"))]
    if kind.is_symlink() {
        return plinth_backend::local::is_searchable_file_link(path);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = path;
    kind.is_file()
}

/// 增量搜索没有经过目录遍历，需单独检查路径。远端文件的链接由所在主机解析。
pub fn is_search_target(path: &std::path::Path) -> bool {
    !plinth_backend::is_workspace_metadata(path)
        && (plinth_backend::is_remote(path)
            || !plinth_backend::fs::is_symlink(path)
            || is_listed_file(plinth_backend::fs::Kind::Symlink, path))
}
