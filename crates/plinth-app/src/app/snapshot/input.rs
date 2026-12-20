//! 输入的测试：浮层的焦点和快捷键、右键菜单、输入法接管的按键。

use super::*;

mod app_menu;
mod menu_features;
pub(super) mod menus;
mod touch;

#[test]
fn a_key_taken_by_the_input_method_is_no_shortcut_while_composing() {
    use crate::keymap::{KeyCode, Mods, Stroke};
    use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

    let dir = sample_folder("ime-shortcut");
    let mut app = app_with(&dir, false);
    app.pointer.modifiers = ModifiersState::CONTROL;
    let stroke = |app: &App| {
        app.stroke_of(
            &Key::Named(NamedKey::Process),
            "",
            PhysicalKey::Code(winit::keyboard::KeyCode::Comma),
            KeyLocation::Standard,
        )
    };
    let comma = Stroke {
        key: KeyCode::Char(','),
        mods: Mods::CTRL,
    };

    assert_eq!(stroke(&app), Some(comma));
    app.ime.preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.preedit.clear();
    app.ime.field_preedit = "ni".to_owned();
    assert_eq!(stroke(&app), None);
    app.ime.field_preedit.clear();
    assert_eq!(stroke(&app), Some(comma));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 组字文字只属于焦点所在的一处；焦点不在可以输入文字的位置时停用输入法并清空组字文字。
#[test]
fn composition_follows_the_focus() {
    use winit::event::Ime;

    let dir = sample_folder("ime-focus");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    assert!(app.takes_text());
    app.on_ime(Ime::Preedit("ni".into(), None));
    assert_eq!(app.preedit_at(Focus::Editor), "ni");
    assert_eq!(app.preedit_at(Focus::Terminal), "");

    // 焦点移到查找条后继续组字：文字只留在输入框里。
    app.open_search(false);
    assert!(app.focus.is_field() && app.takes_text());
    app.on_ime(Ime::Preedit("nih".into(), None));
    assert_eq!(
        (app.ime.preedit.as_str(), app.ime.field_preedit.as_str()),
        ("", "nih")
    );
    app.focus = Focus::Editor;
    app.on_ime(Ime::Preedit("niha".into(), None));
    assert_eq!(
        (app.ime.preedit.as_str(), app.ime.field_preedit.as_str()),
        ("niha", "")
    );

    // 文件树不能输入文字。
    app.focus = Focus::Tree;
    assert!(!app.takes_text());
    app.update_ime_area();
    assert!(app.ime.preedit.is_empty() && app.ime.field_preedit.is_empty());
    // 没有运行中的终端时，终端面板同样不能输入文字。
    app.focus = Focus::Terminal;
    assert!(!app.takes_text());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ime_slash_shortcut_toggles_markdown_source_mode_even_while_composing_on_macos() {
    use crate::app::input::keyboard::KeyPress;
    use plinth_editor::PreviewMode;
    use winit::event::{ElementState, Ime};
    use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey, PhysicalKey};

    let dir = sample_folder("ime-source-mode-toggle");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody\n").unwrap();
    let mut app = app_with(&note, false);
    app.set_preview_mode(PreviewMode::Preview);
    paint(&mut app);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );

    let cmd = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.pointer.modifiers = cmd;
    // 中文/日文输入法把 `/` 报告为 `、` 或 `Process`：均应触发源码模式切换。
    let press = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Character("、".into()),
        physical_key: PhysicalKey::Code(winit::keyboard::KeyCode::Slash),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&press, "、", None);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Source
    );

    // 切回实时排版；macOS 下即便处于组字状态，`⌘/` 仍应生效并清空未提交组字。
    if cfg!(target_os = "macos") {
        app.on_ime(Ime::Preedit("zhong".into(), Some((5, 5))));
        assert_eq!(app.ime.preedit, "zhong");
    }
    let process = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(NamedKey::Process),
        physical_key: PhysicalKey::Code(winit::keyboard::KeyCode::Slash),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&process, "", None);
    assert_eq!(
        app.editor.active().unwrap().preview_mode(),
        PreviewMode::Preview
    );
    assert!(app.ime.preedit.is_empty());

    // 设置页中中文标点 `，` + 主修饰键（`⌘,` / `Ctrl+,`）同样能关闭设置。
    app.open_settings();
    assert!(app.settings.open);
    let comma = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Character("，".into()),
        physical_key: PhysicalKey::Code(winit::keyboard::KeyCode::Comma),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&comma, "，", None);
    assert!(!app.settings.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recreated_window_does_not_inherit_ime_state_from_the_old_handle() {
    let dir = sample_folder("ime-reattach");
    let mut app = app_with(&dir, false);
    for allowed in [false, true] {
        app.ime.allowed = Some(allowed);
        app.ime.last_area = Some(plinth_render::Rect {
            x: 12.0,
            y: 36.0,
            w: 1.0,
            h: 20.0,
        });
        app.detach_window();
        assert_eq!(app.ime.allowed, None);
        assert_eq!(app.ime.last_area, None);
    }
}
