//! [`Document::execute`] 的测试：缩进跟随文件、括号补全和成对删除、粘贴调整缩进、撤销、选区扩大与
//! 缩小、上下移动保持显示列、只读文档。

use super::*;
use crate::DocumentId;

fn doc(file: &str, text: &str, pos: usize) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.selection = Selection::point(pos);
    doc.set_language(file);
    doc
}

fn text(doc: &Document) -> String {
    doc.text_range(0, usize::MAX).unwrap()
}

fn type_str(doc: &mut Document, s: &str) {
    for c in s.chars() {
        doc.execute(Command::Insert(c.to_string()), 10, 4);
    }
}

#[test]
fn markdown_line_commands_preserve_code_fence_boundaries() {
    let source = "Before.\r\n\r\n```rust\r\nlet a = 1;\r\nlet b = 2;\r\n```\r\n\r\nAfter.\r\n";
    let mut d = doc("test.md", source, 0);
    d.selection = Selection::point(d.text().line_start(3));
    d.execute(Command::ToggleComment, 10, 4);
    assert_eq!(text(&d), source.replace("let a", "// let a"));
    d.execute(Command::ToggleComment, 10, 4);
    assert_eq!(text(&d), source);

    d.selection = Selection::point(d.text().line_start(4));
    d.execute(Command::JoinLines, 10, 4);
    assert_eq!(text(&d), source);
    d.selection = Selection::point(d.text().line_start(3));
    d.execute(Command::JoinLines, 10, 4);
    assert_eq!(
        text(&d),
        source.replace("let a = 1;\r\nlet b", "let a = 1; let b")
    );

    d.execute(Command::Undo, 10, 4);
    d.selection = Selection::new(d.text().line_start(1), d.text().line_start(4));
    d.execute(Command::JoinLines, 10, 4);
    d.execute(Command::ToggleComment, 10, 4);
    assert_eq!(text(&d), source);
}

#[test]
fn indentation_follows_the_file_not_the_language() {
    let dir = crate::test_util::scratch("indent");

    // 文件使用 2 空格缩进，覆盖语言的默认值（4 空格）：Tab 键和回车都按 2 空格缩进。
    let two = dir.join("two.rs");
    std::fs::write(&two, "fn a() {\n  b();\n  if c {\n    d();\n  }\n}\n").unwrap();
    let mut d = Document::open(DocumentId(1), two).unwrap();
    assert_eq!(d.indent(), plinth_core::Indent::Spaces(2));
    d.selection = Selection::point(d.text().line_start(1) + 6);
    d.execute(Command::Newline, 10, 4);
    let line = d.text().line_content(2).slice().to_string();
    assert_eq!(line, "  ");
    d.execute(Command::Indent, 10, 4);
    assert_eq!(d.text().line_content(2).slice().to_string(), "    ");

    // 文件使用制表符缩进，覆盖语言的默认值（4 个空格）。
    let tabs = dir.join("tabs.py");
    std::fs::write(&tabs, "def a():\n\tif b:\n\t\tc()\n").unwrap();
    let mut d = Document::open(DocumentId(2), tabs).unwrap();
    assert_eq!(d.indent(), plinth_core::Indent::Tabs);
    d.selection = Selection::point(0);
    d.execute(Command::Indent, 10, 4);
    assert!(text(&d).starts_with("\tdef"));

    // 新文件无法推断缩进，使用语言的默认值。
    assert_eq!(doc("a.rs", "", 0).indent(), plinth_core::Indent::Spaces(4));

    let _ = std::fs::remove_dir_all(&dir);
}

fn backspace(file: &str, content: &str, pos: usize) -> (String, usize) {
    let mut d = doc(file, content, pos);
    d.execute(Command::Backspace { word: false }, 10, 4);
    (text(&d), d.selection.head)
}

#[test]
fn backspace_removes_empty_pairs_together() {
    assert_eq!(backspace("a.py", "()", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "f([])", 3), ("f()".to_owned(), 2));
    assert_eq!(backspace("a.py", "{}", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "\"\"", 1), (String::new(), 0));
    assert_eq!(backspace("a.py", "x = ''", 5), ("x = ".to_owned(), 4));
    assert_eq!(backspace("a.py", "[\"\", 4]", 2), ("[, 4]".to_owned(), 1));
    assert_eq!(backspace("a.js", "``", 1), (String::new(), 0));
}

#[test]
fn paste_normalizes_line_endings() {
    let mut d = doc("a.py", "", 0);
    d.line_ending = plinth_core::LineEnding::CrLf;
    d.execute(Command::Paste("a\nb\r\nc".into()), 10, 4);
    assert_eq!(text(&d), "a\r\nb\r\nc");

    // 调整缩进后粘贴：一次撤销即可还原。
    let mut d = doc("a.py", "if x:\n    ", 10);
    d.execute(Command::Paste("        a()\n        b()\n".into()), 10, 4);
    assert_eq!(text(&d), "if x:\n    a()\n    b()\n");
    d.execute(Command::Undo, 10, 4);
    assert_eq!(text(&d), "if x:\n    ");
}

#[test]
fn readonly_rejects_edits_but_moves() {
    let mut d = doc("a.py", "abc", 0);
    d.readonly = true;
    d.execute(Command::Insert("x".into()), 10, 4);
    d.execute(
        Command::MoveRight {
            word: false,
            extend: false,
        },
        10,
        4,
    );
    assert_eq!(text(&d), "abc");
    assert_eq!(d.selection, Selection::point(1));
}

#[test]
fn auto_pair_options_control_brackets_and_smart_quote_pair_backspace() {
    let mut d = doc("a.md", "", 0);
    d.auto_pair.brackets = false;
    type_str(&mut d, "(hi");
    assert_eq!(text(&d), "(hi");

    let mut skip = doc("a.md", "()", 1);
    skip.auto_pair.brackets = false;
    type_str(&mut skip, ")");
    assert_eq!(text(&skip), "())");

    let mut del = doc("a.md", "()", 1);
    del.auto_pair.brackets = false;
    del.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(text(&del), ")");

    let mut quotes = doc("a.md", "“”", 1);
    quotes.auto_pair.smart_quotes = true;
    quotes.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(text(&quotes), "");
}
