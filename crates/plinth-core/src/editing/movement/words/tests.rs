use ropey::Rope;

use super::*;

#[test]
fn words() {
    let text = Rope::from_str("let foo_bar = baz(1);");
    assert_eq!(next_word(&text, 0), 4);
    assert_eq!(next_word(&text, 4), 12);
    assert_eq!(next_word(&text, 12), 14);
    assert_eq!(prev_word(&text, 12), 4);
    assert_eq!(prev_word(&text, 4), 0);
    assert_eq!(prev_word(&text, 17), 14);
    assert_eq!(word_at(&text, 6), (4, 11));
    assert_eq!(word_at(&text, 11), (4, 11));
    assert_eq!(word_at(&text, 21), (19, 21));
}

#[test]
fn mixed_script_word_movement_stops_at_the_same_edges_as_double_click() {
    for (left, word, right) in [
        ("我在用", "Plinth", "写作"),
        ("編輯", "foo_bar2", "檔案"),
        ("日本語", "Rust", "です"),
        ("한글", "API", "문서"),
        ("A", "中文", "B"),
    ] {
        let line = Rope::from_str(&format!("{left}{word}{right}"));
        let start = left.chars().count();
        let end = start + word.chars().count();
        assert_eq!(word_at(&line, start), (start, end));
        assert_eq!(next_word(&line, start), end);
        assert_eq!(prev_word(&line, end), start);
    }
}

#[test]
fn word_operations_keep_combining_marks_and_emoji_intact() {
    let text = Rope::from_str("ae\u{301}b 👩\u{200d}💻 next");
    assert_eq!(word_at(&text, 2), (0, 4));
    assert_eq!(word_at(&text, 7), (5, 8));
    assert_eq!(next_word(&text, 0), 5);
    assert_eq!(prev_word(&text, 5), 0);
    assert_eq!(next_word(&text, 5), 9);
    assert_eq!(prev_word(&text, 9), 5);
    assert_eq!(next_word(&text, 7), 9);
    assert_eq!(prev_word(&text, 7), 5);
}
