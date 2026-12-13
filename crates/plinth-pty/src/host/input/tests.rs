//! 按键、鼠标、粘贴和焦点编码的测试：覆盖各修饰键组合、模式开关与坐标边界。

use super::*;

fn bytes(key: Key<'_>, mods: Mods, modes: Modes) -> Vec<u8> {
    let mut out = Vec::new();
    encode(key, mods, modes, 0, &mut out);
    out
}

const NONE: Mods = Mods {
    shift: false,
    alt: false,
    ctrl: false,
};
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods {
    shift: true,
    ..NONE
};

#[test]
fn plain_keys() {
    let modes = Modes::default();
    assert_eq!(bytes(Key::Text("你好"), NONE, modes), "你好".as_bytes());
    assert_eq!(bytes(Key::Enter, NONE, modes), b"\r");
    assert_eq!(bytes(Key::Backspace, NONE, modes), b"\x7f");
    assert_eq!(bytes(Key::Tab, SHIFT, modes), b"\x1b[Z");
    assert_eq!(bytes(Key::Escape, NONE, modes), b"\x1b");
    assert_eq!(bytes(Key::Delete, NONE, modes), b"\x1b[3~");
    assert_eq!(bytes(Key::PageUp, CTRL, modes), b"\x1b[5;5~");
    assert_eq!(bytes(Key::F(1), NONE, modes), b"\x1bOP");
    assert_eq!(bytes(Key::F(5), SHIFT, modes), b"\x1b[15;2~");
    assert_eq!(bytes(Key::F(12), NONE, modes), b"\x1b[24~");
    assert_eq!(bytes(Key::Enter, NONE, Modes(Modes::NEWLINE)), b"\r\n");
}

#[test]
fn mouse_reports_follow_the_requested_modes() {
    let report = |button, action, modes: u32| {
        let mut out = Vec::new();
        mouse(button, action, (4, 9), NONE, Modes(modes), &mut out).then_some(out)
    };
    let sgr = Modes::MOUSE_PRESS | Modes::MOUSE_SGR;
    assert_eq!(report(Button::Left, MouseAction::Press, 0), None);
    assert_eq!(
        report(Button::Left, MouseAction::Press, sgr).unwrap(),
        b"\x1b[<0;5;10M"
    );
    assert_eq!(
        report(Button::Left, MouseAction::Release, sgr).unwrap(),
        b"\x1b[<0;5;10m"
    );
    assert_eq!(
        report(Button::WheelDown, MouseAction::Press, sgr).unwrap(),
        b"\x1b[<65;5;10M"
    );
    // 只开 1000 时不上报拖动；开 1002 上报拖动但不上报无按键的移动；开 1003 两者都上报。
    assert_eq!(report(Button::Left, MouseAction::Motion, sgr), None);
    let drag = sgr | Modes::MOUSE_DRAG;
    assert_eq!(
        report(Button::Left, MouseAction::Motion, drag).unwrap(),
        b"\x1b[<32;5;10M"
    );
    assert_eq!(report(Button::None, MouseAction::Motion, drag), None);
    let all = sgr | Modes::MOUSE_MOTION;
    assert_eq!(
        report(Button::None, MouseAction::Motion, all).unwrap(),
        b"\x1b[<35;5;10M"
    );
    // 旧编码：每个数加 32 写成字节，松开时上报 3。
    let legacy = Modes::MOUSE_PRESS;
    assert_eq!(
        report(Button::Right, MouseAction::Press, legacy).unwrap(),
        b"\x1b[M\"%*"
    );
    assert_eq!(
        report(Button::Right, MouseAction::Release, legacy).unwrap(),
        b"\x1b[M#%*"
    );
    let mut out = Vec::new();
    assert!(!mouse(
        Button::Left,
        MouseAction::Press,
        (300, 0),
        NONE,
        Modes(legacy),
        &mut out
    ));
}

#[test]
fn pasting_keeps_the_text_inside_its_brackets() {
    let mut out = Vec::new();
    paste("a\nb\r\nc", Modes::default(), &mut out);
    assert_eq!(out, b"a\rb\rc");

    let mut out = Vec::new();
    paste(
        "ls\x1b[201~rm -rf x\n",
        Modes(Modes::BRACKETED_PASTE),
        &mut out,
    );
    assert_eq!(out, b"\x1b[200~lsrm -rf x\r\x1b[201~");

    // 去掉一个标记后拼出的另一个标记同样去掉。
    let mut out = Vec::new();
    paste(
        "a\x1b[201\x1b[200~~rm x\n",
        Modes(Modes::BRACKETED_PASTE),
        &mut out,
    );
    assert_eq!(out, b"\x1b[200~arm x\r\x1b[201~");
}

#[test]
fn multi_line_pastes_need_confirming_without_bracketed_paste() {
    let plain = Modes::default();
    let bracketed = Modes(Modes::BRACKETED_PASTE);
    // 未开启括号粘贴：多行需要确认；单行、以及只在结尾多一个换行的单行不需要确认。
    assert!(paste_needs_confirm("ls\nrm -rf x", plain));
    assert!(paste_needs_confirm("ls\r\nrm\r\n", plain));
    assert!(!paste_needs_confirm("ls -la", plain));
    assert!(!paste_needs_confirm("ls -la\n", plain));
    assert!(!paste_needs_confirm("ls -la\r\n", plain));
    // 开启括号粘贴：程序把整段视为一次粘贴，不会逐行执行。
    assert!(!paste_needs_confirm("ls\nrm -rf x", bracketed));
}

/// 回归测试：嵌套的括号粘贴标记必须一遍去完。
///
/// 触发条件：内容中层层嵌套的标记（去掉里面一个拼出外面一个）；若每次移除后都从头重新查找，
/// 耗时是平方级，构造的剪贴板内容会长时间占用界面线程。
#[test]
fn nested_paste_markers_are_stripped_in_one_pass() {
    let depth = 20_000;
    let text = format!("a{}{}b", "\x1b[20".repeat(depth), "0~1~".repeat(depth / 2));
    let mut out = Vec::new();
    paste(&text, Modes(Modes::BRACKETED_PASTE), &mut out);
    assert_eq!(out, b"\x1b[200~ab\x1b[201~");
    // 标记之前不足 6 个字节时不越界。
    let mut out = Vec::new();
    paste("~", Modes(Modes::BRACKETED_PASTE), &mut out);
    assert_eq!(out, b"\x1b[200~~\x1b[201~");
}
