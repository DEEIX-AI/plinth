//! 单文件窗口沿用编辑界面，按需浏览父目录，独立保存窗口位置。

use std::path::PathBuf;

use winit::application::ApplicationHandler;
use winit::event_loop::ActiveEventLoop;

use plinth_config::{ExternalFileOpen, State};
use plinth_editor::Editor;

use crate::app::App;
use crate::bench::Bench;
use crate::cli::Target;

use super::{Plinth, WindowKey};

/// 外部文件／目录唤起时的窗口分配方案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExternalOpenPlan {
    /// 在已有窗口打开。
    ExistingWindow(WindowKey),
    /// 新建常规工作区或空白窗口（可选带工作区目录）。
    NewWindow(Option<PathBuf>),
    /// 在单文件窗口逐个打开外部文件。
    Standalone,
}

impl Plinth {
    pub(super) fn active_external_file_open(&self) -> ExternalFileOpen {
        self.active_key()
            .and_then(|key| self.windows.iter().find(|s| s.key == key))
            .or_else(|| self.windows.first())
            .and_then(|slot| slot.app.config.external_file_open)
            .unwrap_or_default()
    }

    /// 根据当前窗口状态与 `editor.externalFileOpen` 设置，计算外部唤起 `targets` 的路由方案。
    pub(crate) fn external_open_plan(&mut self, targets: &[Target]) -> ExternalOpenPlan {
        let has_dir = targets.iter().any(|t| plinth_backend::fs::is_dir(&t.path));
        if targets.is_empty() || has_dir {
            return match self.window_for(targets) {
                Ok(key) => ExternalOpenPlan::ExistingWindow(key),
                Err(folder) => ExternalOpenPlan::NewWindow(folder),
            };
        }

        let first = &targets[0].path;
        let mode = self.active_external_file_open();
        if mode == ExternalFileOpen::Standalone {
            // 打开相邻文件或恢复草稿后，目标可能在任一窗口的后台标签中。
            let path = plinth_editor::canonical_path(first);
            let active = self.active_key();
            let existing = self
                .windows
                .iter()
                .filter(|slot| !slot.app.window.hidden)
                .filter_map(|slot| {
                    let doc = slot.app.open_document(&path)?;
                    Some((slot.key, doc.is_dirty()))
                })
                .max_by_key(|&(key, dirty)| (dirty, Some(key) == active));
            if let Some((key, _)) = existing {
                return ExternalOpenPlan::ExistingWindow(key);
            }
        }
        if let Some(key) = self.shared.window_containing(first) {
            return ExternalOpenPlan::ExistingWindow(key);
        }

        match mode {
            ExternalFileOpen::Standalone => {
                if let Some(ws_root) = self.recorded_workspace_for(first) {
                    if let Some(key) = self.shared.window_with(&ws_root, None) {
                        return ExternalOpenPlan::ExistingWindow(key);
                    }
                    let backup = self
                        .template
                        .as_ref()
                        .and_then(|t| t.backup_root.as_deref());
                    if crate::workspace_needs_recovery(backup, &ws_root, first) {
                        return ExternalOpenPlan::NewWindow(Some(ws_root));
                    }
                }
                ExternalOpenPlan::Standalone
            }
            ExternalFileOpen::NewTab => {
                let active = self.active_key();
                if let Some(key) = active
                    .and_then(|k| self.windows.iter().find(|s| s.key == k))
                    .filter(|s| !s.app.window.standalone_doc && !s.app.window.hidden)
                    .map(|s| s.key)
                    .or_else(|| {
                        self.windows
                            .iter()
                            .find(|s| !s.app.window.standalone_doc && !s.app.window.hidden)
                            .map(|s| s.key)
                    })
                {
                    return ExternalOpenPlan::ExistingWindow(key);
                }
                ExternalOpenPlan::NewWindow(None)
            }
            ExternalFileOpen::NewWindow => {
                let ws = self.recorded_workspace_for(first);
                if let Some(ws_root) = &ws
                    && let Some(key) = self.shared.window_with(ws_root, None)
                {
                    return ExternalOpenPlan::ExistingWindow(key);
                }
                ExternalOpenPlan::NewWindow(ws)
            }
        }
    }
    /// 在单文件窗口打开文件，已打开的标签直接聚焦。
    pub(super) fn open_standalone_file(
        &mut self,
        event_loop: &ActiveEventLoop,
        path: PathBuf,
    ) -> Option<WindowKey> {
        let path = plinth_config::files::canonicalize(&path).unwrap_or(path);
        if let Some(existing) = self.windows.iter().find(|slot| {
            slot.app.window.standalone_doc
                && !slot.app.window.hidden
                && slot.app.open_document(&path).is_some()
        }) {
            let key = existing.key;
            if let Some(app) = self.by_key(key) {
                app.open_files(&[Target {
                    path,
                    line: None,
                    col: None,
                }]);
            }
            self.active = Some(key);
            return Some(key);
        }

        let template = self.template.clone();
        let from = self.active_key().and_then(|key| {
            let slot = self.windows.iter().find(|s| s.key == key)?;
            Some((
                slot.app.config.clone(),
                slot.app.cascade_from(),
                slot.app.shared_glyphs(),
            ))
        });
        let (config, cascade, glyphs) = from.unwrap_or_default();
        let mut editor = Editor::default();
        editor.tab_width = config.tab_width.unwrap_or(editor.tab_width);
        editor.set_markdown_indent(
            config
                .markdown_indent_size
                .map(plinth_config::MarkdownIndentSize::spaces),
        );
        let (key, proxy) = self.reserve();
        let mut app = App::new(editor, proxy, Bench::off(), config);
        if let Some(t) = &template {
            app.store.config_path = t.config_path.clone();
            app.state = (t.state_path.as_deref())
                .map(State::load_from)
                .unwrap_or_default();
            app.store.state_path = t.state_path.clone();
            app.backup.root = t.backup_root.clone();
        }
        app.init_standalone_doc();
        app.editor.diff_unified = app.config.diff_inline == Some(true);
        App::apply_preview_state(&mut app.editor, &app.state);
        App::apply_markdown_default_view(&mut app.editor, &app.config, &app.state);
        // 第一个独立文档优先使用自己的位置，不能被工作区的层叠偏移覆盖。
        // 已有独立文档时仍错开窗口，避免看起来只打开了一篇。
        let previous = self
            .windows
            .iter()
            .rev()
            .find(|s| s.app.window.standalone_doc && !s.app.window.hidden);
        app.opening.cascade = match previous {
            Some(slot) => slot.app.cascade_from().or(cascade),
            None if app.saved_window_frame().and_then(|f| f.position).is_some() => None,
            None => cascade,
        };
        app.opening.glyphs_from = glyphs;
        self.add(key, app);
        self.active = Some(key);
        let app = self.by_key(key)?;
        app.open_path(&path);
        app.resumed(event_loop);
        let created = app.window_id().is_some();
        if created {
            app.raise();
        }
        self.refresh_shared();
        created.then_some(key)
    }
}
