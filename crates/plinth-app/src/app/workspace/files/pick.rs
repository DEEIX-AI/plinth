//! 系统文件面板的回调处理：路径选中、导入/导出/保存续接与门户失败提示。

#[cfg(all(unix, not(target_os = "macos")))]
use plinth_i18n::t;

use super::*;

impl App {
    /// 选择面板打不开：按取消处理，并说明原因；没有门户（`error` 为 `None`）时说明替代的办法。
    #[cfg(all(unix, not(target_os = "macos")))]
    pub(in crate::app) fn pick_failed(&mut self, kind: Pick, error: Option<&str>) {
        self.on_picked(kind, None);
        self.notify(
            NoticeKind::Error,
            match error {
                Some(error) => t!("workspace-picker-failed", error = error),
                None => t!("workspace-picker-unavailable").to_owned(),
            },
        );
    }

    /// 处理系统面板的选择结果：`path` 为选中的路径，用户取消时为 `None`。
    pub(in crate::app) fn on_picked(&mut self, kind: Pick, path: Option<PathBuf>) {
        // 关闭流程中的「保存」在等待这次另存为：保存成功后继续处理剩下的文档；
        // 取消或保存失败时放弃整个关闭。
        let continuation = match kind {
            Pick::SaveAs(id) => self
                .closing
                .continuation
                .take_if(|pending| pending.dirty.first().is_some_and(|entry| entry.id == id)),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::InstallTheme
            | Pick::PluginPackage { .. }
            | Pick::ImportFonts
            | Pick::AddSyncFolder
            | Pick::DefaultFileLocation
            | Pick::ImageFolder(_)
            | Pick::Export(..)
            | Pick::ExportPath(..)
            | Pick::Import(..)
            | Pick::MoveTo(_) => None,
            Pick::Open
            | Pick::OpenFolder
            | Pick::AddFolder
            | Pick::InsertImage(_)
            | Pick::AttachFile(_) => None,
        };

        let batch_draft =
            matches!(kind, Pick::SaveAs(id) if self.disk.save_all_drafts.front() == Some(&id));
        let Some(path) = path else {
            #[cfg(not(target_arch = "wasm32"))]
            if let Pick::ImageFolder(id) = kind {
                self.finish_image_picker(id, None);
            }
            if batch_draft {
                self.disk.save_all_drafts.clear();
            }
            return;
        };

        match kind {
            Pick::Open => {
                self.open_path(&path);
                self.note_opened_file(&path);
            }
            Pick::OpenFolder => self.open_path(&path),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::InstallTheme => self.install_theme_file(&path),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::PluginPackage { target, .. } => self.prepare_local_plugin(target, path),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::ImportFonts => self.font_import(path),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::AddSyncFolder => self.add_sync_folder(&path),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::DefaultFileLocation => self.set_default_file_location(Some(path)),
            #[cfg(not(target_arch = "wasm32"))]
            Pick::ImageFolder(id) => self.finish_image_picker(id, Some(path)),
            Pick::AddFolder => self.add_folder(&path),
            Pick::InsertImage(id) | Pick::AttachFile(id) => {
                if self.editor.active().is_none_or(|d| d.id != id) {
                    let Some(index) = self.editor.documents.iter().position(|d| d.id == id) else {
                        return;
                    };
                    self.activate_tab(index);
                }
                self.focus = Focus::Editor;
                if self.markdown_live() {
                    self.start_live_editing();
                }
                self.insert_picked_file(&path);
                if self.markdown_live() {
                    self.finish_live_edit();
                }
            }
            Pick::SaveAs(id) => {
                // 关闭确认和文件选择之间可能有新编辑。写入前先复核整次请求。
                if let Some(prompt) = continuation {
                    if self.close_needs_review(&prompt) {
                        return;
                    }
                    // 文件面板打开期间可能已撤销至空稿，避免创建或覆盖目标。
                    if !self.editor.document(id).is_some_and(|doc| doc.is_dirty())
                        || self.save_document(id, Some(path))
                    {
                        self.save_then_close(prompt);
                    }
                    return;
                }
                let saved = self.save_document(id, Some(path));
                if batch_draft {
                    if saved {
                        self.disk.save_all_drafts.pop_front();
                        self.pick_next_draft();
                    } else {
                        self.disk.save_all_drafts.clear();
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::Export(format, id) => {
                self.finish_export(format, id, path);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::ExportPath(format, source_path) => {
                self.finish_export_path(format, source_path, path);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::Import(format) => {
                self.finish_import(format, path);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Pick::MoveTo(paths) => {
                self.move_paths_to_dir(paths, path);
            }
        }

        self.request_redraw();
    }
}
