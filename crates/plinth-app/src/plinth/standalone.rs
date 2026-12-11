//! 无侧栏、无标签栏、无状态栏的纯净独立文档窗口管理。

use std::path::PathBuf;

use winit::application::ApplicationHandler;
use winit::event_loop::ActiveEventLoop;

use plinth_config::State;
use plinth_editor::Editor;

use crate::app::App;
use crate::bench::Bench;

use super::{Plinth, WindowKey};

impl Plinth {
    /// 在无侧栏、无标签栏、无状态栏的纯净独立窗口中打开单个文件；已打开同一文件的独立窗口直接聚焦。
    pub(super) fn open_standalone_file(
        &mut self,
        event_loop: &ActiveEventLoop,
        path: PathBuf,
    ) -> Option<WindowKey> {
        let path = plinth_config::files::canonicalize(&path).unwrap_or(path);
        if let Some(existing) = self.windows.iter().find(|slot| {
            slot.app.window.standalone_doc
                && !slot.app.window.hidden
                && slot
                    .app
                    .editor
                    .active()
                    .is_some_and(|doc| doc.path.as_deref() == Some(path.as_path()))
        }) {
            let key = existing.key;
            if let Some(app) = self.by_key(key) {
                app.raise();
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
        let (key, proxy) = self.reserve();
        let mut app = App::new(editor, proxy, Bench::off(), config);
        app.init_standalone_doc();
        if let Some(t) = &template {
            app.store.config_path = t.config_path.clone();
            app.state = (t.state_path.as_deref())
                .map(State::load_from)
                .unwrap_or_default();
            app.store.state_path = t.state_path.clone();
            app.backup.root = t.backup_root.clone();
        }
        app.editor.diff_unified = app.config.diff_inline == Some(true);
        App::apply_preview_state(&mut app.editor, &app.state);
        app.opening.cascade = cascade;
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
