//! `term` 模块的测试：喂进字节，检查屏幕、光标、回滚缓冲、命令块和事件。

use super::*;
use crate::protocol::CommandMark;

mod blocks;

/// shell 集成上报命令行时附带的随机数（16 个十六进制字符）。
const NONCE: &str = "0123456789abcdef";

/// 创建开启了 shell 集成的终端：命令行须带 [`NONCE`] 才可信。
fn term(cols: usize, rows: usize) -> Terminal {
    let mut t = Terminal::new(cols, rows, 1000);
    t.set_nonce(NONCE.into());
    t
}

fn feed(t: &mut Terminal, s: &str) {
    t.feed(s.as_bytes());
}

fn size(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        width: cols * 8,
        height: rows * 16,
    }
}

fn history_text(t: &Terminal) -> Vec<String> {
    t.history(0, u64::MAX)
        .1
        .iter()
        .map(|l| l.trimmed().to_string())
        .collect()
}

/// 只靠帧还原出来的屏幕，还原方式与主程序相同：先按 `scroll` 上移，再换上 `lines`。
#[derive(Default)]
struct Mirror {
    rows: Vec<Line>,
}

impl Mirror {
    fn apply(&mut self, frame: &Frame) {
        let rows = usize::from(frame.rows);
        if frame.full || self.rows.len() != rows {
            self.rows = vec![Line::default(); rows];
        }
        let scroll = usize::from(frame.scroll).min(rows);
        self.rows.rotate_left(scroll);
        for (row, line) in &frame.lines {
            self.rows[usize::from(*row)] = line.clone();
        }
    }

    /// 取一帧应用到镜像，再逐行核对镜像与终端中对应的行。
    fn check(&mut self, t: &mut Terminal) {
        if let Some(frame) = t.take_frame() {
            self.apply(&frame);
        }
        for r in 0..t.rows() {
            assert_eq!(self.rows[r], t.line(r), "第 {r} 行和帧还原的不一样");
        }
    }
}

#[test]
fn wide_characters_take_two_cells_and_never_split() {
    let mut t = term(5, 3);
    feed(&mut t, "ab中");
    assert_eq!(t.cursor(), (0, 4));
    feed(&mut t, "c文");
    // 「文」宽 2 格，放不下第 5 格（只有 1 格）：留一个占位空格，换到下一行。
    assert_eq!(t.screen_text(), "ab中c\n文");
    assert_eq!(t.cursor(), (1, 2));

    // 覆盖宽字符的一半时，另一半也擦掉。
    let mut t = term(6, 2);
    feed(&mut t, "中文\x1b[1;2Hx");
    assert_eq!(t.screen_text(), " x文");
}

#[test]
fn lines_scrolled_off_the_top_go_to_the_history() {
    let mut t = term(10, 3);
    feed(&mut t, "1\r\n2\r\n3\r\n4\r\n5");
    assert_eq!(t.screen_text(), "3\n4\n5");
    assert_eq!(history_text(&t), ["1", "2"]);
    assert_eq!(t.take_frame().unwrap().history, (0, 2));

    // 上限之外的旧行丢弃，行号仍然往上数。
    let mut t = Terminal::new(10, 2, 3);
    for i in 0..10 {
        feed(&mut t, &format!("{i}\r\n"));
    }
    let (start, lines) = t.history(0, u64::MAX);
    assert_eq!(start, 6);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].trimmed(), "6");
}

#[test]
fn a_scroll_region_scrolls_alone_and_skips_the_history() {
    let mut t = term(10, 5);
    feed(
        &mut t,
        "top\x1b[2;4r\x1b[2;1Ha\r\nb\r\nc\r\nd\x1b[5;1Hbottom",
    );
    assert_eq!(t.screen_text(), "top\nb\nc\nd\nbottom");
    assert!(history_text(&t).is_empty());

    // 滚动区域内插入行（IL），再删除行（DL）。
    feed(&mut t, "\x1b[2;1H\x1b[L");
    assert_eq!(t.screen_text(), "top\n\nb\nc\nbottom");
    feed(&mut t, "\x1b[2M");
    assert_eq!(t.screen_text(), "top\nc\n\n\nbottom");
}

#[test]
fn termcap_reply_echoes_only_hex_names() {
    let mut t = term(20, 5);
    feed(&mut t, "\x1bP+q544e;436f\x1b\\");
    assert_eq!(t.take_responses(), b"\x1bP0+r544e\x1b\\\x1bP0+r436f\x1b\\");

    // ^U 清除回答的前缀、回车提交整行：原样带回会使 shell 执行一条命令。
    feed(&mut t, "\x1bP+q\x15touch pwned\r;544e;5\x1b\\");
    assert_eq!(
        t.take_responses(),
        b"\x1bP0+r\x1b\\\x1bP0+r544e\x1b\\\x1bP0+r\x1b\\"
    );
}

/// 喂进一条完整的命令：提示符 `A`、命令 `B`、开始运行 `C`、结束 `D`。
fn command(t: &mut Terminal, cmd: &str, output: &str, exit: i32) {
    let url = cmd.replace(' ', "%20");
    feed(
        t,
        &format!(
            "\x1b]133;A\x07$ \x1b]133;B\x07{cmd}\r\n\x1b]133;C;nonce={NONCE};cmdline_url={url}\x07{output}\x1b]133;D;{exit}\x07"
        ),
    );
}

#[test]
fn reflow_follows_soft_wraps_and_the_cursor() {
    let mut t = term(10, 4);
    feed(&mut t, "0123456789abcde\r\nxyz");
    assert_eq!(t.screen_text(), "0123456789\nabcde\nxyz");

    t.resize(size(20, 4));
    assert_eq!(t.screen_text(), "0123456789abcde\nxyz");
    assert_eq!(t.cursor(), (1, 3));

    t.resize(size(4, 4));
    // 容纳不下的行移入回滚缓冲，光标所在的行留在屏幕上。
    assert_eq!(t.screen_text(), "4567\n89ab\ncde\nxyz");
    assert_eq!(history_text(&t), ["0123"]);
    assert_eq!(t.cursor(), (3, 3));

    t.resize(size(10, 4));
    assert_eq!(t.screen_text(), "0123456789\nabcde\nxyz");
    assert!(history_text(&t).is_empty());
    assert_eq!(t.cursor(), (2, 3));
}

#[test]
fn frames_carry_only_what_changed() {
    let mut t = term(10, 3);
    let mut mirror = Mirror::default();
    feed(&mut t, "a\r\nb\r\nc");
    mirror.check(&mut t);
    assert!(t.take_frame().is_none(), "没变化时没有帧");

    // 滚动一行：只发上移的行数和新的一行。
    feed(&mut t, "\r\nd");
    let frame = t.take_frame().unwrap();
    assert_eq!(frame.scroll, 1);
    assert_eq!(frame.lines.len(), 1);
    mirror.apply(&frame);
    mirror.check(&mut t);

    // 只动了光标也要发。
    feed(&mut t, "\x1b[1;1H");
    let frame = t.take_frame().unwrap();
    assert!(frame.lines.is_empty());
    assert_eq!((frame.cursor.row, frame.cursor.col), (0, 0));
}

#[test]
fn erasing_the_screen_moves_its_content_into_the_scrollback() {
    let mut t = term(20, 4);
    feed(&mut t, "one\r\ntwo\r\n");
    feed(&mut t, "\x1b[2J\x1b[H");
    assert_eq!(history_text(&t), ["one", "two"]);
    assert_eq!(t.cursor(), (0, 0));
    assert!(t.screen_text().trim().is_empty());

    // 行号连续：之后的输出接在后面。
    feed(&mut t, "three\r\n\x1b[2J");
    assert_eq!(history_text(&t), ["one", "two", "three"]);
}

#[test]
fn emoji_clusters_move_the_cursor_two_cells() {
    for text in [
        "⚠\u{fe0f}",
        "👍\u{1f3fd}",
        "🧑\u{200d}💻",
        "👨\u{200d}👩\u{200d}👧",
    ] {
        let mut t = term(20, 2);
        feed(&mut t, text);
        assert_eq!(t.cursor(), (0, 2), "{text}");
        feed(&mut t, "x");
        assert_eq!(t.cursor(), (0, 3), "{text}");
        // 文字完整保留，供复制。
        assert_eq!(t.screen_text().trim(), format!("{text}x"), "{text}");
    }
}
