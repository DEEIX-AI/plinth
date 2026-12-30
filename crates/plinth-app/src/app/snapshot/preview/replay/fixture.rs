//! 回放共用的初始环境。按键、绘制时机和期望值由每条用例决定。
use super::*;

pub(super) const ENDINGS: [&str; 2] = ["\n", "\r\n"];

pub(super) fn no_animation(app: &mut App) {
    app.config.ui_animations = Some(false);
}

pub(super) fn focused_editor(app: &mut App) {
    app.window.focused = true;
    no_animation(app);
}

pub(super) fn manual_save(app: &mut App) {
    focused_editor(app);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
}

impl App {
    #[track_caller]
    pub(super) fn replay_doc(&self) -> &plinth_editor::Document {
        self.editor.active().expect("回放需要活动文档")
    }

    pub(super) fn parse_is_current(&self) -> bool {
        self.preview.markdown.is_checked(self.replay_doc())
    }
}

pub(super) fn stamp(app: &App) -> (plinth_editor::DocumentId, u64, u64) {
    let doc = app.replay_doc();
    (doc.id, doc.revision, doc.history.version())
}

// 同一线程会连续使用同名样稿。每轮结束时立即清理并检查结果，
// 断言失败时仍由 snapshot 的 ScratchDirs 兜底，避免掩盖原始错误。
pub(super) struct CaseDir(PathBuf);

impl CaseDir {
    pub(super) fn empty(name: &str) -> Self {
        Self(empty_folder(name))
    }

    pub(super) fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub(super) fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for CaseDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            std::fs::remove_dir_all(&self.0).expect("清理回放目录");
        }
    }
}

pub(super) fn open_case(
    name: &str,
    source: &str,
    anchor: &str,
    configure: impl FnOnce(&mut App),
) -> (App, CaseDir) {
    let (app, dir) = live_editing_doc(name, source, anchor, configure);
    (app, CaseDir(dir))
}

pub(super) fn preview_case(name: &str, source: &str) -> (App, CaseDir) {
    let (app, dir) = live_doc(name, source);
    (app, CaseDir(dir))
}
