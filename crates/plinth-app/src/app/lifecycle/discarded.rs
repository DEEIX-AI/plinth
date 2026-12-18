//! 放弃（Discard）含未保存修改的文档时的临时草稿归档与过期清理。
//!
//! 用户在保存提示框点击「不保存」时，将非空内容按关闭时间戳快照保存到独立恢复目录，
//! 并按 [`DISCARDED_RETENTION`] 自动清理过期文件，防止误点丢失未保存文本。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use plinth_editor::DocumentId;

use super::*;

/// 放弃草稿的保留时长（30 天）。
pub(crate) const DISCARDED_RETENTION: Duration = Duration::from_secs(30 * 24 * 60 * 60);

impl App {
    /// 返回状态目录中的草稿恢复目录。
    pub(crate) fn discarded_drafts_dir(&self) -> Option<PathBuf> {
        plinth_config::files::discarded_drafts_dir()
    }

    /// 将 `ids` 中含非空修改内容的文档写入临时草稿恢复目录，并清理超过 30 天的旧快照。
    ///
    /// 仅作为尽力而为的安全网：单文件写入失败不会阻断标签关闭或退出。
    pub(in crate::app) fn archive_discarded_drafts(&mut self, ids: &[DocumentId]) {
        if ids.is_empty() {
            return;
        }
        let Some(dir) = self.discarded_drafts_dir() else {
            return;
        };
        let mut candidates = Vec::new();
        for &id in ids {
            let Some(doc) = self.editor.document(id) else {
                continue;
            };
            if doc.is_dirty()
                && doc.holds_file_text()
                && plinth_core::Lines::end_pos(doc.text()) > 0
            {
                candidates.push(id);
            }
        }
        if candidates.is_empty() {
            return;
        }
        if plinth_config::files::ensure_private_dir(&dir).is_err() {
            return;
        }
        prune_discarded_drafts(&dir, SystemTime::now(), DISCARDED_RETENTION);

        let now = crate::system::local_time();
        for id in candidates {
            let Some(doc) = self.editor.document(id) else {
                continue;
            };
            let dest = unique_discarded_path(&dir, doc, now);
            let _ = doc.write_copy(&dest);
        }
    }

    /// 在系统文件管理器中打开「未保存草稿恢复目录」（不存在时先创建并顺带清理过期文件）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn open_discarded_drafts_dir(&mut self) {
        let Some(dir) = self.discarded_drafts_dir() else {
            self.flash(plinth_i18n::t!(
                "settings-link-open-failed",
                error = "missing state directory"
            ));
            return;
        };
        if let Err(error) = plinth_config::files::ensure_private_dir(&dir) {
            self.flash(plinth_i18n::t!(
                "settings-link-open-failed",
                error = error.to_string()
            ));
            return;
        }
        prune_discarded_drafts(&dir, SystemTime::now(), DISCARDED_RETENTION);
        if cfg!(test) {
            return;
        }
        if let Err(error) = crate::system::open_with_default_app(&dir) {
            self.flash(plinth_i18n::t!(
                "settings-link-open-failed",
                error = error.to_string()
            ));
        }
    }
}

/// 删除 `dir` 中修改时间早于 `now - max_age` 的过期草稿快照。
#[allow(
    clippy::disallowed_methods,
    reason = "local discarded drafts directory stores snapshots on local disk"
)]
pub(crate) fn prune_discarded_drafts(dir: &Path, now: SystemTime, max_age: Duration) {
    let Ok(entries) = plinth_backend::fs::read_dir(dir) else {
        return;
    };
    let cutoff = now.checked_sub(max_age);
    let Some(cutoff) = cutoff else {
        return;
    };
    for entry in entries.flatten() {
        if entry.kind != plinth_backend::fs::Kind::File {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if let Ok(modified) = meta.modified()
            && modified < cutoff
        {
            let _ = plinth_backend::fs::remove_file(&path);
        }
    }
}

fn unique_discarded_path(
    dir: &Path,
    doc: &plinth_editor::Document,
    (y, mo, d, h, m, s): (i32, i32, i32, i32, i32, i32),
) -> PathBuf {
    let raw_name = match &doc.path {
        Some(path) => plinth_editor::display_name(path).into_owned(),
        None if doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown) => {
            "untitled.md".to_owned()
        }
        None => "untitled.txt".to_owned(),
    };
    let path = Path::new(&raw_name);
    let raw_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("draft");
    let stem: String = raw_stem
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());
    let stamp = format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}");
    let mut index = 1usize;
    loop {
        let base = if index == 1 {
            format!("{stamp}-{stem}")
        } else {
            format!("{stamp}-{stem}-{index}")
        };
        let filename = match ext {
            Some(ext) => format!("{base}.{ext}"),
            None => base,
        };
        let candidate = dir.join(filename);
        if !plinth_backend::fs::exists(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_discarded_drafts_removes_expired_and_keeps_recent() {
        let dir =
            std::env::temp_dir().join(format!("plinth-discarded-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let old_file = dir.join("old.md");
        let fresh_file = dir.join("fresh.md");
        std::fs::write(&old_file, "stale").unwrap();
        std::fs::write(&fresh_file, "recent").unwrap();

        let now = SystemTime::now();
        let old_time = now - (DISCARDED_RETENTION + Duration::from_secs(60));
        std::fs::File::options()
            .write(true)
            .open(&old_file)
            .unwrap()
            .set_modified(old_time)
            .unwrap();

        prune_discarded_drafts(&dir, now, DISCARDED_RETENTION);
        assert!(!old_file.exists());
        assert!(fresh_file.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discarded_drafts_dir_stays_isolated_in_tests() {
        let mut app = crate::app::snapshot::blank_app(false);
        let dir = app.discarded_drafts_dir().expect("isolated drafts dir");
        let tmp = plinth_config::files::canonicalize(std::env::temp_dir())
            .unwrap_or_else(|_| std::env::temp_dir());
        let canon = plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        assert!(
            canon.starts_with(&tmp) || dir.starts_with(std::env::temp_dir()),
            "expected isolated temp dir, got {}",
            dir.display()
        );
        app.open_discarded_drafts_dir();
        assert!(dir.is_dir());
    }
}
