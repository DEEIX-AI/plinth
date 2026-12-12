//! 源码句子专注、智能标点、新建模板、页面设置与打印、源码拼写检查与自动更正集成测试。

use plinth_config::{FocusMode, PdfPageSize};
use plinth_core::Selection;
use plinth_editor::{Command, PreviewMode};
use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::input::keyboard::KeyPress;
use crate::keymap::Action;
use crate::layout::{Setting, SettingsPage};

fn doc_text(app: &App) -> String {
    app.editor
        .active()
        .and_then(|d| d.text().rope())
        .map(|r| r.to_string())
        .unwrap_or_default()
}

fn press_text(app: &mut App, text: &str) {
    for c in text.chars() {
        let mut buf = [0u8; 4];
        let s = c.encode_utf8(&mut buf);
        let key = if c == ' ' {
            Key::Named(NamedKey::Space)
        } else {
            Key::Character(s.into())
        };
        let press = KeyPress {
            state: ElementState::Pressed,
            logical_key: key,
            physical_key: PhysicalKey::Code(KeyCode::KeyA),
            location: KeyLocation::Standard,
            text: Some(s.to_owned()),
            repeat: false,
        };
        app.on_key_press(&press, s, None);
    }
}

fn press_backspace(app: &mut App) {
    let press = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(NamedKey::Backspace),
        physical_key: PhysicalKey::Code(KeyCode::Backspace),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&press, "", None);
}

#[test]
fn source_sentence_focus_computes_sentence_range_and_renders() {
    let dir = sample_folder("menu-features-source-sentence-focus");
    let path = dir.join("note.md");
    let text = "First sentence here. Second sentence follows. Third sentence ends.\n";
    std::fs::write(&path, text).unwrap();

    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Source);
    app.set_markdown_focus_mode(FocusMode::Sentence);
    app.focus = Focus::Editor;
    if let Some(doc) = app.editor.active_mut() {
        doc.selection = Selection::point(25);
    }
    let rope = app.editor.active().unwrap().text().rope().unwrap();
    let range = plinth_richtext::sentence_char_range(rope, 25);
    assert_eq!(&text[range.clone()], "Second sentence follows.");

    paint_once(&mut app);
    assert!(
        app.desktop_menu_state(Action::MarkdownFocusSentence)
            .checked
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn smart_punctuation_toggles_convert_undo_and_guard_protected_contexts() {
    let dir = sample_folder("menu-features-smart-punctuation");
    let path = dir.join("note.md");
    std::fs::write(&path, "").unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Source);
    app.focus = Focus::Editor;

    // 默认关闭，先开启三项智能标点。
    assert!(!app.desktop_menu_state(Action::ToggleSmartQuotes).checked);
    assert!(!app.desktop_menu_state(Action::ToggleSmartDashes).checked);
    assert!(
        !app.desktop_menu_state(Action::ToggleTextReplacements)
            .checked
    );
    assert!(app.run_action(Action::ToggleSmartQuotes));
    assert!(app.run_action(Action::ToggleSmartDashes));
    assert!(app.run_action(Action::ToggleTextReplacements));
    assert!(app.desktop_menu_state(Action::ToggleSmartQuotes).checked);
    assert!(app.desktop_menu_state(Action::ToggleSmartDashes).checked);
    assert!(
        app.desktop_menu_state(Action::ToggleTextReplacements)
            .checked
    );

    // 智能引号配对、跳过与空对回退。
    press_text(&mut app, "\"hi\"");
    assert_eq!(doc_text(&app), "“hi”");
    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "\"");
    assert_eq!(doc_text(&app), "“”");
    press_backspace(&mut app);
    assert_eq!(doc_text(&app), "");

    // 单步撤销回到 ASCII 直引号。
    press_text(&mut app, "\"");
    assert_eq!(doc_text(&app), "“”");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), "\"");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), "");

    // 智能破折号（跳过分隔线）与文本替换。
    press_text(&mut app, "foo--bar- ");
    assert_eq!(doc_text(&app), "foo–bar- ");
    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "a---b");
    assert_eq!(doc_text(&app), "a—b");

    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "---");
    assert_eq!(doc_text(&app), "---");

    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "(c) -> !=");
    assert_eq!(doc_text(&app), "© → ≠");

    // 代码文件保持纯 ASCII，不做智能替换。
    let rs_path = dir.join("main.rs");
    std::fs::write(&rs_path, "").unwrap();
    app.open_path(&rs_path);
    app.focus = Focus::Editor;
    press_text(&mut app, "\"a--b\" -> ");
    assert_eq!(doc_text(&app), "\"a--b\" -> ");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_from_template_picker_lists_filters_excludes_themes_and_creates_note() {
    let dir = sample_folder("menu-features-templates");
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("templates/sprint-retro.md"),
        "# {{title}} · {{date}}\n\n- Keep\n- Fix\n",
    )
    .unwrap();
    let seed = dir.join("seed.md");
    std::fs::write(&seed, "seed\n").unwrap();

    let mut app = app_with(&seed, false);
    assert!(app.run_action(Action::SwitchInstalledTheme));
    assert!(app.overlays.picker.themes);

    assert!(app.desktop_menu_state(Action::NewFromTemplate).enabled);
    assert!(app.run_action(Action::NewFromTemplate));
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.templates);
    assert!(!app.overlays.picker.themes);
    assert!(app.overlays.picker.theme_rows.is_empty());
    assert_eq!(app.focus, Focus::Picker);
    assert!(app.overlays.picker.template_entries.len() >= 6);
    paint_once(&mut app);

    app.edit_field(|f| {
        f.set_text("sprint-retro");
        true
    });
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.picker_accept();

    assert!(!app.overlays.picker.open);
    assert!(!app.overlays.picker.templates);
    let created = doc_text(&app);
    assert!(created.starts_with("# sprint-retro · "));
    assert!(!created.contains("{{date}}"));
    assert!(!created.contains("{{title}}"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn page_setup_and_print_render_pdf_with_configured_page_size() {
    let dir = sample_folder("menu-features-print");
    let path = dir.join("printable.md");
    std::fs::write(&path, "# Print Test\n\nBody paragraph for PDF export.\n").unwrap();

    let mut app = app_with(&path, false);
    assert!(app.run_action(Action::PageSetup));
    assert!(app.settings.open);
    assert_eq!(
        app.settings.selected.page(),
        Some(SettingsPage::ImportExport)
    );
    assert_eq!(app.settings.selected, Setting::ExportPdfPageSize);
    app.close_settings();

    app.config.export_pdf_page_size = Some(PdfPageSize::Letter);
    assert!(app.desktop_menu_state(Action::Print).enabled);
    assert!(app.run_action(Action::Print));

    let pdf_path = app
        .last_print_pdf
        .take()
        .expect("print should generate PDF in test mode");
    let bytes = std::fs::read(&pdf_path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("/MediaBox [0 0 612"),
        "expected Letter media box in generated PDF"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_spell_check_context_menu_and_auto_correct_work_end_to_end() {
    let dir = sample_folder("menu-features-spell");
    let path = dir.join("note.md");
    std::fs::write(&path, "wrld sentance has speling.\n").unwrap();

    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Source);
    app.focus = Focus::Editor;
    assert!(app.desktop_menu_state(Action::CheckSpellingNow).enabled);
    assert!(app.action_available(Action::CheckSpellingNow));
    assert!(app.run_action(Action::CheckSpellingNow));

    let doc_id = app.editor.active().unwrap().id;
    assert_eq!(app.source_spell.visible_doc, Some(doc_id));
    assert!(app.source_spell.issues.iter().any(|i| i.word == "wrld"));
    assert!(app.source_spell.issues.iter().any(|i| i.word == "sentance"));
    paint_once(&mut app);

    // 把光标放在 `sentance` 上打开源码右键菜单，确认包含拼写替换与添加到词典。
    let sent_pos = doc_text(&app).find("sentance").unwrap();
    if let Some(doc) = app.editor.active_mut() {
        doc.selection = Selection::point(sent_pos + 1);
    }
    app.open_context_menu(MenuTarget::Editor(doc_id), (40.0, 40.0));
    let spell_ctx = app
        .preview
        .markdown
        .menu_spell
        .clone()
        .expect("source editor context menu should include spell suggestions");
    assert_eq!(spell_ctx.word, "sentance");
    assert!(
        spell_ctx
            .suggestions
            .iter()
            .any(|s| s.eq_ignore_ascii_case("sentence"))
    );
    app.run_menu_command(MenuCommand::SpellReplace(0));
    assert_eq!(doc_text(&app), "wrld sentence has speling.\n");

    // 添加到自定义词典后，该词不再报告拼写问题。
    let first_pos = doc_text(&app).find("wrld").unwrap();
    if let Some(doc) = app.editor.active_mut() {
        doc.selection = Selection::point(first_pos);
    }
    app.open_context_menu(MenuTarget::Editor(doc_id), (40.0, 40.0));
    app.run_menu_command(MenuCommand::SpellAddToDictionary);
    assert!(
        app.config
            .markdown_spell_check_dictionary
            .as_ref()
            .is_some_and(|d| d.iter().any(|w| w == "wrld"))
    );
    assert!(!app.source_spell.issues.iter().any(|i| i.word == "wrld"));

    // 自动更正拼写开关及两步撤销。
    assert!(
        !app.desktop_menu_state(Action::ToggleAutoCorrectSpelling)
            .checked
    );
    assert!(app.run_action(Action::ToggleAutoCorrectSpelling));
    assert!(
        app.desktop_menu_state(Action::ToggleAutoCorrectSpelling)
            .checked
    );

    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "teh ");
    assert_eq!(doc_text(&app), "the ");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), "teh ");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), "teh");

    // 保留大小写与句末标点边界；代码块内和代码文件不触发。
    app.run(Command::SelectAll);
    app.run(Command::Insert(String::new()));
    press_text(&mut app, "Recieve.");
    assert_eq!(doc_text(&app), "Receive.");

    app.run(Command::SelectAll);
    app.run(Command::Insert("`".into()));
    press_text(&mut app, "teh ");
    assert_eq!(doc_text(&app), "`teh `");

    let py_path = dir.join("code.py");
    std::fs::write(&py_path, "").unwrap();
    app.open_path(&py_path);
    app.focus = Focus::Editor;
    assert!(!app.action_available(Action::CheckSpellingNow));
    press_text(&mut app, "teh ");
    assert_eq!(doc_text(&app), "teh ");

    let _ = std::fs::remove_dir_all(&dir);
}
