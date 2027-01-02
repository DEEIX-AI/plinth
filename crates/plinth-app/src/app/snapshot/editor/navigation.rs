//! 导航与键位的测试：命令面板（⇧⌘P）、转到符号、后退与前进、快捷键、编辑命令，以及粘滞滚动。

use super::*;

/// 创建一个小型 Python 项目并返回其目录。
///
/// `main.py` 使用 `helper`，而 `helper` 定义在 `lib/util.py` 中；`load` 在 `lib/util.py`
/// 和 `lib/other.py` 中都有定义。
pub(in crate::app::snapshot) fn navigation_folder(name: &str) -> PathBuf {
    let dir = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("main.py"),
        "from lib.util import helper\n\ndef run():\n    total = 1\n    return helper(total)\n\nload()\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("lib/util.py"),
        "def helper(x):\n    return x\n\ndef load():\n    pass\n",
    )
    .unwrap();
    std::fs::write(dir.join("lib/other.py"), "def load():\n    pass\n").unwrap();
    dir
}

/// 将光标放在当前文档中 `word` 第 `nth` 次出现（从 0 起）的位置，偏移为词首之后 1 个字符。
fn caret_on(app: &mut App, word: &str, nth: usize) {
    let text = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    let at = text.match_indices(word).nth(nth).unwrap().0;
    let pos = text[..at].chars().count() + 1;
    app.select(pos, pos);
}

fn selected_text(app: &App) -> String {
    let doc = app.editor.active().unwrap();
    let s = doc.selection;
    doc.text_range(s.from(), s.to()).unwrap()
}

fn active_name(app: &App) -> String {
    app.editor.active().unwrap().name().into_owned()
}

#[test]
fn command_palette_runs_commands_and_remembers_them() {
    let dir = navigation_folder("palette");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));

    // ⇧⌘P：复用快速打开的卡片，输入框预填 `>`，列出的是命令。
    app.open_palette();
    assert!(app.overlays.picker.open && app.picker_lists_commands());
    assert_eq!(app.overlays.picker.input.text(), ">");
    // 输入的字符接在 `>` 之后。
    app.edit_field(|f| f.insert("撤"));
    assert_eq!(app.overlays.picker.input.text(), ">撤");
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "撤销");
    app.overlays.picker.input.set_text(">");
    app.picker_refresh();
    // 模块关闭时（Git）其命令不列出；开发构建没有要安装的 `plinth` 命令，同样不列出；Markdown 的
    // Markdown 的写作命令只在编辑 Markdown 时列出。
    let installable = |a: &&crate::keymap::Action| {
        use crate::keymap::Action::{
            CheckSpellingNow, ExportLastSettings, FormatCjkSpacing, InstallShellCommand,
            MarkdownFocusParagraph, MarkdownFocusSentence, MarkdownLivePreview, MarkdownSourceMode,
            MarkdownSourceView, MarkdownSplitPreview, MoveTabToWindow, MoveToSplitDown,
            MoveToSplitRight, NewNoteFromSelection, NextPane, PreviousPane, TogglePreview,
            UninstallShellCommand, Unsplit,
        };
        // Python 没有预览切换、Markdown 写作扩展命令；窗格与选区/导出命令也只在有对应对象时列出。
        !a.markdown_only()
            && !matches!(
                a,
                CheckSpellingNow
                    | ExportLastSettings
                    | FormatCjkSpacing
                    | InstallShellCommand
                    | MarkdownFocusParagraph
                    | MarkdownFocusSentence
                    | MarkdownLivePreview
                    | MarkdownSourceMode
                    | MarkdownSourceView
                    | MarkdownSplitPreview
                    | MoveTabToWindow
                    | MoveToSplitDown
                    | MoveToSplitRight
                    | NewNoteFromSelection
                    | NextPane
                    | PreviousPane
                    | TogglePreview
                    | crate::keymap::Action::ShowImageUploadResult
                    | UninstallShellCommand
                    | Unsplit
            )
    };
    let always = (palette().iter())
        .filter(|a| a.available_in_build() && a.module().is_none())
        .filter(installable)
        .count();
    assert_eq!(app.overlays.picker.hits.len(), always);

    // 中文名和英文名都能搜索；回车执行选中的命令。
    app.overlays.picker.input.set_text(">toggle comment");
    app.picker_refresh();
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "切换行注释");
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text_range(0, usize::MAX)
            .unwrap()
            .starts_with("# from lib")
    );

    // 再次打开：最近执行过的命令排在最前面。
    app.open_palette();
    assert_eq!(palette()[app.overlays.picker.hits[0]].title(), "切换行注释");
    assert_eq!(app.overlays.picker.recent, 1);

    // 删除 `>`：回到文件列表。
    app.overlays.picker.input.set_text("util");
    app.picker_refresh();
    assert!(!app.picker_lists_commands());
    let first = app
        .overlays
        .picker
        .index
        .file(app.overlays.picker.quick_file(0).unwrap())
        .unwrap()
        .path
        .to_owned();
    assert!(first.ends_with("util.py"), "{first}");
    app.close_picker();

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回当前文档的名称和光标所在的行号（从 0 起）。
fn where_am_i(app: &App) -> (String, usize) {
    let doc = app.editor.active().unwrap();
    (
        active_name(app),
        doc.text().pos_to_line_col(doc.selection.head).0,
    )
}

#[test]
fn back_and_forward_retrace_jumps() {
    let dir = navigation_folder("back-forward");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    std::fs::write(dir.join("long.txt"), long).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    app.track_navigation();

    // 打开另一个文件，再跳到较远的第 150 行，之后在附近小幅移动到第 153 行
    // （此处行号从 1 起，与界面一致）。
    caret_on(&mut app, "helper", 1);
    app.track_navigation();
    app.open_path(&dir.join("lib/util.py"));
    app.track_navigation();
    app.open_path(&dir.join("long.txt"));
    app.track_navigation();
    app.goto_line("150");
    app.track_navigation();
    app.goto_line("153");
    app.track_navigation();

    app.navigate(false);
    assert_eq!(where_am_i(&app), ("long.txt".to_owned(), 0));
    app.navigate(false);
    assert_eq!(where_am_i(&app), ("util.py".to_owned(), 0));
    app.navigate(false);
    // 回到跳离之前光标所在的位置。
    assert_eq!(where_am_i(&app), ("main.py".to_owned(), 4));
    assert_eq!(app.focus, Focus::Editor);
    // 已到历史起点：位置不变。
    app.navigate(false);
    assert_eq!(where_am_i(&app), ("main.py".to_owned(), 4));

    app.navigate(true);
    app.navigate(true);
    app.navigate(true);
    // 附近的小幅移动并入了跳转的那一条记录：前进回到的是最后停留的那一行。
    assert_eq!(where_am_i(&app), ("long.txt".to_owned(), 152));
    let doc = app.editor.active().unwrap();
    let visible = app.visible_lines() as f64;
    assert!((doc.scroll_line..doc.scroll_line + visible).contains(&152.0));

    // 标签已关闭时，后退会重新打开；文件已不存在的记录被跳过。
    app.navigate(false);
    app.navigate(false);
    assert_eq!(active_name(&app), "util.py");
    let util = app.editor.active.unwrap();
    app.close_tab(util);
    app.track_navigation();
    std::fs::remove_file(dir.join("long.txt")).unwrap();
    let long = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "long.txt")
        .unwrap();
    app.close_tab(long);
    app.track_navigation();
    app.navigate(false);
    assert_eq!(active_name(&app), "util.py");
    app.navigate(true);
    assert_eq!(where_am_i(&app).0, "main.py");
    assert!(!app.jumps.navigation.can_go(true));

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 在 `dir` 中创建一个很长的 Python 文件并返回其路径。
///
/// 开头是一个类，中间隔着 200 行赋值语句，最后是两个函数。
pub(in crate::app::snapshot) fn long_python(dir: &Path) -> PathBuf {
    let mut text = String::from("class Shop:\n    def total(self):\n        pass\n");
    for i in 0..200 {
        text.push_str(&format!("x{i} = {i}\n"));
    }
    text.push_str("def render():\n    pass\n\ndef main():\n    pass\n");
    let path = dir.join("shop.py");
    std::fs::write(&path, text).unwrap();
    path
}

fn symbol_names(app: &App) -> Vec<String> {
    let list = app.overlays.picker.symbols.as_ref().unwrap();
    app.overlays
        .picker
        .hits
        .iter()
        .map(|&i| list.items[i].name.clone())
        .collect()
}

#[test]
fn go_to_symbol_previews_filters_and_jumps() {
    let dir = navigation_folder("symbols");
    let path = long_python(&dir);
    // 没有打开目录时同样可用。
    let mut app = blank_app(false);
    app.editor.open(&path);
    app.relayout();
    caret_on(&mut app, "pass", 0);

    app.open_symbols();
    assert!(app.overlays.picker.open && app.picker_lists_symbols());
    assert_eq!(app.overlays.picker.input.text(), "@");
    let names = symbol_names(&app);
    assert_eq!(&names[..3], ["Shop", "total", "x0"]);
    assert_eq!(&names[names.len() - 2..], ["render", "main"]);
    // 查询为空时选中光标所在的符号。
    assert_eq!(names[app.overlays.picker.selected], "total");

    // 筛选：选中靠后的函数时，编辑区同步滚动到该函数，光标位置不变。
    app.overlays.picker.input.set_text("@ren");
    app.picker_refresh();
    assert_eq!(symbol_names(&app), ["render"]);
    let scrolled = app.editor.active().unwrap().scroll_line;
    assert!(scrolled > 100.0, "{scrolled}");
    assert_eq!(where_am_i(&app).1, 2);

    // Esc：滚动位置恢复为打开前的值，光标位置不变。
    app.close_picker();
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);
    assert_eq!(where_am_i(&app).1, 2);
    assert!(app.overlays.picker.symbols.is_none());

    // 在快速打开中手动输入 `@` 同样进入符号列表；回车跳转并选中名字。
    app.open_symbols();
    app.overlays.picker.input.set_text("@main");
    app.picker_refresh();
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(where_am_i(&app), ("shop.py".to_owned(), 206));
    assert_eq!(selected_text(&app), "main");
    let doc = app.editor.active().unwrap();
    assert!(doc.scroll_line > 100.0);

    // 删除 `@` 回到文件列表，滚动位置同样恢复。
    app.select(0, 0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    app.open_symbols();
    app.overlays.picker.input.set_text("@ren");
    app.picker_refresh();
    app.overlays.picker.input.set_text("ren");
    app.picker_refresh();
    assert!(app.overlays.picker.symbols.is_none());
    assert_eq!(app.editor.active().unwrap().scroll_line, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 模拟一次按键，返回该按键是否被当作快捷键处理。
///
/// `mods` 为修饰键名称：`"cmd"`、`"ctrl"`、`"shift"`、`"alt"`，以及终端自己的命令的 `"term"`。
/// `"cmd"` 在 macOS 上是 `⌘`；`"term"` 在 macOS 上是 `⌘`，在其他系统上是 `Ctrl+Shift`。
///
/// # Panics
///
/// `mods` 中出现其他名称时 panic。
pub(in crate::app::snapshot) fn press(
    app: &mut App,
    mods: &[&str],
    key: crate::keymap::KeyCode,
) -> bool {
    use crate::keymap::{Mods, Os, Stroke};
    let mut m = Mods::NONE;
    for name in mods {
        m = m | match *name {
            "cmd" | "term" if Os::CURRENT == Os::Mac => Mods::META,
            "term" => Mods::CTRL | Mods::SHIFT,
            "cmd" | "ctrl" => Mods::CTRL,
            "shift" => Mods::SHIFT,
            "alt" => Mods::ALT,
            other => panic!("{other}"),
        };
    }
    app.on_shortcut(Stroke { key, mods: m })
}

#[test]
fn shortcuts_come_from_the_keymap() {
    use crate::keymap::KeyCode::{self, Char};

    let dir = navigation_folder("keymap");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));

    // 两段组合键（通过自定义配置验证）：按下第一段后在状态栏提示等待第二段，`⌘K ⌘S` 打开设置中的「快捷键」页。
    let cmd = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let chord_map = [(
        "keyboardShortcuts".to_owned(),
        vec![format!("{cmd}+k {cmd}+s")],
    )]
    .into();
    crate::keymap::install(&crate::keymap::Custom::from_config(&chord_map).0);
    assert!(press(&mut app, &["cmd"], Char('k')));
    assert!(app.pending_chord.is_some());
    assert!(
        app.status
            .message
            .as_deref()
            .unwrap()
            .contains("请按第二个键")
    );
    assert!(press(&mut app, &["cmd"], Char('s')));
    assert!(app.pending_chord.is_none());
    assert!(app.settings.open);
    assert_eq!(
        app.settings.selected.page(),
        Some(crate::layout::SettingsPage::Keys)
    );
    app.close_settings();
    app.focus = Focus::Editor;

    // 第二个键不匹配：只在状态栏提示，不执行其他操作；Esc 放弃组合键，且不给提示。
    press(&mut app, &["cmd"], Char('k'));
    press(&mut app, &[], Char('x'));
    assert!(
        app.status
            .message
            .as_deref()
            .unwrap()
            .ends_with("未分配任何命令")
    );
    press(&mut app, &["cmd"], Char('k'));
    press(&mut app, &[], KeyCode::Escape);
    assert_eq!(app.status.message, None);
    crate::app::snapshot::restore_default_keys();

    // 不是快捷键的按键不拦截：字符仍然输入编辑区。
    assert!(!press(&mut app, &[], Char('g')));

    // 编辑区命令：⇧⌘K 删除行。
    let lines = |app: &App| app.editor.active().unwrap().text().line_count();
    let before = lines(&app);
    assert!(press(&mut app, &["cmd", "shift"], Char('k')));
    assert_eq!(lines(&app), before - 1);

    // 文件树中：空格打开文件，焦点仍留在文件树。
    app.open_path(&dir.join("lib/util.py"));
    app.show_files();
    let main = row_of(&app, "main.py");
    app.editor.workspace.as_mut().unwrap().selected = Some(main);
    assert!(press(&mut app, &[], KeyCode::Space));
    assert_eq!(active_name(&app), "main.py");
    assert_eq!(app.focus, Focus::Tree);

    // 同一个键在编辑区和文件树中的含义不同（macOS 上 ⌘⌫：编辑区删除到行首，文件树删除文件）。
    if cfg!(target_os = "macos") {
        app.focus = Focus::Editor;
        let end = app.editor.active().unwrap().text().line_len(0);
        app.select(end, end);
        assert!(press(&mut app, &["cmd"], KeyCode::Backspace));
        assert_eq!(app.editor.active().unwrap().text().line_len(0), 0);
        // 文件树中 ↩ 触发原地重命名。
        app.focus = Focus::Tree;
        assert!(press(&mut app, &[], KeyCode::Enter));
        assert!(
            app.panels
                .name_input
                .as_ref()
                .is_some_and(|n| n.renaming.as_ref().is_some_and(|p| p.ends_with("main.py")))
        );
        assert_eq!(app.focus, Focus::Prompt);
    }

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 在 `dir` 中创建一个较长的 Python 文件并返回其路径。
///
/// 类中有两个方法，第一个方法有 60 行语句。
pub(super) fn sticky_file(dir: &Path) -> PathBuf {
    let mut text = String::from("import os\n\nclass Store:\n    def load(self):\n");
    for i in 0..60 {
        text.push_str(&format!("        x{i} = {i}\n"));
    }
    text.push_str("\n    def save(self):\n        pass\n");
    let path = dir.join("store.py");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn switching_tabs_closes_lists_that_belong_to_the_old_file() {
    let dir = navigation_folder("switch-closes");
    let path = long_python(&dir);
    let other = dir.join("other.py");
    std::fs::write(&other, "x = 1\n").unwrap();
    let mut app = blank_app(false);
    app.editor.open(&path);
    app.editor.open(&other);
    app.activate_tab(0);

    // 符号列表属于 `shop.py`：切到其他标签后关闭，回车不会在 `other.py` 中跳到 `shop.py` 的行号。
    app.open_symbols();
    assert!(app.overlays.picker.open);
    app.activate_tab(1);
    assert!(!app.overlays.picker.open);
    assert_eq!(app.focus, Focus::Editor);

    // 由面板自身打开文件的操作（⌘P 选中文件）仍然生效：先关闭面板，再切换标签。
    app.open_symbols();
    app.picker_accept();
    assert!(!app.overlays.picker.open);
}

#[test]
fn focus_return_resyncs_text_cursor_over_editor_body() {
    use winit::window::CursorIcon;

    let dir = navigation_folder("focus-cursor");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("main.py"));
    app.relayout();
    paint(&mut app);

    let body = (app.layout.text.x + 24.0, app.layout.text.y + 24.0);
    app.pointer.cursor_inside = true;
    app.on_mouse_move(body.0, body.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    assert!(!app.pointer.cursor_icon_dirty);

    // 模拟切到其他窗口后再切回：即使指针图标值仍是 Text，也必须标脏并重新同步。
    app.pointer.cursor_icon_dirty = true;
    app.sync_cursor_on_focus();
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    assert!(!app.pointer.cursor_icon_dirty);

    // 指针离开窗口时同样标记脏状态，防止再次进入时沿用系统默认箭头。
    app.cursor_left();
    assert!(app.pointer.cursor_icon_dirty);
    assert!(!app.pointer.cursor_inside);

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_navigation_moves_between_documents() {
    let dir = navigation_folder("title-navigation");
    let a = dir.join("first.md");
    let b = dir.join("second.md");
    std::fs::write(&a, "# A").unwrap();
    std::fs::write(&b, "# B").unwrap();
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_menu_bar = Some(true);
    app.sync_title_bar();
    app.open_file(&a, false);
    app.open_file_with(&b, crate::app::workspace::OpenTabOptions::NEW_TAB);
    for (step, name) in [
        (HistoryStep::Back, "first.md"),
        (HistoryStep::Forward, "second.md"),
    ] {
        paint(&mut app);
        let rect = app
            .hits
            .top_bar
            .rect_of(&crate::app::hits::TopBarHit::History(step))
            .unwrap();
        assert!(rect.y >= app.layout.title_menu.height);
        assert!(app.layout.view_header.contains(rect.x, rect.y));
        click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
        assert_eq!(active_name(&app), name);
    }
}

#[test]
fn workspace_history_arrows_survive_multi_tab_and_non_text_files() {
    let dir = navigation_folder("workspace-history");
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    let img = dir.join("diagram.png");
    std::fs::write(&a, "# A\n\nalpha\n").unwrap();
    std::fs::write(&b, "# B\n\nbeta\n").unwrap();
    // 1x1 透明 PNG，用于验证图片等非文本标签同样进入后退/前进栈。
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&img, png_bytes).unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    assert!(app.writing_workspace());

    app.open_file(&a, false);
    assert!(!app.can_step_workspace_path(HistoryStep::Back));
    assert!(!app.can_step_workspace_path(HistoryStep::Forward));

    // 多标签打开第二个文件后，顶栏后退按钮立即可用。
    app.open_file_with(&b, crate::app::workspace::OpenTabOptions::NEW_TAB);
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.can_step_workspace_path(HistoryStep::Back));
    assert!(!app.can_step_workspace_path(HistoryStep::Forward));

    // 关闭其中一个标签回到单标签时，历史栈不断裂，后退箭头仍可用且可再前进回来。
    let a_idx = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "a.md")
        .unwrap();
    app.close_tab(a_idx);
    app.track_navigation();
    assert_eq!(app.editor.documents.len(), 1);
    assert!(app.can_step_workspace_path(HistoryStep::Back));

    app.step_workspace_path(HistoryStep::Back);
    assert_eq!(active_name(&app), "a.md");
    assert!(app.can_step_workspace_path(HistoryStep::Forward));

    app.step_workspace_path(HistoryStep::Forward);
    assert_eq!(active_name(&app), "b.md");

    // 打开非文本图片标签后，后退/前进同样正常工作。
    app.open_file_with(&img, crate::app::workspace::OpenTabOptions::NEW_TAB);
    assert_eq!(active_name(&app), "diagram.png");
    assert!(app.can_step_workspace_path(HistoryStep::Back));

    app.step_workspace_path(HistoryStep::Back);
    assert_eq!(active_name(&app), "b.md");
    assert!(app.can_step_workspace_path(HistoryStep::Forward));

    app.step_workspace_path(HistoryStep::Forward);
    assert_eq!(active_name(&app), "diagram.png");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn back_navigation_into_pending_tab_preserves_forward_history() {
    let dir = navigation_folder("pending-nav");
    let a = dir.join("long_a.txt");
    let b = dir.join("note_b.txt");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&a, long).unwrap();
    std::fs::write(&b, "second file\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&a);
    app.goto_line("150");
    app.track_navigation();
    assert_eq!(where_am_i(&app), ("long_a.txt".to_owned(), 149));

    app.open_path(&b);
    app.track_navigation();
    assert_eq!(active_name(&app), "note_b.txt");
    assert!(app.jumps.navigation.can_go(false));

    // 用未加载的 pending 标签替换 `long_a.txt`，并预先挂起一个未完成的加载 ticket，
    // 模拟真实应用中磁盘后台线程尚未返回时的中间态。
    let a_idx = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "long_a.txt")
        .unwrap();
    app.close_tab(a_idx);
    let pending_idx = app.editor.open_pending(&a);
    assert!(app.editor.documents[pending_idx].is_pending());
    let job = app.editor.begin_load(pending_idx).unwrap();
    let id = job.id();
    let ticket = app.disk.loads.tickets.issue(id);
    let b_idx = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "note_b.txt")
        .unwrap();
    app.editor.active = Some(b_idx);

    // 后退到 pending 标签：加载完成前多次 tick/track_navigation 不得抹掉前进栈。
    app.navigate(false);
    assert_eq!(active_name(&app), "long_a.txt");
    assert!(app.editor.active().unwrap().is_pending());
    app.track_navigation();
    app.track_navigation();
    assert!(
        app.jumps.navigation.can_go(true),
        "pending load must not wipe forward history"
    );

    // 模拟异步读取完成并执行 when_loaded 回调：恢复原行号，同时前进栈依然完整。
    app.disk
        .loads
        .results
        .0
        .send((id, ticket, job.run()))
        .unwrap();
    app.poll_loads();
    app.track_navigation();
    assert_eq!(where_am_i(&app), ("long_a.txt".to_owned(), 149));
    assert!(app.jumps.navigation.can_go(true));

    app.navigate(true);
    assert_eq!(active_name(&app), "note_b.txt");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn back_navigation_into_shrunk_file_syncs_clamped_line_and_keeps_forward_history() {
    let dir = navigation_folder("shrunk-nav");
    let a = dir.join("shrunk_a.txt");
    let b = dir.join("note_b.txt");
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&a, long).unwrap();
    std::fs::write(&b, "second file\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&a);
    app.goto_line("150");
    app.track_navigation();
    assert_eq!(where_am_i(&app), ("shrunk_a.txt".to_owned(), 149));

    app.open_path(&b);
    app.track_navigation();

    // 关闭 `shrunk_a.txt` 并将其在磁盘上截短为 5 行，然后后退重开。
    let a_idx = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "shrunk_a.txt")
        .unwrap();
    app.close_tab(a_idx);
    std::fs::write(&a, "l0\nl1\nl2\nl3\nl4\n").unwrap();

    app.navigate(false);
    assert_eq!(active_name(&app), "shrunk_a.txt");
    assert!(app.jumps.navigation.can_go(true));

    // 光标已钳位到文末附近；再小幅移动 1 行不得因旧行号差值 > FAR 而清空前进栈。
    app.goto_line("4");
    app.track_navigation();
    assert!(
        app.jumps.navigation.can_go(true),
        "small move after clamped restore must not truncate forward history"
    );

    app.navigate(true);
    assert_eq!(active_name(&app), "note_b.txt");

    let _ = std::fs::remove_dir_all(&dir);
}
