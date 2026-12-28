//! Discover installed resource packages (`plugin.json` only).
//! JSON labels are resolved later, after the active UI language has been selected.
use plinth_config::plugin::authoring::MANIFEST_FILE;
use std::path::Path;

use super::super::*;
use super::PendingPlugin;

impl ExtensionRegistry {
    pub(super) fn scan_assets(&mut self, root: &Path) -> Vec<PendingPlugin> {
        let mut pending = Vec::new();
        self.clear_assets();
        use std::fs;

        let Ok(read_dir) = fs::read_dir(root) else {
            return pending;
        };
        let mut dirs = Vec::new();
        for entry in read_dir.flatten() {
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path)
                && meta.is_dir()
                && !meta.file_type().is_symlink()
            {
                dirs.push(path);
            }
        }
        // 语言匹配和最终登记都使用这一顺序。
        dirs.sort();
        self.backups = plinth_plugin::backups(root);

        for dir in dirs {
            let folder_id = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if folder_id.starts_with('.') {
                continue;
            }
            if fs::symlink_metadata(dir.join(MANIFEST_FILE)).is_err()
                && !self.state.is_enabled(&folder_id)
            {
                continue;
            }
            let scanned = plinth_plugin::scan(&dir).and_then(|p| {
                p.check_resources()?;
                Ok(p)
            });
            if let Ok(p) = &scanned
                && self.state.is_enabled(&folder_id)
            {
                for (loc, _coverage) in p.localizations_for(&folder_id) {
                    self.collect_language(&folder_id, loc.clone());
                }
            }
            pending.push(PendingPlugin {
                dir,
                folder: folder_id,
                scanned,
            });
        }
        pending
    }
}
