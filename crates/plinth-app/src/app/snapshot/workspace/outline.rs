//! 文件视图底部大纲的测试：展开、收起与调整高度，符号树与层级、光标所在符号的高亮、收起与
//! 展开符号、收起状态的记忆、点击与键盘跳转、编辑后的延迟刷新，以及没有符号时的说明。

use web_time::Instant;

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::workspace::outline::{OUTLINE_DELAY, OUTLINE_HEADER};
use crate::app::{OutlineEmpty, OutlineTarget};
use crate::keymap::Action;
use crate::layout::SidebarView;

/// 一个类带两个方法，后面是两个顶层函数；方法的行号分别是 1、4，函数是 8、12。
const PYTHON: &str = "class Path:
    def resolve(self):
        pass

    def parent(self):
        pass


def load_config():
    pass


def main():
    pass
";

/// 打开写有 [`PYTHON`] 的 `tool.py`，按 `⌘7` 展开大纲。
fn outline_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let file = dir.join("tool.py");
    std::fs::write(&file, PYTHON).unwrap();
    let mut app = app_with(&file, dark);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    (app, dir)
}

/// 各行的符号名，按列出的顺序。
fn row_names(app: &App) -> Vec<String> {
    let rows = app.outline_rows();
    rows.iter()
        .map(|&i| app.panels.outline.items[i].name.clone())
        .collect()
}

/// 大纲在文件视图底部：平时只有标题行；`⌘7` 切到文件视图并展开，文件树让出这一段；点标题行
/// 收起；拖动标题行的上沿调整高度，文件树至少保留三行。
#[test]
fn the_outline_opens_below_the_file_tree_and_resizes() {
    let dir = sample_folder("outline-section");
    let file = dir.join("tool.py");
    std::fs::write(&file, PYTHON).unwrap();
    let mut app = app_with(&file, false);
    paint(&mut app);
    let full = app.layout.tree.h;
    assert_eq!(app.layout.outline.h, OUTLINE_HEADER);
    assert_eq!(app.layout.tree.bottom(), app.layout.outline.y);
    assert!(!app.outline_shown());

    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.focus, Focus::Outline);
    assert_eq!(app.outline_list().h, 10.0 * TREE_ROW);
    assert_eq!(
        app.layout.tree.h + app.layout.outline.h,
        full + OUTLINE_HEADER
    );

    // 拖动上沿：往上拖 48，列表高两行；往下拖过头时停在最小高度（三行）。
    let divider = app.outline_divider();
    let (x, y) = (divider.x + 40.0, divider.y + divider.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, y - 48.0);
    assert_eq!(app.outline_list().h, 12.0 * TREE_ROW);
    app.on_mouse_move(x, y + 1000.0);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.outline_list().h, 3.0 * TREE_ROW);

    // 点标题行收起：只剩标题行，焦点回到文件树。
    paint(&mut app);
    let header = app
        .hits
        .outline
        .iter()
        .find(|(_, t)| *t == OutlineTarget::Header)
        .unwrap()
        .0;
    click(&mut app, (header.x + 40.0, header.y + header.h / 2.0));
    paint(&mut app);
    assert_eq!(app.layout.outline.h, OUTLINE_HEADER);
    assert_eq!(app.focus, Focus::Tree);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 设置里关掉大纲：文件视图底部不再有标题行，文件树占满；`⌘7` 只在状态栏说明，不切换焦点。
#[test]
fn the_outline_can_be_turned_off_in_settings() {
    let (mut app, dir) = outline_app("outline-off", false);
    let full = app.layout.tree.h + app.layout.outline.h;
    app.settings_toggle(crate::layout::Setting::Outline);
    assert_eq!(app.config.outline, Some(false));
    assert_eq!(app.focus, Focus::Tree);
    paint(&mut app);
    assert_eq!(app.layout.outline.h, 0.0);
    assert_eq!(app.layout.tree.h, full);
    assert!(app.hits.outline.is_empty());

    app.focus = Focus::Editor;
    app.run_action(Action::ShowOutline);
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(app.layout.outline.h, 0.0);

    app.settings_toggle(crate::layout::Setting::Outline);
    paint(&mut app);
    assert!(app.layout.outline.h > OUTLINE_HEADER);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 符号按层级排成树，方法在类下面；光标所在的符号高亮，移动光标后高亮跟着变。
#[test]
fn the_outline_lists_symbols_as_a_tree_and_follows_the_caret() {
    let (mut app, dir) = outline_app("outline-tree", false);
    assert_eq!(app.focus, Focus::Outline);
    let tree: Vec<(&str, usize)> = (app.panels.outline.items.iter())
        .map(|s| (s.name.as_str(), s.depth))
        .collect();
    assert_eq!(
        tree,
        [
            ("Path", 0),
            ("resolve", 1),
            ("parent", 1),
            ("load_config", 0),
            ("main", 0)
        ]
    );
    assert_eq!(row_names(&app).len(), 5);

    // 光标在 `parent` 的方法体里：高亮 `parent`。
    app.go_to(5, 4, 0);
    paint(&mut app);
    let rows = app.outline_rows();
    assert_eq!(app.outline_highlight(&rows), Some(2));
    // 收起 `Path` 后，光标所在的方法被挡住，高亮落在 `Path` 上。
    app.press_outline(OutlineTarget::Arrow(0));
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    app.panels.outline.selected = None;
    let rows = app.outline_rows();
    assert_eq!(app.outline_highlight(&rows), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 点击一行跳转到该符号并选中名字，焦点交给编辑区；点击箭头只收起、展开；标题行右端的按钮
/// 全部折叠或全部展开。
#[test]
fn clicking_the_outline_jumps_and_folds() {
    let (mut app, dir) = outline_app("outline-click", false);
    let find = |app: &App, target| {
        app.hits
            .outline
            .iter()
            .find(|(_, t)| *t == target)
            .unwrap()
            .0
    };

    let row = find(&app, OutlineTarget::Row(3));
    click(&mut app, (row.x + row.w / 2.0, row.y + row.h / 2.0));
    paint(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head).0, 8);
    let (from, to) = (doc.selection.anchor, doc.selection.head);
    assert_eq!(
        doc.text_range(from.min(to), from.max(to)).as_deref(),
        Some("load_config")
    );

    let arrow = find(&app, OutlineTarget::Arrow(0));
    click(&mut app, (arrow.x + arrow.w / 2.0, arrow.y + arrow.h / 2.0));
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    assert_eq!(app.focus, Focus::Outline);

    // 唯一有下级的符号已收起，按钮是「全部展开」。
    assert!(!app.outline_any_expanded());
    let fold = find(&app, OutlineTarget::FoldAll);
    click(&mut app, (fold.x + fold.w / 2.0, fold.y + fold.h / 2.0));
    paint(&mut app);
    assert_eq!(row_names(&app).len(), 5);
    app.press_outline(OutlineTarget::FoldAll);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 收起状态按文件记录：关闭标签后重新打开仍保持收起；状态随目录的现场保存，重新打开目录后
/// 恢复；全部展开后现场中不再记录该文件。
#[test]
fn folded_symbols_are_remembered_across_tabs_and_sessions() {
    let (mut app, dir) = outline_app("outline-remember", false);
    let file = app.editor.active().unwrap().path.clone().unwrap();
    app.press_outline(OutlineTarget::Arrow(0));
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);

    app.run_action(Action::CloseTab);
    paint(&mut app);
    app.open_path(&file);
    paint(&mut app);
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);

    app.remember_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let state = app.state.clone();
    let session = state.session_for(&root).unwrap();
    assert_eq!(session.outline, [(file.clone(), vec!["Path".to_owned()])]);

    // 模拟重新启动：新的界面从保存的现场读入收起状态。
    let mut again = blank_app(false);
    again.state = state;
    again.open_path(&dir);
    again.open_path(&file);
    again.run_action(Action::ShowOutline);
    paint(&mut again);
    assert_eq!(row_names(&again), ["Path", "load_config", "main"]);

    // 展开后，现场中不再记录该文件。
    again.press_outline(OutlineTarget::Arrow(0));
    again.remember_session();
    assert!(again.state.session_for(&root).unwrap().outline.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 后台读取的文件：读完之前不提取（此时内容为空），读完后列出符号。读完后文档的版本号不变，
/// 不能据此判定内容没有变化。
#[test]
fn a_file_read_in_the_background_lists_its_symbols_once_read() {
    let (mut app, dir) = outline_app("outline-loading", false);
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Title\n\n## Usage\n").unwrap();
    let index = app.editor.open_tab(&notes);
    let job = app.editor.begin_load(index).unwrap();
    let id = job.id();
    let ticket = app.disk.loads.tickets.issue(id);
    paint(&mut app);
    assert!(app.editor.active().unwrap().is_pending());
    assert_ne!(app.panels.outline.empty, Some(OutlineEmpty::NoSymbols));

    app.disk
        .loads
        .results
        .0
        .send((id, ticket, job.run()))
        .unwrap();
    app.poll_loads();
    paint(&mut app);
    assert!(!app.editor.active().unwrap().is_pending());
    let names: Vec<&str> = app
        .panels
        .outline
        .items
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["Title", "Usage"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 收起、展开一个符号与文件树的目录相同：下级的行逐渐收回（露出），不会立即消失，下面的行
/// 随之移动，箭头同时转向。
#[test]
fn folding_a_symbol_animates_like_a_folder() {
    use crate::app::animation::{Clock, TREE_ANIMATION};
    use crate::app::workspace::outline::OutlineFold;

    let (mut app, dir) = outline_app("outline-fold", false);
    app.press_outline(OutlineTarget::Arrow(0));
    assert_eq!(row_names(&app), ["Path", "load_config", "main"]);
    // 收起到一半：`Path` 的两个方法仍在绘制的行里，只露出一半高度，箭头转到一半。
    let half = Clock::frozen(TREE_ANIMATION / 2, TREE_ANIMATION);
    app.panels.outline.fold = Some(OutlineFold {
        symbol: 0,
        expanding: false,
        clock: half,
    });
    let layout = app.outline_layout();
    assert_eq!(layout.rows, [0, 1, 2, 3, 4]);
    assert_eq!(layout.block, Some((1, 3)));
    let reveal = app.panels.outline.fold.unwrap().reveal();
    assert!(reveal > 0.0 && reveal < 1.0);
    assert_eq!(layout.hidden, (1.0 - reveal) * 2.0 * TREE_ROW);
    assert_eq!(layout.turning, Some((0, reveal)));
    assert!(app.animating());
    paint(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 焦点在大纲上时：上下键移动，左键先收起、再移到上级，右键展开，回车跳转，`Esc` 回到编辑区。
#[test]
fn the_keyboard_moves_folds_and_jumps_in_the_outline() {
    let (mut app, dir) = outline_app("outline-keys", false);
    let key = |app: &mut App, key: NamedKey| app.outline_key(&Key::Named(key));
    let highlight = |app: &App| app.outline_highlight(&app.outline_rows());

    // 光标在第一行：高亮 `Path`；向下两次到 `parent`，再向上回到 `resolve`。
    assert_eq!(highlight(&app), Some(0));
    key(&mut app, NamedKey::ArrowDown);
    key(&mut app, NamedKey::ArrowDown);
    key(&mut app, NamedKey::ArrowUp);
    assert_eq!(highlight(&app), Some(1));
    // 方法没有下级，左键移到上级 `Path`；再按左键收起它，右键展开。
    key(&mut app, NamedKey::ArrowLeft);
    assert_eq!(highlight(&app), Some(0));
    key(&mut app, NamedKey::ArrowLeft);
    assert_eq!(row_names(&app).len(), 3);
    key(&mut app, NamedKey::ArrowRight);
    assert_eq!(row_names(&app).len(), 5);
    // 展开着时右键移到第一个下级；`End` 到最后一行，回车跳转。
    key(&mut app, NamedKey::ArrowRight);
    assert_eq!(highlight(&app), Some(1));
    key(&mut app, NamedKey::End);
    key(&mut app, NamedKey::Enter);
    assert_eq!(app.focus, Focus::Editor);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head).0, 12);

    app.focus = Focus::Outline;
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Editor);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 编辑后不立即重新提取：等 `OUTLINE_DELAY` 内没有新的修改才提取，连续输入时不逐键重算。
#[test]
fn edits_refresh_the_outline_after_a_pause() {
    let (mut app, dir) = outline_app("outline-edit", false);
    app.go_to(0, 0, 0);
    app.run(plinth_editor::Command::Insert(
        "def first():\n    pass\n\n".into(),
    ));
    let now = Instant::now();
    let due = app.sync_outline(now);
    assert!(due.is_some_and(|due| due > now));
    assert_eq!(app.panels.outline.items.len(), 5);
    assert_eq!(app.sync_outline(now + OUTLINE_DELAY), None);
    assert_eq!(app.panels.outline.items.len(), 6);
    assert_eq!(app.panels.outline.items[0].name, "first");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 没有打开的文件、文件里没有符号、标签不是文本时写明原因；Markdown 的标题按级别排成树，预览
/// 时同样列出。
#[test]
fn the_outline_explains_why_it_is_empty() {
    let dir = sample_folder("outline-empty");
    let mut app = app_with(&dir, false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoFile));

    let text = dir.join("a.txt");
    std::fs::write(&text, "plain words\n").unwrap();
    app.open_path(&text);
    paint(&mut app);
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoSymbols));

    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# Title\n\n## Usage\n\ntext\n\n## Build\n").unwrap();
    app.open_path(&notes);
    paint(&mut app);
    assert_eq!(app.panels.outline.empty, None);
    let tree: Vec<(&str, usize)> = (app.panels.outline.items.iter())
        .map(|s| (s.name.as_str(), s.depth))
        .collect();
    assert_eq!(tree, [("Title", 0), ("Usage", 1), ("Build", 1)]);

    // Markdown 一打开就是排版视图；切走再回来，标题同样列出。
    assert!(app.markdown_live());
    assert!(app.editor.active().unwrap().edits_text());
    assert!(!app.editor.active().unwrap().shows_text());
    app.open_path(&text);
    paint(&mut app);
    app.open_path(&notes);
    paint(&mut app);
    assert!(!app.editor.active().unwrap().shows_text());
    assert_eq!(app.panels.outline.empty, None);
    assert_eq!(app.panels.outline.items.len(), 3);

    // 二进制文件没有大纲。
    app.open_path(&dir.join("data.bin"));
    paint(&mut app);
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NotText));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：大纲展开，光标在 `parent` 里、鼠标停在 `load_config` 上；大纲收起，鼠标停在标题行上；没有
/// 大纲时的说明。深浅两套配色。
#[test]
#[ignore]
fn shoot_outline() {
    for dark in [false, true] {
        let (mut app, dir) = outline_app("outline-shot", dark);
        app.go_to(5, 4, 0);
        paint(&mut app);
        let row = app
            .hits
            .outline
            .iter()
            .find(|(_, t)| *t == OutlineTarget::Row(3))
            .unwrap()
            .0;
        app.on_mouse_move(row.x + 40.0, row.y + row.h / 2.0);
        shoot(
            &mut app,
            if dark {
                "outline-dark"
            } else {
                "outline-light"
            },
        );
        // 收起后鼠标停在标题行上：悬停的底色与上面的分隔线、下面的卡片边缘都留有空隙。
        app.press_outline(OutlineTarget::Header);
        paint(&mut app);
        let header = app.outline_header();
        app.on_mouse_move(header.x + 60.0, header.y + header.h / 2.0);
        let name = if dark {
            "outline-closed-dark"
        } else {
            "outline-closed-light"
        };
        shoot(&mut app, name);
        // 二进制文件没有大纲：说明在列表里居中。
        app.press_outline(OutlineTarget::Header);
        app.open_path(&dir.join("data.bin"));
        let name = if dark {
            "outline-empty-dark"
        } else {
            "outline-empty-light"
        };
        shoot(&mut app, name);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn sidebar_outline_preference_persists_across_markdown_files_and_folders() {
    let dir = sample_folder("persist-sidebar-outline");
    let solo_a = dir.join("solo_a.md");
    let solo_b = dir.join("solo_b.md");
    let folder = dir.join("Vault");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&solo_a, "# Alpha\n\n## Section A\n").unwrap();
    std::fs::write(&solo_b, "# Beta\n\n## Section B\n").unwrap();
    std::fs::write(folder.join("note.md"), "# Vault Note\n\n## Details\n").unwrap();

    // 1. Selecting Outline in the sidebar persists `state.sidebar_outline = true`.
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&solo_a);
    app.restore_sidebar_for_window();
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert!(app.state.sidebar_outline);
    assert_eq!(app.panels.sidebar.view, SidebarView::Outline);
    assert!(app.sidebar_open());
    let persisted = app.state.clone();

    // 2. Opening another standalone .md file in a fresh window restores Outline directly.
    let mut win2 = blank_app(false);
    win2.panels.sidebar.legacy_chrome = false;
    win2.state = persisted.clone();
    win2.open_path(&solo_b);
    win2.restore_sidebar_for_window();
    paint(&mut win2);
    assert_eq!(win2.panels.sidebar.view, SidebarView::Outline);
    assert!(win2.sidebar_open());
    assert_eq!(row_names(&win2), vec!["Beta", "Section B"]);

    // 3. Opening another .md file from Start Home via open_files also lands on Outline.
    let mut from_home = blank_app(false);
    from_home.panels.sidebar.legacy_chrome = false;
    from_home.state = persisted.clone();
    from_home.restore_sidebar_for_window();
    assert!(!from_home.sidebar_open());
    from_home.open_files(&[crate::cli::Target {
        path: solo_b.clone(),
        line: None,
        col: None,
    }]);
    paint(&mut from_home);
    assert_eq!(from_home.panels.sidebar.view, SidebarView::Outline);
    assert!(from_home.sidebar_open());
    assert_eq!(row_names(&from_home), vec!["Beta", "Section B"]);

    // 4. Opening a workspace folder with `sidebar_outline` stays on Outline and honors Search exit.
    let mut ws = blank_app(false);
    ws.panels.sidebar.legacy_chrome = false;
    ws.state = persisted.clone();
    ws.open_folder_now(&folder);
    ws.restore_sidebar_for_window();
    ws.open_path(&folder.join("note.md"));
    paint(&mut ws);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Outline);
    assert!(ws.sidebar_open());
    assert_eq!(row_names(&ws), vec!["Vault Note", "Details"]);

    // Toggling Search on and off returns to Outline instead of Files, keeping `sidebar_outline`.
    ws.open_global_search(false);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Search);
    assert!(ws.state.sidebar_outline);
    let search_btn = ws.panels.sidebar.navigation.search;
    press(&mut ws, search_btn);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Outline);

    // Explicitly switching back to Files clears the persisted preference.
    ws.show_files();
    assert!(!ws.state.sidebar_outline);
    assert_eq!(ws.panels.sidebar.view, SidebarView::Files);

    // 5. If `config.outline == Some(false)` in standalone mode, safely fall back to Files without clearing state.
    let mut disabled = blank_app(false);
    disabled.panels.sidebar.legacy_chrome = false;
    disabled.state = persisted;
    disabled.config.outline = Some(false);
    disabled.open_path(&solo_a);
    disabled.restore_sidebar_for_window();
    paint(&mut disabled);
    assert_eq!(disabled.panels.sidebar.view, SidebarView::Files);
    assert!(disabled.state.sidebar_outline);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_open_and_drop_markdown_auto_open_sidebar_outline_without_changing_pref() {
    let dir = sample_folder("quick-open-markdown-outline");
    let solo_md = dir.join("quick.md");
    let dropped_md = dir.join("drop.md");
    let plain_txt = dir.join("plain.txt");
    std::fs::write(&solo_md, "# Quick Title\n\n## Subheading\n").unwrap();
    std::fs::write(&dropped_md, "# Drop Title\n\n## Drop Section\n").unwrap();
    std::fs::write(&plain_txt, "just text\n").unwrap();

    // 1. Standalone Markdown opened via external `open_files` enters Outline even when `state.sidebar_outline == false`.
    let mut external = blank_app(false);
    external.panels.sidebar.legacy_chrome = false;
    assert!(!external.state.sidebar_outline);
    external.open_files(&[crate::cli::Target {
        path: solo_md.clone(),
        line: None,
        col: None,
    }]);
    external.editor.load_active();
    external.poll_loads();
    paint(&mut external);
    assert!(external.sidebar_open());
    assert_eq!(external.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(row_names(&external), vec!["Quick Title", "Subheading"]);
    assert!(!external.state.sidebar_outline);

    // 2. Non-Markdown file opened via `open_files` on a standalone window keeps the sidebar closed.
    let mut non_md = blank_app(false);
    non_md.panels.sidebar.legacy_chrome = false;
    non_md.open_files(&[crate::cli::Target {
        path: plain_txt.clone(),
        line: None,
        col: None,
    }]);
    non_md.editor.load_active();
    non_md.poll_loads();
    paint(&mut non_md);
    assert!(!non_md.sidebar_open());

    // 3. Dropping a Markdown file onto the editor opens sidebar Outline; dropping .txt does not.
    let mut dropped = blank_app(false);
    dropped.panels.sidebar.legacy_chrome = false;
    dropped.drop_plain(&plain_txt, None);
    assert!(!dropped.sidebar_open());
    dropped.drop_plain(&dropped_md, None);
    dropped.editor.load_active();
    dropped.poll_loads();
    paint(&mut dropped);
    assert!(dropped.sidebar_open());
    assert_eq!(dropped.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(row_names(&dropped), vec!["Drop Title", "Drop Section"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cold_launch_recorded_workspace_opens_workspace_and_outline_for_markdown() {
    use plinth_config::{Session, State};
    use plinth_editor::Editor;

    let dir = sample_folder("cold-launch-recorded-ws");
    let vault = dir.join("Vault");
    let sub = vault.join("notes");
    std::fs::create_dir_all(&sub).unwrap();
    let target = sub.join("chapter.md");
    std::fs::write(&target, "# Chapter One\n\n## Beat\n").unwrap();

    let mut state = State::default();
    state.register_notebook(&vault);
    state.set_session(Session {
        folder: vault.clone(),
        sidebar_hidden: true,
        ..Session::default()
    });

    let args = crate::cli::parse([target.clone().into_os_string()]).unwrap();
    let mut editor = Editor::default();
    let (problems, _restored) = crate::open_launch_targets(
        &mut editor,
        &args,
        &plinth_config::Config::default(),
        &state,
        None,
    );
    assert!(problems.is_empty(), "{problems:?}");

    let canon_vault = plinth_config::files::canonicalize(&vault).unwrap();
    let canon_target = plinth_config::files::canonicalize(&target).unwrap();
    assert_eq!(editor.root(), Some(canon_vault.as_path()));
    assert_eq!(
        editor.active().and_then(|d| d.path.as_deref()),
        Some(canon_target.as_path())
    );

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.editor = editor;
    app.state = state;
    app.panels.sidebar.quick_open_outline = true;
    app.restore_sidebar_for_window();
    paint(&mut app);
    assert!(app.sidebar_open());
    assert_eq!(app.panels.sidebar.view, SidebarView::Outline);
    assert_eq!(
        app.panels
            .outline
            .items
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Chapter One", "Beat"]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 在全文 Markdown 预览中点击侧栏大纲标题时：
/// - 即使目标标题当前已在视口内（如贴近视口底部），仍滚到视口上方并保留顶部留白 `pad`；
/// - 点击文首一级标题时滚动到 `0.0`，保留完整顶部留白而非贴边裁剪；
/// - 跳转选中标题文字并收起原先的实时语法展开态；
/// - 只读 Markdown 预览下同样定位准确。
#[test]
fn clicking_markdown_outline_positions_headings_with_top_padding_and_recovers_after_live_edit() {
    let dir = sample_folder("outline-markdown-jump");
    let file = dir.join("doc.md");
    let filler =
        "占位正文段落，用于拉开文档高度，确保各标题都能完整滚动到视口顶部附近。\n\n".repeat(35);
    let source = format!(
        "# Title One\n\n开头摘要。\n\n{filler}## Section Two\n\n中间正文。\n\n{filler}## Section Three\n\n结尾正文。\n\n{filler}"
    );
    std::fs::write(&file, &source).unwrap();

    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&file);
    app.run_action(Action::ShowOutline);
    let settle_md = |app: &mut App| {
        for _ in 0..4 {
            app.wait_for_markdown();
            paint(app);
        }
    };
    settle_md(&mut app);

    assert_eq!(
        row_names(&app),
        ["Title One", "Section Two", "Section Three"]
    );
    assert_eq!(app.markdown_shown_area(), Some(app.layout.editor));

    let click_row = |app: &mut App, row_index: usize| {
        let row = app
            .hits
            .outline
            .iter()
            .find(|(_, t)| *t == OutlineTarget::Row(row_index))
            .expect("大纲行命中矩形应存在")
            .0;
        click(app, (row.x + row.w / 2.0, row.y + row.h / 2.0));
        settle_md(app);
    };

    let heading_scroll_target = |app: &App, heading: &str| -> f32 {
        let byte = source.find(heading).unwrap();
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        laid.content_y(laid.source_top(byte).unwrap()).max(0.0)
    };
    let expected_two = heading_scroll_target(&app, "## Section Two");
    let expected_three = heading_scroll_target(&app, "## Section Three");
    assert!(expected_two > 100.0, "{expected_two}");
    assert!(expected_three > expected_two + 100.0, "{expected_three}");

    // 1. 从文首跳到 `## Section Two`：定位到 `expected_two`（保留顶部 `pad` 留白），且选中标题文字。
    click_row(&mut app, 1);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.live_editing());
    let doc = app.editor.active().unwrap();
    let (from, to) = (doc.selection.from(), doc.selection.to());
    assert_eq!(doc.text_range(from, to).as_deref(), Some("Section Two"));
    assert!(
        (app.preview.markdown.scroll() - expected_two).abs() < 1.0,
        "scroll={}, expected={expected_two}",
        app.preview.markdown.scroll()
    );
    assert_eq!(app.outline_current(&app.outline_rows()), Some(1));

    // 2. 先滚到 `## Section Three` 刚好落在视口底部的范围，再点击它：
    //    即使它已在视口内，仍滚到视口顶部并保留 `pad` 留白。
    let near_bottom = (expected_three - (app.preview.markdown.area.h - 80.0)).max(0.0);
    app.scroll_markdown_to(near_bottom);
    paint(&mut app);
    assert!(app.preview.markdown.scroll() < expected_three - 50.0);
    click_row(&mut app, 2);
    assert!(
        (app.preview.markdown.scroll() - expected_three).abs() < 1.0,
        "scroll={}, expected={expected_three}",
        app.preview.markdown.scroll()
    );
    assert_eq!(app.outline_current(&app.outline_rows()), Some(2));

    // 3. 点击文首一级标题 `# Title One`：回到 `0.0`，完整保留文档上边距，不贴边。
    click_row(&mut app, 0);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    assert_eq!(app.outline_current(&app.outline_rows()), Some(0));

    // 4. 在文首标题处进入实时语法展开后再跳 `## Section Two`：
    //    先退出实时展开并等重排收起，再落到收起后的精确位置。
    app.start_live_editing();
    settle_md(&mut app);
    assert!(app.live_editing());
    click_row(&mut app, 1);
    assert!(!app.live_editing());
    assert!(
        (app.preview.markdown.scroll() - expected_two).abs() < 1.0,
        "scroll={}, expected={expected_two}",
        app.preview.markdown.scroll()
    );

    // 5. 只读 Markdown 预览同样按标题顶部留白定位，点击文首一级标题回到 `0.0`。
    app.editor.active_mut().unwrap().readonly = true;
    paint(&mut app);
    click_row(&mut app, 0);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    click_row(&mut app, 2);
    assert!(
        (app.preview.markdown.scroll() - expected_three).abs() < 1.0,
        "scroll={}, expected={expected_three}",
        app.preview.markdown.scroll()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outline_clears_when_switching_from_note_to_folder_or_closing_doc() {
    let dir = sample_folder("outline-clear-on-folder");
    let sub = dir.join("Sub");
    std::fs::create_dir_all(&sub).unwrap();
    let note = sub.join("note.md");
    std::fs::write(&note, "# Title\n\n## Details\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&note);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert_eq!(app.panels.outline.items.len(), 2);
    assert_eq!(app.panels.outline.empty, None);

    // 从笔记切换到文件夹视图时，大纲应立即清空而非残留上一篇文章的标题。
    app.browse_library_folder(sub.clone(), Focus::Editor);
    paint(&mut app);
    assert!(app.panels.outline.items.is_empty());
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoFile));

    // `ⓘ` 弹窗切到大纲页后切回文件夹主页时，同样清空。
    app.show_files();
    app.open_path(&note);
    app.toggle_doc_info();
    app.set_doc_popover_tab(crate::app::workspace::doc_chrome::DocPopoverTab::Outline);
    paint(&mut app);
    assert_eq!(app.panels.outline.items.len(), 2);
    app.browse_library_folder(dir.clone(), Focus::Editor);
    paint(&mut app);
    assert!(app.panels.outline.items.is_empty());
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoFile));

    // 打开笔记看侧栏大纲后关闭全部文档，也必须刷新为空状态（含独立窗 active=None 与工作区回到主页）。
    app.open_path(&note);
    app.run_action(Action::ShowOutline);
    paint(&mut app);
    assert_eq!(app.panels.outline.items.len(), 2);
    while !app.editor.documents.is_empty() {
        app.close_tab(0);
    }
    paint(&mut app);
    assert!(app.panels.outline.items.is_empty());
    assert_eq!(app.panels.outline.empty, Some(OutlineEmpty::NoFile));

    let mut solo = blank_app(false);
    solo.panels.sidebar.legacy_chrome = false;
    solo.open_path(&note);
    solo.run_action(Action::ShowOutline);
    paint(&mut solo);
    assert_eq!(solo.panels.outline.items.len(), 2);
    solo.close_tab(0);
    paint(&mut solo);
    assert!(solo.editor.active().is_none());
    assert!(solo.panels.outline.items.is_empty());
    assert_eq!(solo.panels.outline.empty, Some(OutlineEmpty::NoFile));

    let _ = std::fs::remove_dir_all(&dir);
}
