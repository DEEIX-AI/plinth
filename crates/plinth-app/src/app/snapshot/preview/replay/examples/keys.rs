//! 和其他回放一样，模拟美式物理键和已经由系统确定的逻辑字符。
//! 快捷键只接收白名单中的编辑操作，永远不把示例当作命令或菜单动作执行。
use super::{NamedKey, ReplayAction, ReplayAction::*};
use winit::keyboard::KeyCode;

pub(super) fn key(name: &str) -> Option<ReplayAction<'_>> {
    use NamedKey as K;
    Some(match name {
        "Home" => Key(K::Home),
        "End" => Key(K::End),
        "ArrowLeft" => Key(K::ArrowLeft),
        "ArrowRight" => Key(K::ArrowRight),
        "ArrowUp" => Key(K::ArrowUp),
        "ArrowDown" => Key(K::ArrowDown),
        "Backspace" => Key(K::Backspace),
        "Delete" => Key(K::Delete),
        "Tab" => Key(K::Tab),
        "Enter" => Key(K::Enter),
        "Escape" => Key(K::Escape),
        "Shift+Enter" => HardBreak,
        "Shift+Tab" => Outdent,
        "Shift+ArrowLeft" => ExtendLeft,
        "Shift+ArrowRight" => ExtendRight,
        "Shift+ArrowUp" => ExtendUp,
        "Shift+ArrowDown" => ExtendDown,
        "Shift+Home" => ExtendHome,
        "Shift+End" => ExtendEnd,
        "InsertFootnote" => InsertFootnote,
        "Undo" => Undo,
        "Redo" => Redo,
        "Space" => Character(" ", KeyCode::Space),
        _ => Character(name, physical(name)?),
    })
}

fn physical(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    let &[c] = name.as_bytes() else { return None };
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    Some(match c.to_ascii_lowercase() {
        b'a'..=b'z' => LETTERS[usize::from(c.to_ascii_lowercase() - b'a')],
        b'1' | b'!' => Digit1,
        b'2' | b'@' => Digit2,
        b'3' | b'#' => Digit3,
        b'4' | b'$' => Digit4,
        b'5' | b'%' => Digit5,
        b'6' | b'^' => Digit6,
        b'7' | b'&' => Digit7,
        b'8' | b'*' => Digit8,
        b'9' | b'(' => Digit9,
        b'0' | b')' => Digit0,
        b'-' | b'_' => Minus,
        b'=' | b'+' => Equal,
        b'[' | b'{' => BracketLeft,
        b']' | b'}' => BracketRight,
        b'/' | b'?' => Slash,
        b'\\' | b'|' => Backslash,
        b';' | b':' => Semicolon,
        b'\'' | b'"' => Quote,
        b',' | b'<' => Comma,
        b'.' | b'>' => Period,
        b'`' | b'~' => Backquote,
        b' ' => Space,
        _ => return None,
    })
}

#[test]
fn examples_use_physical_keys_for_ascii_but_never_dispatch_commands() {
    for c in b' '..=b'~' {
        let text = char::from(c).to_string();
        let Some(Character(logical, code)) = key(&text) else {
            panic!("{text}")
        };
        assert_eq!(logical, text);
        if c.is_ascii_alphanumeric() {
            assert_eq!(
                crate::keymap::us_char(code.into()),
                Some(c.to_ascii_lowercase().into())
            );
        }
    }
    assert_eq!(key("Shift+Home"), Some(ExtendHome));
    assert_eq!(key("Shift+End"), Some(ExtendEnd));
    for name in [
        "",
        "输入",
        "Cmd+S",
        "Ctrl+V",
        "Cmd+Shift+Home",
        "\t",
        "Escape ",
        "ab",
    ] {
        assert_eq!(key(name), None);
    }
}
