//! 编辑区行为的测试：剪贴板、右键菜单、自动保存、`.editorconfig`、状态栏的缩进与编码、
//! 滚动条标记、书签、CSV 列对齐、自动换行。

use super::*;
use crate::keymap::Action;

#[test]
fn copying_without_a_selection_copies_and_pastes_whole_lines() {
    let dir = search_folder("clipboard");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let line = |app: &App, n: usize| {
        let text = app.editor.active().unwrap().text();
        text.line_content(n).slice().to_string()
    };

    // 光标位于第二行且没有选区：复制整行，包含行尾换行符。
    app.select(15, 15);
    app.copy(false);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("    let config = load_config();\n")
    );

    // 粘贴整行内容时，插入到光标所在行的上方，而不是光标处。
    app.select(0, 0);
    app.paste();
    assert_eq!(line(&app, 0), "    let config = load_config();");
    assert_eq!(line(&app, 1), "fn main() {");

    // 有选区时复制选区内容，粘贴时按普通文本在光标处插入。
    app.select(4, 7);
    app.copy(false);
    assert_eq!(app.clipboard.copied.as_deref(), Some("let"));
    app.select(0, 0);
    app.paste();
    assert!(line(&app, 0).starts_with("let    let"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auto_save_writes_on_switching_tabs_and_leaving_the_window() {
    let dir = plinth_config::files::canonicalize(sample_folder("auto-save")).unwrap();
    let mut app = app_with(&dir, false);
    let (a, b) = (dir.join("a.txt"), dir.join("short.rs"));
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let original = read(&a);

    app.open_path(&a);
    app.run(Command::Insert("x".into()));

    // 测量窗口失焦也会触发保存，模拟键入不能写回样稿。
    app.frame.bench = crate::bench::Bench::live_typing();
    app.config.auto_save = Some(plinth_config::AutoSave::OnFocusChange);
    let id = app.editor.active().unwrap().id;
    app.auto_save(&[id]);
    app.wait_for_saves();
    assert_eq!(read(&a), original);
    assert!(app.editor.active().unwrap().is_dirty());
    assert!(!app.save_document(id, None));
    app.frame.bench = crate::bench::Bench::off();

    // 未开启自动保存：切换标签不保存。
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&b);
    assert_eq!(read(&a), original);
    let a_index = app
        .editor
        .documents
        .iter()
        .position(|d| d.path.as_deref() == Some(&*a));

    // 开启自动保存：切换离开时保存，且不在状态栏提示。
    app.config.auto_save = Some(plinth_config::AutoSave::OnFocusChange);
    app.status.message = None;
    app.activate_tab(a_index.unwrap());
    app.run(Command::Insert("y".into()));
    app.open_path(&b);
    assert!(read(&a).starts_with("xy"), "{}", read(&a));
    assert!(app.status.message.is_none());
    assert!(
        app.editor
            .documents
            .iter()
            .all(|d| !d.is_dirty() || d.path.as_deref() == Some(&*b))
    );

    // 窗口失去焦点：保存所有有修改的文档。
    app.run(Command::Insert("z".into()));
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(read(&b).starts_with('z'));

    // 磁盘文件已被其他程序修改（修改时间设为当前时间之后 5 秒，保证晚于文档记录的时间）：
    // 自动保存不覆盖，留待用户决定。
    app.open_path(&b);
    app.run(Command::Insert("w".into()));
    let later = web_time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::write(&b, "theirs\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert_eq!(read(&b), "theirs\n");
    assert!(app.editor.active().unwrap().is_dirty());

    // 磁盘上的文件被其他程序删除后，自动保存不写回文件，只提示一次如何重新创建；再次失去焦点
    // 不再提示。用户手动保存时仍然新建文件。
    std::fs::remove_file(&b).unwrap();
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(!b.exists());
    assert!(app.editor.active().unwrap().is_dirty());
    let notice = app.notice.text.take().unwrap();
    assert!(notice.contains("已从磁盘上删除"), "{notice}");
    app.auto_save(&ids);
    assert!(app.notice.text.is_none());
    assert!(app.run_action(crate::keymap::Action::Save));
    assert!(b.exists());

    // 从未保存的新文档不自动保存：该文档没有路径，且自动保存不会弹出「另存为」。
    app.new_file();
    app.run(Command::Insert("new".into()));
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert!(app.editor.active().unwrap().is_dirty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 焦点离开编辑区（切到终端）时保存当前文档，查找条不算离开；「停止输入后」在最后一次修改
/// 一秒后保存，再修改时重新计时，没有保存成功的文档不反复重试。
#[test]
fn auto_save_writes_when_the_editor_loses_focus_and_after_typing_stops() {
    use plinth_config::AutoSave;
    use web_time::{Duration, Instant};
    let dir = plinth_config::files::canonicalize(sample_folder("auto-save-focus")).unwrap();
    let mut app = app_with(&dir, false);
    let a = dir.join("a.txt");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    let now = Instant::now();

    app.config.auto_save = Some(AutoSave::OnFocusChange);
    app.open_path(&a);
    app.focus = Focus::Editor;
    app.run(Command::Insert("x".into()));
    assert_eq!(app.auto_save_tick(now), None);
    app.focus = Focus::Search;
    app.auto_save_tick(now);
    assert!(!read(&a).starts_with('x'));
    app.focus = Focus::Editor;
    app.auto_save_tick(now);
    app.focus = Focus::Terminal;
    app.auto_save_tick(now);
    assert!(read(&a).starts_with('x'));

    app.config.auto_save = Some(AutoSave::AfterDelay);
    app.focus = Focus::Editor;
    app.run(Command::Insert("y".into()));
    let second = Duration::from_secs(1);
    assert_eq!(app.auto_save_tick(now), Some(now + second));
    let later = now + second / 2;
    app.run(Command::Insert("z".into()));
    assert_eq!(app.auto_save_tick(later), Some(later + second));
    assert_eq!(app.auto_save_tick(now + second), Some(later + second));
    assert!(read(&a).starts_with('x'));
    assert_eq!(app.auto_save_tick(later + second), None);
    assert!(read(&a).starts_with("xyz"), "{}", read(&a));

    // 没有路径的新文档保存不了：到期一次以后不再计时。
    app.new_file();
    app.run(Command::Insert("new".into()));
    assert!(app.auto_save_tick(now).is_some());
    assert_eq!(app.auto_save_tick(now + 2 * second), None);
    assert_eq!(app.auto_save_tick(now + 3 * second), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editorconfig_sets_indentation_and_tidies_on_save() {
    let dir = plinth_config::files::canonicalize(sample_folder("editorconfig")).unwrap();
    std::fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\nindent_style = space\nindent_size = 2\nend_of_line = lf\n\
         trim_trailing_whitespace = true\ninsert_final_newline = true\n[*.md]\n\
         trim_trailing_whitespace = false\n",
    )
    .unwrap();
    // 文件内容为四格缩进和 CRLF 行尾：缩进采用 `.editorconfig` 的设置，行尾在保存时才统一。
    let path = dir.join("app.py");
    std::fs::write(&path, "def run():\r\n    return 1   \r\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&path);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.indent(), plinth_core::Indent::Spaces(2));
    assert_eq!(app.editor.active_tab_width(), 2);

    // ⌘S：删除行尾空白，行尾统一为 LF，并补上末尾换行符（`insert_final_newline`）。
    // ⌘Z 一次撤销全部清理。
    let end = app.editor.active().unwrap().text().end_pos();
    app.select(end, end);
    app.run(Command::Insert("x = 2  ".into()));
    app.save_active();
    let read = || std::fs::read_to_string(&path).unwrap();
    assert_eq!(read(), "def run():\n    return 1\nx = 2\n");
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.line_ending, plinth_core::LineEnding::Lf);
    assert_eq!(
        doc.selection,
        plinth_core::Selection::point(doc.text().end_pos() - 1)
    );
    assert!(!doc.is_dirty());
    app.run(Command::Undo);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "def run():\r\n    return 1   \r\nx = 2  "
    );

    // 自动保存：光标所在行可能正在输入，不删除该行的行尾空白。
    app.config.auto_save = Some(plinth_config::AutoSave::OnFocusChange);
    let ids: Vec<DocumentId> = app.editor.documents.iter().map(|d| d.id).collect();
    app.auto_save(&ids);
    assert_eq!(read(), "def run():\n    return 1\nx = 2  \n");
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.selection,
        plinth_core::Selection::point(doc.text().end_pos() - 1)
    );

    // Markdown 中行尾两个空格表示换行；`.editorconfig` 对 `*.md` 关闭了
    // `trim_trailing_whitespace`，因此保留。
    let md = dir.join("notes.md");
    std::fs::write(&md, "a  \nb").unwrap();
    app.open_path(&md);
    app.run(Command::Insert("#".into()));
    app.save_active();
    assert_eq!(std::fs::read_to_string(&md).unwrap(), "#a  \nb\n");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_tidy_uses_the_destination_rules_and_keeps_an_explicit_newline() {
    use plinth_core::Selection;
    let dir = sample_folder("save-as-final-newline");
    std::fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*.txt]\ninsert_final_newline = false\n[*.md]\ninsert_final_newline = true\nend_of_line = crlf\n",
    ).unwrap();
    let src = dir.join("note.txt");
    let dst = dir.join("note.md");
    std::fs::write(&src, "").unwrap();
    let mut app = app_with(&src, false);
    app.config.insert_final_newline = Some(true);
    app.run(Command::Insert("甲".into()));
    app.save_active();
    assert_eq!(std::fs::read_to_string(&src).unwrap(), "甲");

    app.config.insert_final_newline = Some(false);
    let id = app.editor.active().unwrap().id;
    assert!(app.save_document(id, Some(dst.clone())));
    assert_eq!(std::fs::read_to_string(&dst).unwrap(), "甲\r\n");
    assert_eq!(app.editor.active().unwrap().selection, Selection::point(1));
    app.run(Command::Insert("乙".into()));
    app.save_all();
    app.wait_for_saves();
    assert_eq!(std::fs::read_to_string(&dst).unwrap(), "甲乙\r\n");
    assert_eq!(std::fs::read_to_string(&src).unwrap(), "甲");

    // 主动在最后一个换行后输入并回车，保存时仍应停留在新的空行。
    app.select(4, 4);
    app.run(Command::Insert("丙\n".into()));
    app.save_active();
    assert_eq!(std::fs::read_to_string(&dst).unwrap(), "甲乙\r\n丙\r\n");
    assert_eq!(app.editor.active().unwrap().selection, Selection::point(7));
}

#[test]
fn status_bar_changes_indentation_and_line_endings() {
    use plinth_core::{Indent, LineEnding};

    let dir = search_folder("status-indent");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let status_point = |app: &App, item: StatusItem| {
        let (rect, _) = app.hits.status.iter().find(|(_, i)| *i == item).unwrap();
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    fn doc(app: &App) -> &plinth_editor::Document {
        app.editor.active().unwrap()
    }

    // 缩进和行尾可点击，悬停时显示为按钮；点击缩进弹出菜单，当前使用的缩进方式打勾，
    // 宽度选项在子菜单中。
    let at = status_point(&app, StatusItem::Indent);
    app.on_mouse_move(at.0, at.1);
    assert_eq!(app.pointer.hover, Hover::Status(StatusItem::Indent));
    click(&mut app, at);
    assert_eq!(
        menu_commands(&app)[..2],
        [
            (MenuCommand::IndentUsingSpaces, true),
            (MenuCommand::IndentUsingTabs, true)
        ]
    );
    assert!(app.menu_checked(MenuCommand::IndentUsingSpaces));
    assert!(app.menu_checked(MenuCommand::IndentSize(4)));
    assert!(!app.menu_checked(MenuCommand::IndentSize(2)));

    // 选择宽度 2：之后按 Tab 插入两个空格，状态栏文案同步更新。
    app.run_menu_command(MenuCommand::IndentSize(2));
    assert_eq!(doc(&app).indent(), Indent::Spaces(2));
    assert_eq!(
        indent_label(doc(&app).indent(), 4),
        "空格：2",
        "状态栏的缩进标签显示空格数"
    );

    // 转换为制表符：已有的缩进全部转换，一次撤销即可还原。
    let at = status_point(&app, StatusItem::Indent);
    click(&mut app, at);
    app.run_menu_command(MenuCommand::ConvertToTabs);
    assert_eq!(doc(&app).indent(), Indent::Tabs);
    assert!(
        doc(&app)
            .text_range(0, usize::MAX)
            .unwrap()
            .contains("\tlet config")
    );
    assert_eq!(indent_label(Indent::Tabs, 2), "制表符长度: 2");
    app.run(Command::Undo);
    assert!(
        doc(&app)
            .text_range(0, usize::MAX)
            .unwrap()
            .contains("    let config")
    );

    // 行尾：当前的 LF 打勾，改为 CRLF；命令面板中的「更改行尾序列」弹出的是同一个菜单。
    paint(&mut app);
    let at = status_point(&app, StatusItem::LineEnding);
    click(&mut app, at);
    assert_eq!(
        menu_commands(&app),
        [
            (MenuCommand::LineEnding(LineEnding::Lf), true),
            (MenuCommand::LineEnding(LineEnding::CrLf), true)
        ]
    );
    assert!(app.menu_checked(MenuCommand::LineEnding(LineEnding::Lf)));
    app.run_menu_command(MenuCommand::LineEnding(LineEnding::CrLf));
    assert_eq!(doc(&app).line_ending, LineEnding::CrLf);
    assert!(doc(&app).is_dirty());
    app.run_action(crate::keymap::Action::ChangeEndOfLine);
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(crate::app::input::context_menu::MenuTarget::LineEnding(_))
    ));
    app.overlays.context_menu = None;

    // 仅供查看的输出标签（格式化输出）的状态栏上，可点击的项只有设置按钮。
    app.editor.show_output("格式化输出", "x\n");
    paint(&mut app);
    let items: Vec<StatusItem> = app.hits.status.iter().map(|&(_, item)| item).collect();
    assert_eq!(items, [StatusItem::Settings]);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn other_encodings_can_be_reopened_and_saved_from_the_status_bar() {
    use plinth_editor::Encoding;
    use plinth_editor::encoding::CHOICES;

    let dir = std::env::temp_dir().join(format!("plinth-encoding-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("readme.txt");
    let text = "这是一份用 GBK 写的说明文件，里面都是中文。\n";
    let gbk_encoding = CHOICES
        .iter()
        .find(|(_, label)| label.contains("GBK"))
        .unwrap()
        .0;
    let gbk = gbk_encoding.encode(text).unwrap();
    std::fs::write(&file, &gbk).unwrap();
    let mut app = app_with(&file, false);
    let index = |e: Encoding| CHOICES.iter().position(|(c, _)| *c == e).unwrap();
    let id = app.editor.active().unwrap().id;

    // 检测为简体中文，状态栏显示 GB18030：猜测为 GBK 时按其超集 GB18030 记录，
    // 保存时四字节的字符也能写回；该项可点击。
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().encoding.label(), "GB18030");
    assert!(
        app.hits
            .status
            .iter()
            .any(|&(_, i)| i == StatusItem::Encoding)
    );

    // 按 Big5 重新打开：解码结果与原文不同；再按 GBK 重新打开：恢复原文，且文档可编辑。
    let big5 = CHOICES
        .iter()
        .position(|(_, l)| l.contains("Big5"))
        .unwrap();
    app.run_status_command(MenuCommand::ReopenEncoding(big5), id);
    let doc = app.editor.active().unwrap();
    assert_ne!(doc.text().rope().unwrap().to_string(), text);
    let gbk_index = index(gbk_encoding);
    app.run_status_command(MenuCommand::ReopenEncoding(gbk_index), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), text);
    assert!(!doc.readonly);

    // 文档有未保存的修改时，重新打开需要先确认；测试中没有确认框，因此文档保持不变。
    app.run(Command::Insert("x".into()));
    app.run_status_command(MenuCommand::ReopenEncoding(gbk_index), id);
    assert!(app.editor.active().unwrap().is_dirty());

    // 以 UTF-8 编码保存：立即写入，文件变为 UTF-8。
    app.run_status_command(MenuCommand::SaveEncoding(index(Encoding::Utf8)), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8);
    assert!(!doc.is_dirty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("x{text}"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn word_wrap_folds_long_lines_to_the_editor_width() {
    let dir = sample_folder("word-wrap");
    let long = "word ".repeat(80);
    let path = dir.join("long.txt");
    // 其后追加 60 行，内容超出一屏，可以滚动。
    let filler = "x\n".repeat(60);
    std::fs::write(&path, format!("first\n{long}\nlast\n{filler}")).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    assert_eq!(app.row_count(), 64);

    // 开启自动换行（`⌥Z`）：长行折为多段显示，不再横向滚动，并在状态栏给出提示。
    app.run_action(Action::ToggleWordWrap);
    assert_eq!(app.config.word_wrap, Some(true));
    assert_eq!(app.status.message.as_deref(), Some("已开启自动换行"));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let rows = doc.rows_of(1);
    assert!(rows >= 3, "{rows}");
    assert_eq!(app.row_count(), 63 + rows);
    assert_eq!(doc.scroll_x, 0.0);

    // 点击第二段的开头：光标落在该段第一个字符之前。
    let t = app.layout.text;
    let y = t.y + 2.5 * app.fonts.line_height;
    let pos = app.pos_at(t.x + TEXT_PAD, y).unwrap();
    let doc = app.editor.active().unwrap();
    let start = doc.text().line_start(1) + doc.line_breaks(1).starts[0];
    assert_eq!(pos, start);

    // ↓ 按屏幕上的显示行移动：从第一行到长行的第一段，再到第二段。
    app.select(0, 0);
    app.run(plinth_editor::Command::MoveDown { extend: false });
    app.run(plinth_editor::Command::MoveDown { extend: false });
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.row_at(doc.selection.head), 2);

    // 编辑区变窄（侧栏变宽）：长行断为更多段；滚动位置顶部的文本行保持不变。宽度减少文本区的
    // 一半：减少固定宽度时，某些字体下断出的段数恰好不变。
    app.editor.active_mut().unwrap().scroll_line = 2.0;
    app.panels.sidebar.width += app.layout.text.w / 2.0;
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.rows_of(1) > rows);
    assert_eq!(doc.line_of_row(doc.scroll_line as usize), 1);

    // 再按 ⌥Z 关闭：每个文本行只占一个显示行。
    app.run_action(Action::ToggleWordWrap);
    paint(&mut app);
    assert_eq!(app.row_count(), 64);
    assert_eq!(app.status.message.as_deref(), Some("已关闭自动换行"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归：大文件的长行开启自动换行后，行首读取的截断处落在多字节字符中间（比上限少几个字节）
/// 时，后续各段仍能正确绘制。
#[test]
fn wrapped_long_lines_cut_inside_a_character_draw_every_part() {
    let dir = sample_folder("word-wrap-cut");
    let path = dir.join("cjk.sql");
    // 开头 1 个 ASCII 字符之后全是 3 字节的汉字：行首的读取上限落在某个汉字中间。
    let line = format!("a{}\n", "中".repeat(70_000));
    let count = plinth_editor::LARGE_FILE as usize / line.len() + 2;
    std::fs::write(&path, line.repeat(count)).unwrap();
    let mut app = app_with(&path, false);
    app.run_action(Action::ToggleWordWrap);
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_large() && doc.is_wrapping());
    let rows = doc.rows_of(0);
    app.editor.active_mut().unwrap().scroll_line = (rows - 2) as f64;
    paint(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}
