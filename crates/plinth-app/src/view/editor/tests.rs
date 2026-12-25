//! 编辑区绘制的测试：折行后选区跨段的绘制范围，以及光标下的词与选区的全部出现位置。

use super::*;

/// 返回断成多段的一行中，列 `from..to` 落在哪几段的哪几格，每项为（段号，起点格，终点格）。
fn spans_of(line: &str, width: usize, (from, to): (usize, usize)) -> Vec<(usize, usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let breaks = plinth_core::wrap::breaks(&chars, width, 4);
    let mut out = Vec::new();
    wrapped_spans(&chars, &breaks, (from, to), 4, |part, a, b| {
        out.push((part, a, b))
    });
    out
}

#[test]
fn wrapped_spans_end_where_each_row_ends() {
    // 分为「hello world 」和「again」两段：跨过分界的那一块绘制到第一段的末尾，而不是回到
    // 下一段的开头。
    let line = "hello world again";
    assert_eq!(spans_of(line, 11, (6, 14)), [(0, 6, 12), (1, 0, 2)]);
    // 正好在分界处结束：只有第一段的那一块，第二段开头不会多出一块。
    assert_eq!(spans_of(line, 11, (6, 12)), [(0, 6, 12)]);
    // 零宽的范围位于分界处：绘制在下一段的开头，与光标的位置一致。
    assert_eq!(spans_of(line, 11, (12, 12)), [(1, 0, 0)]);
    // 终点超过行尾时，绘制到行尾为止。
    assert_eq!(spans_of(line, 11, (13, 100)), [(1, 1, 5)]);

    // 中日韩文字每个字符占两格；后续各段与第一段缩进相同。
    assert_eq!(
        spans_of("中文中文中文", 5, (1, 5)),
        [(0, 2, 4), (1, 0, 4), (2, 0, 2)]
    );
    let line = "    let value = compute(alpha, beta);";
    let chars: Vec<char> = line.chars().collect();
    let breaks = plinth_core::wrap::breaks(&chars, 20, 4);
    assert!(breaks.rows() >= 2 && breaks.indent == 4);
    let whole = spans_of(line, 20, (0, chars.len()));
    assert_eq!(whole.len(), breaks.rows());
    for (part, a, b) in whole {
        let range = breaks.range(part, chars.len());
        assert_eq!(a, breaks.indent_of(part));
        assert_eq!(b, a + range.len(), "第 {part} 段");
    }
}

#[test]
fn ligature_runs_respect_syntax_tokens_and_dim_boundaries() {
    use super::glyphs::{is_ligature_punct, ligature_run_end};
    use plinth_syntax::{Token, TokenKind};

    assert!(is_ligature_punct('='));
    assert!(is_ligature_punct('>'));
    assert!(!is_ligature_punct('a'));
    assert!(!is_ligature_punct(' '));

    let chars: Vec<char> = "a !== b ==> c".chars().collect();
    let tokens = [
        Token {
            start: 0,
            end: 1,
            kind: TokenKind::Text,
        },
        Token {
            start: 2,
            end: 4,
            kind: TokenKind::Keyword,
        },
        Token {
            start: 4,
            end: 5,
            kind: TokenKind::Text,
        },
        Token {
            start: 8,
            end: 11,
            kind: TokenKind::Text,
        },
    ];
    // Split across differing syntax tokens (`!=` Keyword vs `=` Operator).
    assert_eq!(
        ligature_run_end(&chars, chars.len(), 2, &tokens, 1, &[], 1.0),
        4
    );
    // Keep contiguous operator run together when token and dim factor match.
    assert_eq!(
        ligature_run_end(&chars, chars.len(), 8, &tokens, 3, &[], 1.0),
        11
    );
    // Split across differing focus-dim factors inside one token.
    let dimmed = [(9, 11, 0.35)];
    assert_eq!(
        ligature_run_end(&chars, chars.len(), 8, &tokens, 3, &dimmed, 1.0),
        9
    );
}
