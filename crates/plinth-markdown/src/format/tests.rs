//! `format` 的测试：添加与移除标记、词内自动选词、部分选区拆分、嵌套 `***`、选区两端的空格与内部多余标记清理。

use super::*;

/// 对 `text` 中 `[` 与 `]` 之间的选区（只有 `|` 时为光标）切换 `mark`，返回同样标注的结果。
fn run(text: &str, mark: &str) -> String {
    let (line, selection) = match text.find('|') {
        Some(at) => (text.replace('|', ""), at..at),
        None => {
            let (a, b) = (text.find('[').unwrap(), text.find(']').unwrap() - 1);
            (text.replace(['[', ']'], ""), a..b)
        }
    };
    let t = toggle(&line, selection, mark);
    let mut out = format!(
        "{}{}{}",
        &line[..t.range.start],
        t.text,
        &line[t.range.end..]
    );
    if t.select.is_empty() {
        out.insert(t.select.start, '|');
    } else {
        out.insert(t.select.end, ']');
        out.insert(t.select.start, '[');
    }
    out
}

#[test]
fn selections_gain_and_lose_marks() {
    assert_eq!(run("甲[乙]丙", "**"), "甲**[乙]**丙");
    assert_eq!(run("甲**[乙]**丙", "**"), "甲[乙]丙");
    assert_eq!(run("甲[**乙**]丙", "**"), "甲[乙]丙");
    assert_eq!(run("a [code] b", "`"), "a `[code]` b");
    assert_eq!(run("a `[code]` b", "`"), "a [code] b");
    assert_eq!(run("[旧]", "~~"), "~~[旧]~~");
    // 选区两端的空格留在标记之外：`** 乙 **` 不构成粗体。
    assert_eq!(run("甲[ 乙 ]丙", "**"), "甲 **[乙]** 丙");
}

#[test]
fn italic_and_bold_marks_are_told_apart() {
    // 粗体中的文字切换斜体：再加一层 `*`，不拆掉粗体。
    assert_eq!(run("**[乙]**", "*"), "***[乙]***");
    assert_eq!(run("***[乙]***", "*"), "**[乙]**");
    assert_eq!(run("***[乙]***", "**"), "*[乙]*");
    assert_eq!(run("*[乙]*", "**"), "***[乙]***");
}

#[test]
fn a_caret_inserts_leaves_or_removes_a_pair() {
    assert_eq!(run("甲|乙", "**"), "甲**|**乙");
    assert_eq!(run("甲**|**乙", "**"), "甲|乙");
    assert_eq!(run("**粗|**后", "**"), "**粗**|后");
    assert_eq!(run("|", "`"), "`|`");
}

#[test]
fn collapsed_caret_inside_ascii_word_toggles_whole_word() {
    assert_eq!(run("say hel|lo world", "**"), "say **hel|lo** world");
    assert_eq!(run("say **hel|lo** world", "**"), "say hel|lo world");
    assert_eq!(run("let foo_|bar = 1", "`"), "let `foo_|bar` = 1");
    assert_eq!(run("**alpha be|ta**", "**"), "**alpha** be|ta");
    // 单词结尾不触发自动扩词。
    assert_eq!(run("hello| world", "**"), "hello**|** world");
}

#[test]
fn partial_span_selections_split_cleanly() {
    assert_eq!(run("**[alpha] beta**", "**"), "[alpha] **beta**");
    assert_eq!(run("**alpha [beta]**", "**"), "**alpha** [beta]");
    assert_eq!(run("**one [two] three**", "**"), "**one** [two] **three**");
    assert_eq!(run("==[left] right==", "=="), "[left] ==right==");
    assert_eq!(run("`[left] right`", "`"), "[left] `right`");
    // 嵌套 `***...***` 粗斜体部分拆分：仅移走对应层，其余保持粗斜体。
    assert_eq!(run("***a [b] c***", "*"), "***a*** **[b]** ***c***");
    assert_eq!(run("***a [b] c***", "**"), "***a*** *[b]* ***c***");
    // 多个相邻加粗词一起选中时直接外包而非误剥内部标记，并在整段合并时去重内部同级标记。
    assert_eq!(run("[a **b** c]", "**"), "**[a b c]**");
    assert_eq!(run("[**a** **b**]", "**"), "**[a b]**");
}

#[test]
fn cjk_punct_emphasis_toggles_and_splits() {
    assert_eq!(run("**[中文（括号）]**后续", "**"), "[中文（括号）]后续");
    assert_eq!(
        run("**中文[（括号）]**后续", "**"),
        "**中文**[（括号）]后续"
    );
}

#[test]
fn highlight_marks_toggle() {
    assert_eq!(run("甲[乙]丙", "=="), "甲==[乙]==丙");
    assert_eq!(run("甲==[乙]==丙", "=="), "甲[乙]丙");
    assert_eq!(run("甲[==乙==]丙", "=="), "甲[乙]丙");
    assert_eq!(run("甲|乙", "=="), "甲==|==乙");
    assert_eq!(run("甲==|==乙", "=="), "甲|乙");
}

#[test]
fn active_marks_are_the_ones_toggle_would_remove() {
    let line = "a **b** *c* ***d*** **one two** z";
    let at = |s: &str| line.find(s).unwrap()..line.find(s).unwrap() + s.len();
    assert!(active(line, at("b"), "**"));
    assert!(!active(line, at("b"), "*"));
    assert!(active(line, at("c"), "*"));
    assert!(active(line, at("d"), "**") && active(line, at("d"), "*"));
    assert!(active(line, at("**b**"), "**"));
    assert!(active(line, at("one"), "**"));
    assert!(active(line, at("two"), "**"));
    assert!(!active(line, at("z"), "**"));
}

#[test]
fn inline_math_underline_and_clear_inline_work() {
    assert_eq!(run("值 [x+1] 后", "$"), "值 $[x+1]$ 后");
    assert_eq!(run("值 $[x+1]$ 后", "$"), "值 [x+1] 后");
    assert_eq!(run("值|后", "$"), "值$|$后");
    assert_eq!(run("值$|$后", "$"), "值|后");
    // `$$` 不被当成单个 `$` 误拆。
    assert_eq!(run("$$x|$$", "$"), "$$x$|$$$");

    let run_pair = |text: &str| -> String {
        let (line, selection) = match text.find('|') {
            Some(at) => (text.replace('|', ""), at..at),
            None => {
                let (a, b) = (text.find('[').unwrap(), text.find(']').unwrap() - 1);
                (text.replace(['[', ']'], ""), a..b)
            }
        };
        let t = toggle_pair(&line, selection, "<u>", "</u>");
        let mut out = format!(
            "{}{}{}",
            &line[..t.range.start],
            t.text,
            &line[t.range.end..]
        );
        if t.select.is_empty() {
            out.insert(t.select.start, '|');
        } else {
            out.insert(t.select.end, ']');
            out.insert(t.select.start, '[');
        }
        out
    };
    assert_eq!(run_pair("a [b] c"), "a <u>[b]</u> c");
    assert_eq!(run_pair("a <u>[b]</u> c"), "a [b] c");
    assert_eq!(run_pair("<u>[one] two</u>"), "[one] <u>two</u>");
    assert_eq!(run_pair("hel|lo"), "<u>hel|lo</u>");
    assert_eq!(run_pair("甲|乙"), "甲<u>|</u>乙");
    assert_eq!(run_pair("甲<u>|</u>乙"), "甲|乙");

    assert_eq!(
        clear_inline("**bold** *it* ~~del~~ ==hl== `code` <u>under</u>"),
        "bold it del hl code under"
    );
}
