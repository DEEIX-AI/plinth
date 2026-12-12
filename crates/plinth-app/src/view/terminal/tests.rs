//! 终端绘制的测试：样式段按格切分。

use super::*;

#[test]
fn segments_follow_runs_by_cell_not_by_char() {
    let red = Style {
        fg: TermColor::Indexed(1),
        ..Style::default()
    };
    let line = Line {
        text: "中a\u{301}bc".into(),
        runs: vec![
            plinth_pty::protocol::Run {
                start: 0,
                style: Style::default(),
            },
            plinth_pty::protocol::Run {
                start: 3,
                style: red,
            },
        ],
        ..Line::default()
    };
    let parts = segments(&line);
    assert_eq!(parts.len(), 2);
    assert_eq!(
        (parts[0].start, parts[0].end, parts[0].text),
        (0, 3, "中a\u{301}")
    );
    assert_eq!((parts[1].start, parts[1].end, parts[1].text), (3, 5, "bc"));
    assert_eq!(width_at(&line, 0), 2);
    let cluster = cluster_at(&line, 3).unwrap();
    assert_eq!(cluster.base, 'b');
    assert_eq!(cluster.style.fg, TermColor::Indexed(1));
    // 组合字符跟着基本字符；宽字符的后半格和行尾没有字。
    let cluster = cluster_at(&line, 2).unwrap();
    assert_eq!((cluster.base, &cluster.marks[..]), ('a', &['\u{301}'][..]));
    assert!(cluster_at(&line, 1).is_none());
    assert!(cluster_at(&line, 9).is_none());
}
