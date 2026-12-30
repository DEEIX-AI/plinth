//! The IME owns a candidate first, the active link or formula field second,
//! and the underlying note only after an explicit apply.
use super::*;
use winit::event::Ime;

const SRC: &str = "看 [文档](a.md) 和公式 $x^2$ 结尾。\n";

fn popover(math: bool) -> (App, PathBuf) {
    let (mut app, dir) = live_doc("md-popover-candidates", SRC);
    app.run_action(Action::ToggleHideMarkdownSyntax);
    settle(&mut app);
    if math {
        click_raw(&mut app, SRC.find("x^2").unwrap() + 1);
        settle(&mut app);
        app.preview
            .markdown
            .math_popover
            .as_mut()
            .unwrap()
            .tex
            .select_all();
    } else {
        click_raw(&mut app, SRC.find("档").unwrap());
        app.markdown_link(false);
        settle(&mut app);
        assert!(app.preview.markdown.link_popover.is_some());
        named_key(&mut app, NamedKey::Tab);
    }
    (app, dir)
}

fn start(app: &mut App) {
    app.on_ime(Ime::Preedit("zhi".into(), Some((3, 3))));
}

fn clear(app: &mut App) {
    app.on_ime(Ime::Preedit(String::new(), None));
}

fn finish(app: &mut App) {
    app.on_ime(Ime::Commit("值".into()));
}

#[test]
fn popover_keeps_candidate_keys_out_of_the_field_and_note() {
    for math in [false, true] {
        for paint in [false, true] {
            let (mut app, dir) = popover(math);
            let old = if math { "x^2" } else { "文档" };
            assert_eq!(
                app.seamless_popover_field_mut().unwrap().selected_text(),
                old
            );
            let before = app.editor.active().unwrap().selection;
            start(&mut app);
            for key in [
                NamedKey::Tab,
                NamedKey::Backspace,
                NamedKey::Delete,
                NamedKey::ArrowLeft,
                NamedKey::Enter,
            ] {
                named_key(&mut app, key);
                if paint {
                    paint_once(&mut app);
                }
                assert_eq!(doc_text(&app), SRC, "{key:?}");
                assert_eq!(app.editor.active().unwrap().selection, before);
                assert_eq!(
                    app.seamless_popover_field_mut()
                        .expect("still open")
                        .selected_text(),
                    old,
                    "{key:?}"
                );
            }
            clear(&mut app);
            if paint {
                paint_once(&mut app);
            }
            finish(&mut app);
            assert_eq!(app.seamless_popover_field_mut().unwrap().text(), "值");
            assert_eq!(doc_text(&app), SRC);
            named_key(&mut app, NamedKey::Enter);
            assert!(!app.has_seamless_popover());
            assert_eq!(doc_text(&app), SRC.replace(old, "值"));
            app.run(plinth_editor::Command::Undo);
            assert_eq!(doc_text(&app), SRC);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn popover_escape_during_composition_does_not_also_close_the_editor() {
    for math in [false, true] {
        let (mut app, dir) = popover(math);
        start(&mut app);
        named_key(&mut app, NamedKey::Escape);
        assert!(app.has_seamless_popover());
        clear(&mut app);
        named_key(&mut app, NamedKey::Escape);
        assert!(!app.has_seamless_popover());
        finish(&mut app);
        assert_eq!(doc_text(&app), SRC);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn popover_late_candidate_does_not_move_from_label_to_url_or_back() {
    for tabs in [1, 2] {
        let (mut app, dir) = popover(false);
        start(&mut app);
        clear(&mut app);
        for _ in 0..tabs {
            named_key(&mut app, NamedKey::Tab);
        }
        finish(&mut app);
        let pop = app.preview.markdown.link_popover.as_ref().unwrap();
        assert_eq!((pop.label.text(), pop.url.text()), ("文档", "a.md"));
        assert_eq!(doc_text(&app), SRC);
        start(&mut app);
        finish(&mut app);
        assert_eq!(app.seamless_popover_field_mut().unwrap().text(), "值");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn reopening_the_same_link_popover_does_not_reuse_a_cleared_candidate() {
    let (mut app, dir) = popover(false);
    start(&mut app);
    clear(&mut app);
    named_key(&mut app, NamedKey::Escape);
    app.markdown_link(false);
    named_key(&mut app, NamedKey::Tab);
    let field = app.seamless_popover_field_mut().unwrap();
    assert_eq!(field.selected_text(), "文档");
    finish(&mut app);
    assert_eq!(app.seamless_popover_field_mut().unwrap().text(), "文档");
    assert_eq!(doc_text(&app), SRC);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_tab_carrying_control_text_cannot_redirect_a_pending_link_label() {
    use crate::app::input::keyboard::KeyPress;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, KeyLocation, PhysicalKey};
    let (mut app, dir) = popover(false);
    start(&mut app);
    clear(&mut app);
    app.on_key_press(
        &KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Named(NamedKey::Tab),
            physical_key: PhysicalKey::Code(KeyCode::Tab),
            location: KeyLocation::Standard,
            text: Some("\t".into()),
            repeat: false,
        },
        "",
        None,
    );
    assert_eq!(
        app.seamless_popover_field_mut().unwrap().selected_text(),
        "a.md"
    );
    finish(&mut app);
    let url = app.seamless_popover_field_mut().unwrap();
    assert_eq!(url.selected_text(), "a.md");
    assert_eq!(url.text(), "a.md");
    assert_eq!(doc_text(&app), SRC);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_click_in_the_url_clears_the_previous_fields_candidate_before_paint() {
    let (mut app, dir) = popover(false);
    start(&mut app);
    settle(&mut app);
    assert_eq!(app.ime.field_preedit, "zhi");
    let rect = app.preview.markdown.link_popover.as_ref().unwrap().url_rect;
    assert!(rect.w > 0. && rect.h > 0.);
    super::super::click(&mut app, (rect.x + 12., rect.y + rect.h / 2.));
    assert_eq!(app.ime.field_preedit, "");
    assert_eq!(app.seamless_popover_field_mut().unwrap().text(), "a.md");
    clear(&mut app);
    finish(&mut app);
    let pop = app.preview.markdown.link_popover.as_ref().unwrap();
    assert_eq!((pop.label.text(), pop.url.text()), ("文档", "a.md"));
    start(&mut app);
    finish(&mut app);
    assert!(
        app.seamless_popover_field_mut()
            .unwrap()
            .text()
            .contains('值')
    );
    assert_eq!(doc_text(&app), SRC);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn link_field_undo_does_not_restore_an_old_candidate() {
    let (mut app, dir) = popover(false);
    start(&mut app);
    clear(&mut app);
    let field = app.seamless_popover_field_mut().unwrap();
    assert!(field.insert("临时"));
    assert!(field.undo());
    assert_eq!(field.selected_text(), "文档");
    finish(&mut app);
    assert_eq!(app.seamless_popover_field_mut().unwrap().text(), "文档");
    assert_eq!(doc_text(&app), SRC);
    std::fs::remove_dir_all(dir).unwrap();
}
