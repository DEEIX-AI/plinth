//! `wrap` 模块的测试：空白与标点处的断行、中日韩文字的断行禁则，
//! 以及行内位置与显示列的换算。

use super::*;

fn split(text: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let b = breaks(&chars, width, 4);
    (0..b.rows())
        .map(|r| chars[b.range(r, chars.len())].iter().collect())
        .collect()
}

#[test]
fn breaks_after_spaces_and_keeps_the_indent() {
    assert_eq!(split("short", 10), ["short"]);
    assert_eq!(split("hello world again", 11), ["hello world ", "again"]);
    assert_eq!(split("hello world again", 9), ["hello ", "world ", "again"]);
    // 后续各段缩进到与第一段缩进相同的显示列。
    let chars: Vec<char> = "    let value = compute(alpha, beta);".chars().collect();
    let b = breaks(&chars, 20, 4);
    assert_eq!(b.indent, 4);
    assert!(b.rows() >= 2);
    for r in 0..b.rows() {
        let seg = b.range(r, chars.len());
        let cells = b.indent_of(r) + seg.len();
        assert!(cells <= 20, "第 {r} 段 {cells} 格");
    }
    // 单词比行宽还长时在行宽处硬断。
    assert_eq!(split("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    // 缩进之后是超长单词：第一段不能只剩缩进，单词从第一段起就硬断。
    assert_eq!(
        split("    aaaaaaaaaaaaaaaaaaaa", 10),
        ["    aaaaaa", "aaaaaa", "aaaaaa", "aa"]
    );
}

#[test]
fn emoji_sequences_are_never_split_across_rows() {
    // 放不下的选择符、修饰符、连接符之后的字符与前面的字符一起折到下一段。
    assert_eq!(split("aaa❤\u{fe0f}b", 4), ["aaa", "❤\u{fe0f}b"]);
    assert_eq!(split("aa👍\u{1f3fd}b", 3), ["aa", "👍\u{1f3fd}b"]);
    assert_eq!(split("aaa👨\u{200d}👩b", 4), ["aaa", "👨\u{200d}👩b"]);
    assert_eq!(
        split("ab1\u{fe0f}\u{20e3}c", 3),
        ["ab", "1\u{fe0f}\u{20e3}c"]
    );
    assert_eq!(split("ab🇨🇳c", 3), ["ab", "🇨🇳c"]);
    // 序列宽于行宽时独占一段，其后正常断开。
    assert_eq!(
        split("👨\u{200d}👩\u{200d}👧ab", 1),
        ["👨\u{200d}👩\u{200d}👧", "a", "b"]
    );
    assert_eq!(
        split("👨\u{200d}👩\u{200d}👧", 2),
        ["👨\u{200d}👩\u{200d}👧"]
    );
    // 相邻的两个独立 emoji 之间可以断开。
    assert_eq!(split("aa😀😀", 4), ["aa😀", "😀"]);
    assert!(!can_break('❤', '\u{fe0f}') && !can_break('\u{200d}', '👩'));
}

#[test]
fn markdown_hanging_indent_matches_breaks_and_each_break() {
    for (text, width, expected_indent) in [
        ("- first item wraps cleanly across lines", 16, 2),
        ("  * nested bullet wraps cleanly", 16, 4),
        ("1. ordered list item wraps here", 16, 3),
        ("10) wide ordered marker wraps", 16, 4),
        ("- [x] completed task wraps here", 20, 6),
        ("> blockquote line wraps cleanly", 16, 2),
        ("> > nested quote wraps cleanly", 16, 4),
        ("- 中文列表项在折行时应当保持悬挂缩进", 16, 2),
        // 前缀超过行宽一半时回退到行首缩进（0）。
        ("- [x] narrow viewport", 10, 0),
        // 普通段落没有悬挂缩进。
        ("plain paragraph wraps with zero indent", 16, 0),
        // 仅有前缀没有正文时不应用悬挂缩进。
        ("- [x]          ", 10, 0),
    ] {
        let chars: Vec<char> = text.chars().collect();
        let b = breaks_markdown(&chars, width, 4);
        assert_eq!(b.indent, expected_indent, "breaks_markdown: {text:?}");
        let mut starts = Vec::new();
        let each_indent = each_break_markdown(text, width, 4, |col| starts.push(col));
        assert_eq!(each_indent, b.indent, "each_break indent: {text:?}");
        assert_eq!(starts, b.starts, "each_break starts: {text:?}");
    }
    // 普通代码模式不对 `- ` 启用悬挂缩进。
    let chars: Vec<char> = "- first item wraps cleanly across lines".chars().collect();
    assert_eq!(breaks(&chars, 16, 4).indent, 0);
}
