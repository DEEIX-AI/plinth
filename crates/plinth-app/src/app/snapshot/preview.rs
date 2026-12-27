//! Markdown 预览的测试：三段切换、后台解析、分栏联动滚动、点击链接、本地与远程图片、全屏查看
//! mermaid 图、截图与计时。

use plinth_editor::PreviewMode;

use super::*;

mod base;
mod block_handles;
mod caret;
mod clipboard;
mod editor_writing;
mod epub;
mod guides;
mod image_selection;
mod images;
mod interleaving;
mod invariants;
mod json;
mod line_boundaries;
mod list_geometry;
mod live;
mod markdown;
mod navigation;
mod options;
mod paste;
#[cfg(any(target_os = "macos", windows))]
mod pdf;
#[cfg(any(target_os = "macos", windows))]
mod pdf_places;
mod performance;
mod properties;
mod reading;
mod reflow;
mod replay;
mod seamless;
mod selection;
mod source_drawer;
mod source_interactions;
mod source_typography;
mod stage4_sections;
mod tables;
mod writing;
mod writing_latency;
mod zoom;

/// 覆盖常用 Markdown 写法的 README 样本。
const SAMPLE: &str = r#"<p align="center"><img src="logo.svg" width="64" alt="logo"></p>

# plinth 编辑器

一个用 **Rust** 写的轻量编辑器，*启动快*、占内存少。支持 `cargo xtask test`、~~旧的写法~~，
中文和 English 混排时按字换行，链接比如 [GitHub](https://github.com) 和 [安装](#安装)。

> [!NOTE]
> 预览跟着左边的文字实时更新。

## 安装

1. 下载发行版
2. 解压到 `/Applications`
   - 第一次打开要在设置里允许
   - 也可以自己编译

- [x] 三段切换
- [ ] 实时排版

```rust
fn main() {
    // 打印一行
    println!("hello, {}", 42);
}
```

| 功能 | 状态 | 说明 |
|:-----|:----:|-----:|
| 分栏 | ✅ | 左边改，右边看 |
| 预览 | ✅ | 只读 |
| 表格 | ✅ | 隔行铺底色 |

> 引用的文字是灰色的，
> 可以有多行。

---

脚注写在最后[^1]。

[^1]: 这是脚注的内容。
"#;

const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" rx="22" fill="#3296FC"/>
  <path d="M28 34 L40 68 L50 44 L60 68 L72 34" fill="none" stroke="#fff" stroke-width="8"
        stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##;

/// 打开 README，等预览完成解析与图片加载，返回应用和临时目录。
///
/// 读取与绘制图片的请求在绘制一帧时发出，因此用 `settle` 绘制多轮。
fn readme(name: &str, dark: bool, mode: PreviewMode) -> (App, PathBuf) {
    let dir = sample_folder(name);
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    let path = dir.join("README.md");
    std::fs::write(&path, SAMPLE).unwrap();
    let mut app = app_with(&path, dark);
    app.set_preview_mode(mode);
    settle(&mut app);
    (app, dir)
}

/// 只派发一次按键，不重绘，也不等待后台任务。
fn named_key(app: &mut App, key: winit::keyboard::NamedKey) {
    use crate::app::input::keyboard::KeyPress;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyLocation, NativeKeyCode, PhysicalKey};
    let press = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(key),
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&press, "", None);
}

fn assert_parsed_matches_full(app: &App) -> plinth_preview::markdown::Markdown {
    check_parsed(app, None)
}

/// Compare with the full editing parser at the byte offset sent to the parser.
/// Navigation may have moved the visible caret since that request.
fn assert_parsed_for_editing(
    app: &App,
    at: plinth_richtext::ByteOffset,
) -> plinth_preview::markdown::Markdown {
    check_parsed(app, Some(at))
}

fn check_parsed(
    app: &App,
    at: Option<plinth_richtext::ByteOffset>,
) -> plinth_preview::markdown::Markdown {
    assert!(
        app.preview
            .markdown
            .is_checked(app.editor.active().unwrap()),
        "尚未追平当前原文"
    );
    let text = doc_text(app);
    let parsed = app
        .preview
        .markdown
        .session
        .parsed
        .as_deref()
        .expect("live session parsed AST must exist");
    let options = app.markdown_parse_options();
    let full = match at {
        None => plinth_preview::markdown::parse_with_options(&text, options),
        Some(at) => {
            assert!(text.is_char_boundary(at.0));
            plinth_preview::markdown::parse_for_editing(&text, options, at.0)
        }
    };
    assert_eq!(
        parsed, &full,
        "incremental AST drifted from full parse for {text:?}"
    );
    full
}

fn settle(app: &mut App) {
    settle_markdown(app, 4);
}

#[test]
fn html_preview_renders_static_content_and_preserves_the_source() {
    use plinth_preview::markdown::Block;

    let dir = sample_folder("static-html-preview");
    let pages = dir.join("pages");
    std::fs::create_dir(&pages).unwrap();
    let path = pages.join("report.html");
    let html = r#"<!doctype html><head><title>Metadata</title><style>body{color:red}</style></head>
        <body><script>const example = '<style><script>';</SCRIPT>
        <h1>Weekly report</h1><p><strong>Results</strong> are ready.</p>
        <table><tr><th>Count</th><th>Day</th></tr><tr><td>24</td><td>Friday</td></tr></table>
        <p><img src="logo.svg" alt="Chart"><img src="../outside.svg" alt="Outside">
        <img src="external-link.svg" alt="Linked outside">
        <img src="https://example.invalid/remote.png" alt="Remote"></p></body>"#;
    std::fs::write(&path, html).unwrap();
    std::fs::write(pages.join("logo.svg"), LOGO).unwrap();
    std::fs::write(dir.join("outside.svg"), LOGO).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("outside.svg"), pages.join("external-link.svg")).unwrap();

    let mut app = app_with(&path, false);
    paint(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );
    assert!(app.preview_switch_available());
    assert!(app.browser_page().is_some());

    app.choose_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(matches!(
        doc.tab_surface(),
        plinth_editor::TabSurface::MarkdownPreview
    ));
    assert!(!doc.edits_text());
    assert!(!app.markdown_live());
    let parsed = app.preview.markdown.session.parsed.as_ref().unwrap();
    assert!(matches!(&parsed.blocks[0], Block::Heading(1, title) if title.text == "Weekly report"));
    assert!(parsed.blocks.iter().any(|b| matches!(b, Block::Table(..))));
    let images: Vec<&str> = parsed
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph(inline) => Some(&inline.images),
            _ => None,
        })
        .flatten()
        .map(|image| image.url.as_str())
        .collect();
    assert_eq!(images, ["logo.svg"]);
    let logo =
        crate::app::preview::markdown::image_path(doc.path.as_deref(), "logo.svg", false).unwrap();
    assert!(matches!(
        app.preview.markdown.images.get(&logo),
        Some(crate::app::preview::markdown::ImageSlot::Ready { .. })
    ));

    app.choose_preview_mode(PreviewMode::Split);
    settle(&mut app);
    assert_eq!(app.markdown_shown_area(), Some(app.layout.split));
    assert!(app.editor.active().unwrap().edits_text());
    app.choose_preview_mode(PreviewMode::Source);
    paint(&mut app);
    assert_eq!(doc_text(&app), html);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), html);
}

/// 按住 ⌘（其他平台为 Ctrl）在 `at` 处单击。
fn command_click(app: &mut App, at: (f32, f32)) {
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        command_modifiers()
    } else {
        winit::keyboard::ModifiersState::CONTROL
    };
    super::click(app, at);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
}

/// 返回文字光标在原文中的位置（字节偏移）之后的一段原文。
fn after_caret(app: &App, len: usize) -> String {
    let doc = app.editor.active().unwrap();
    let text = doc.text().rope().unwrap().to_string();
    let at = app.live_caret_source().unwrap();
    text[at..].chars().take(len).collect()
}

/// 返回光标在屏幕上的纵坐标（窗口坐标）。
fn caret_screen_y(app: &App) -> f32 {
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (_, y, _) = laid.caret_point(app.live_caret_source().unwrap()).unwrap();
    app.preview.markdown.area.y + y - app.preview.markdown.scroll()
}

/// 打开内容为 `text` 的 Markdown 文件，只看预览，等待解析、排版完成。
fn live_doc(name: &str, text: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("LIVE.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    (app, dir)
}

/// 打开内容为 `text` 的 Markdown 文件并直接进入可编辑预览，只做一次 `settle`。
pub(super) fn live_editing_doc(
    name: &str,
    text: &str,
    anchor: &str,
    configure: impl FnOnce(&mut App),
) -> (App, PathBuf) {
    let dir = empty_folder(name);
    let path = dir.join("LIVE.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    configure(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    set_caret(&mut app, anchor, true);
    app.start_live_editing();
    settle(&mut app);
    (app, dir)
}

#[test]
fn deeply_nested_documents_lay_out_and_paint() {
    // 嵌套超过上限的引用、列表、公式：排版和绘制同样按层递归，测试线程与后台线程的栈都是 2 MB。
    let lists: String = (0..300)
        .map(|i| format!("{}- x{i}\n", "  ".repeat(i)))
        .collect();
    let text = format!(
        "{} deep\n\n{lists}\n$${}x$$\n\n${}x$\n",
        ">".repeat(20_000),
        "{".repeat(50_000),
        "\\hat".repeat(50_000),
    );
    let (app, dir) = live_doc("md-deep", &text);
    assert!(app.preview.markdown.height > app.preview.markdown.area.h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回文档当前的文字。
fn doc_text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

/// 将光标放到第一处 `needle` 之后（`after` 为假时之前），等待排版完成。
fn set_caret(app: &mut App, needle: &str, after: bool) {
    let text = doc_text(app);
    let byte = text.find(needle).unwrap() + if after { needle.len() } else { 0 };
    let doc = app.editor.active_mut().unwrap();
    let pos = doc.text().rope().unwrap().byte_to_char(byte);
    doc.selection = plinth_core::Selection::point(pos);
}

fn put_caret(app: &mut App, needle: &str, after: bool) {
    set_caret(app, needle, after);
    settle(app);
}

/// 返回在光标处插入 `|` 后的文档文字。
fn with_caret(app: &App) -> String {
    let mut text = doc_text(app);
    text.insert(app.live_caret_source().unwrap(), '|');
    text
}

/// 返回预览上按下位置落在字符偏移 `offset` 之前的一点（逻辑像素）。
///
/// # Panics
///
/// 预览上找不到落在该字符上的一点时 panic。
fn point_of(app: &App, offset: usize) -> (f32, f32) {
    let area = app.preview.markdown.area;
    // 在预览上逐行扫描，寻找落在该字符上的位置。
    let mut y = area.y;
    while y < area.bottom() {
        let mut x = area.x;
        while x < area.right() {
            if app.preview.markdown.offset_at(x, y) == Some(plinth_richtext::VisualOffset(offset))
                && app.preview.markdown.offset_at(x + 4.0, y)
                    == Some(plinth_richtext::VisualOffset(offset + 1))
            {
                return (x, y);
            }
            x += 2.0;
        }
        y += 4.0;
    }
    panic!("预览上未找到第 {offset} 个字符");
}

#[test]
fn a_new_note_can_be_written_saved_and_reopened_in_the_single_view() {
    use crate::app::workspace::files::Pick;
    use crate::keymap::Action;
    use winit::{
        event::Ime,
        keyboard::{Key, NamedKey},
    };

    let dir = sample_folder("new-markdown-note");
    let mut app = app_with(&dir, false);
    App::apply_preview_state(&mut app.editor, &app.state);
    assert!(app.run_action(Action::NewFile));
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    let id = doc.id;
    assert!(doc.path.is_none() && !doc.is_dirty());
    assert!(app.markdown_live() && app.live_caret_shown());
    assert!(!app.run_action(Action::ChangeLanguageMode));
    assert_eq!(app.save_as_name(id), "untitled.md");

    app.run(Command::Insert("# ".into()));
    app.on_ime(Ime::Preedit("nihao".into(), Some((5, 5))));
    settle(&mut app);
    assert_eq!(doc_text(&app), "# ");
    app.on_ime(Ime::Commit("你好".into()));
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.run(Command::Insert("- 第一条".into()));
    settle(&mut app);
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    assert!(doc_text(&app).ends_with("- 第一条\n- "));
    assert!(app.run_action(Action::Undo));
    let source = "# 你好\n\n- 第一条";
    assert_eq!(doc_text(&app), source);

    let path = dir.join("我的笔记.md");
    app.on_picked(Pick::SaveAs(id), Some(path.clone()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(app.markdown_live());
    app.close_tab(app.editor.active.unwrap());
    app.open_path(&path);
    settle(&mut app);
    assert!(app.markdown_live());
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("你好") && shown.contains("第一条"),
        "{shown}"
    );

    let plus = app.tabs.new_tab;
    super::click(&mut app, (plus.x + plus.w / 2.0, plus.y + plus.h / 2.0));
    settle(&mut app);
    assert_eq!(
        app.editor.active().unwrap().reading,
        Some(plinth_editor::Reading::NewTab)
    );
    assert!(!app.editor.root().unwrap().join("untitled.md").exists());

    let new_document_row = app
        .hits
        .start
        .rect_of(&crate::app::StartAction::NewFile)
        .expect("New Document row on the start page");
    super::click(
        &mut app,
        (
            new_document_row.x + new_document_row.w / 2.0,
            new_document_row.y + new_document_row.h / 2.0,
        ),
    );
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.path.is_none() && doc.reading.is_none());
    assert_eq!(app.save_as_name(doc.id), "untitled.md");
    assert!(app.markdown_live() && app.live_caret_shown());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg(target_os = "macos")]
fn command_slash_toggles_markdown_source_and_still_comments_code() {
    use crate::keymap::{KeyCode, Mods, Stroke};

    let source = "---\ntitle: 标题\n---\n\n## 正文\n";
    let (mut app, dir) = live_doc("md-source-shortcut", source);
    app.config.markdown_shortcuts = Some(false);
    put_caret(&mut app, "正文", true);
    let selection = app.editor.active().unwrap().selection;
    let slash = Stroke {
        key: KeyCode::Char('/'),
        mods: Mods::META,
    };

    assert!(app.on_shortcut(slash));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.preview_mode(), PreviewMode::Source);
    assert_eq!(doc.selection, selection);
    assert!(doc.shows_text());
    assert_eq!(doc_text(&app), source);
    assert!(app.on_shortcut(slash));
    settle(&mut app);
    assert!(app.markdown_live());
    assert_eq!(doc_text(&app), source);

    let code = dir.join("hello.py");
    std::fs::write(&code, "print('hello')\n").unwrap();
    app.open_path(&code);
    paint(&mut app);
    assert!(!app.on_shortcut(slash));
    assert_eq!(doc_text(&app), "print('hello')\n");
    assert!(app.run_action(crate::keymap::Action::ToggleComment));
    assert_eq!(doc_text(&app), "# print('hello')\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_kind_of_file_keeps_its_own_preview_mode() {
    use plinth_editor::{PreviewKind, PreviewMode};

    let dir = sample_folder("preview-mode-per-kind");
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    let csv = dir.join("t.csv");
    let tsv = dir.join("t.tsv");
    let json = dir.join("data.json");
    let svg = dir.join("icon.svg");
    let html = dir.join("page.html");
    std::fs::write(&a, "# 标题\n").unwrap();
    std::fs::write(&b, "# 标题\n").unwrap();
    std::fs::write(&csv, "a,b\n1,2\n").unwrap();
    std::fs::write(&tsv, "a\tb\n1\t2\n").unwrap();
    std::fs::write(&json, "{}\n").unwrap();
    std::fs::write(&svg, LOGO).unwrap();
    std::fs::write(&html, "<p>hello</p>\n").unwrap();

    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    assert_eq!(
        PreviewKind::ALL.map(|kind| app.editor.preview_default(kind)),
        [PreviewMode::Preview; PreviewKind::ALL.len()]
    );

    let mode = |app: &App| app.editor.active().unwrap().preview_mode();
    for path in [&a, &csv, &tsv, &json, &svg, &html] {
        app.open_path(path);
        paint(&mut app);
        assert_eq!(mode(&app), PreviewMode::Preview, "{}", path.display());
    }

    // 各类文件可各自切换并持久化覆盖项；切回默认预览时清除记录，且不影响 Markdown。
    app.open_path(&csv);
    paint(&mut app);
    app.choose_preview_mode(PreviewMode::Split);
    assert_eq!(mode(&app), PreviewMode::Split);
    assert_eq!(
        app.state.preview_modes.get("table").map(String::as_str),
        Some("split")
    );

    app.open_path(&json);
    paint(&mut app);
    app.choose_preview_mode(PreviewMode::Source);
    assert_eq!(mode(&app), PreviewMode::Source);
    assert_eq!(
        app.state.preview_modes.get("json").map(String::as_str),
        Some("source")
    );

    app.open_path(&svg);
    paint(&mut app);
    app.choose_preview_mode(PreviewMode::Source);
    assert_eq!(mode(&app), PreviewMode::Source);
    assert_eq!(
        app.state.preview_modes.get("svg").map(String::as_str),
        Some("source")
    );

    app.open_path(&html);
    paint(&mut app);
    app.choose_preview_mode(PreviewMode::Source);
    assert_eq!(
        app.state.preview_modes.get("html").map(String::as_str),
        Some("source")
    );
    app.choose_preview_mode(PreviewMode::Preview);
    assert!(!app.state.preview_modes.contains_key("html"));

    app.open_path(&b);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    // 经过 JSON 序列化往返后，新窗口按状态恢复各类的方式并在重新打开文件时生效。
    let reloaded = plinth_config::State::parse(&app.state.to_json());
    let mut fresh = blank_app(false);
    App::apply_preview_state(&mut fresh.editor, &reloaded);
    assert_eq!(
        PreviewKind::ALL.map(|kind| fresh.editor.preview_default(kind)),
        [
            PreviewMode::Source,
            PreviewMode::Preview,
            PreviewMode::Split,
            PreviewMode::Source,
            PreviewMode::Preview,
            PreviewMode::Preview,
            PreviewMode::Preview,
        ]
    );
    for (path, expected) in [
        (&json, PreviewMode::Source),
        (&csv, PreviewMode::Split),
        (&svg, PreviewMode::Source),
        (&html, PreviewMode::Preview),
    ] {
        fresh.open_path(path);
        paint(&mut fresh);
        assert_eq!(mode(&fresh), expected, "{}", path.display());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 把 `files`（包中路径、内容）原样存放（不压缩）写成 zip，按 ZIP 文件格式（APPNOTE.TXT）
/// 逐字段写出；读取时不核对 CRC，校验字段固定写 0。
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let sizes = [
            (data.len() as u32).to_le_bytes(),
            (data.len() as u32).to_le_bytes(),
        ];
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0, 0, 0]);
        out.extend([0; 8]);
        out.extend(sizes.concat());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0, 0, 0]);
        central.extend([0; 8]);
        central.extend(sizes.concat());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// 一份 docx：两个标题、一段正文和包中的一张图（[`LOGO`]）。
fn sample_docx() -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let root = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{rel}/officeDocument\" Target=\"word/document.xml\"/>\
         </Relationships>"
    );
    let rels = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rI\" Type=\"{rel}/image\" Target=\"media/logo.svg\"/>\
         </Relationships>"
    );
    let heading = |level: u8, text: &str| {
        format!(
            "<w:p><w:pPr><w:outlineLvl w:val=\"{level}\"/></w:pPr>\
             <w:r><w:t>{text}</w:t></w:r></w:p>"
        )
    };
    let document = format!(
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         xmlns:r=\"{rel}\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\">\
         <w:body>{}{}<w:p><w:r><w:t>正文，</w:t></w:r><w:r><w:rPr><w:b/></w:rPr>\
         <w:t>加粗</w:t></w:r></w:p><w:p><w:r><w:drawing><wp:inline>\
         <wp:extent cx=\"914400\" cy=\"914400\"/><wp:docPr id=\"1\" name=\"标志\"/>\
         <a:graphic><a:graphicData><a:blip r:embed=\"rI\"/></a:graphicData></a:graphic>\
         </wp:inline></w:drawing></w:r></w:p></w:body></w:document>",
        heading(0, "季度报告"),
        heading(1, "概况"),
    );
    stored_zip(&[
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/logo.svg", LOGO.as_bytes()),
    ])
}

/// 写一份 `count` 页的 PDF（每页 US Letter 大小，612 × 792 点）：每页顶部用 Helvetica 写页号，
/// 下方绘制一条长度随页号变化的红色横条。交叉引用表按各对象的实际偏移写出。
#[cfg(any(target_os = "macos", windows))]
fn sample_pdf(count: usize) -> Vec<u8> {
    outlined_pdf(count, &[])
}

/// 与 [`sample_pdf`] 相同，另带目录：`outline` 的各项为标题、层级（顶层为 0）、指向的页
/// （从 0 起）和页内的高度（页面坐标，792 为上沿）。
#[cfg(any(target_os = "macos", windows))]
fn outlined_pdf(count: usize, outline: &[(&str, usize, usize, u32)]) -> Vec<u8> {
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {count} >>",
            (0..count)
                .map(|k| format!("{} 0 R", 3 + k * 2))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    ];
    for k in 0..count {
        let content = format!(
            "BT /F1 36 Tf 72 700 Td (Page {}) Tj ET 1 0 0 rg 72 620 {} 40 re f",
            k + 1,
            100 + k * 40
        );
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R \
             /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 \
             /BaseFont /Helvetica >> >> >> >>",
            4 + k * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    if !outline.is_empty() {
        let root = objects.len() + 1;
        objects[0] = format!("<< /Type /Catalog /Pages 2 0 R /Outlines {root} 0 R >>");
        let id = |k: usize| root + 1 + k;
        let parent = |k: usize| (0..k).rev().find(|&j| outline[j].1 < outline[k].1);
        let next = |k: usize| {
            let level = outline[k].1;
            let after = outline[k + 1..].iter().position(|item| item.1 <= level);
            after.map(|j| k + 1 + j).filter(|&j| outline[j].1 == level)
        };
        let first = |k: usize| (outline.get(k + 1)).filter(|item| item.1 > outline[k].1);
        objects.push(format!("<< /Type /Outlines /First {} 0 R >>", id(0)));
        for (k, &(title, _, page, y)) in outline.iter().enumerate() {
            let mut body = format!(
                "<< /Title ({title}) /Parent {} 0 R /Dest [{} 0 R /XYZ 0 {y} 0]",
                parent(k).map_or(root, id),
                3 + page * 2
            );
            if let Some(n) = next(k) {
                body.push_str(&format!(" /Next {} 0 R", id(n)));
            }
            if first(k).is_some() {
                body.push_str(&format!(" /First {} 0 R", id(k + 1)));
            }
            objects.push(body + " >>");
        }
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (k, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", k + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// 打开 `path`，等待渲染线程完成打开和视口附近各页的渲染。
#[cfg(any(target_os = "macos", windows))]
fn open_pdf(path: &Path, dark: bool) -> App {
    let mut app = app_with(path, dark);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    paint(&mut app);
    app
}
