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
