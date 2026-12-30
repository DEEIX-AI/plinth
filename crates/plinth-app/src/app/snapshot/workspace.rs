//! 打开的目录与文件的测试：快速打开、全局搜索、侧栏与文件树、拖放、标签栏、现场的保存与
//! 恢复、目录监视。

use super::*;

impl App {
    fn use_theme_tabs(&mut self, style: plinth_config::TabStyle) {
        let theme = std::sync::Arc::make_mut(&mut self.theme.active);
        theme.layout.tab_style = Some(match style {
            plinth_config::TabStyle::Pill => plinth_theme::ThemeTabStyle::Pill,
            plinth_config::TabStyle::Joined => plinth_theme::ThemeTabStyle::Joined,
        });
    }
}

pub(super) mod doc_chrome;
mod external_changes;
mod failure_recovery;
mod file_io;
pub(super) mod folders;
pub(super) mod loading;
mod local_history;
mod note_search;
mod notebook;
pub(super) mod outline;
mod panes;
pub(super) mod picker;
pub(super) mod recent;
mod right_sidebar;
mod safety;
mod save_races;
pub(super) mod search;
pub(super) mod selection;
pub(super) mod session;
mod startup;
pub(super) mod tab_selection;
pub(super) mod tabs;
mod templates;
pub(super) mod tree;
mod tree_drag;
pub(super) mod watch;

fn attached_workspace(tag: &str) -> (App, PathBuf, PathBuf) {
    let dir = sample_folder(tag);
    let a = dir.join("A");
    let b = dir.join("B");
    for root in [&a, &b] {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join("note.md"), "p1needle\n").unwrap();
    }
    let mut app = app_with(&a, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.add_folder(&b);
    let a = app.editor.workspace.as_ref().unwrap().root.clone();
    let b = app.extra_folders().pop().unwrap();
    (app, a, b)
}

fn note_app(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let root = dir.join("Notebook");
    std::fs::create_dir_all(root.join("Recipes")).unwrap();
    std::fs::write(
        root.join("Recipes/茶.md"),
        "# 茶\n\n## 冲泡\n\n一片薄荷。\n\n### 时间\n\n约两分钟。\n",
    )
    .unwrap();
    std::fs::write(root.join("薄荷.md"), "# 薄荷\n\n盆栽。\n").unwrap();
    std::fs::write(root.join(".hidden.md"), "# 薄荷\n").unwrap();
    std::fs::write(root.join("config.txt"), "薄荷").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&root);
    let root = app.editor.root().unwrap().to_path_buf();
    (app, root)
}

fn press(app: &mut App, r: Rect) {
    assert!(r.h > 0.0 && r.w > 0.0);
    click(app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
    paint(app);
}
