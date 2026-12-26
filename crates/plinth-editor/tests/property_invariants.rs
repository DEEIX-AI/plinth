//! 针对 `plinth-editor` 随机编辑序列的撤销/重做往返与行尾一致性属性测试。

use plinth_core::{LineEnding, Selection};
use plinth_editor::{Command, Document, DocumentId};
use proptest::prelude::*;
use proptest::test_runner::Config as ProptestConfig;

fn prop_config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(64);
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

#[derive(Debug, Clone)]
enum Step {
    Move(usize),
    Insert(&'static str),
    Newline,
    Backspace { word: bool },
    Delete { word: bool },
}

fn step_strategy() -> impl Strategy<Value = Step> {
    prop_oneof![
        any::<usize>().prop_map(Step::Move),
        prop_oneof![
            Just("a"),
            Just("hi "),
            Just("中"),
            Just("你好"),
            Just("🚀"),
            Just("x文🎉"),
        ]
        .prop_map(Step::Insert),
        Just(Step::Newline),
        any::<bool>().prop_map(|word| Step::Backspace { word }),
        any::<bool>().prop_map(|word| Step::Delete { word }),
    ]
}

fn doc_text(doc: &Document) -> String {
    doc.text_range(0, usize::MAX).unwrap()
}

fn doc_len_chars(doc: &Document) -> usize {
    doc.text().rope().map_or(0, ropey::Rope::len_chars)
}

fn valid_caret_positions(doc: &Document) -> Vec<usize> {
    let text = doc_text(doc);
    let chars: Vec<char> = text.chars().collect();
    let mut positions = Vec::with_capacity(chars.len() + 1);
    positions.push(0);
    for i in 1..chars.len() {
        if !(chars[i - 1] == '\r' && chars[i] == '\n') {
            positions.push(i);
        }
    }
    if !chars.is_empty() {
        positions.push(chars.len());
    }
    positions
}

fn assert_line_ending_consistent(text: &str, ending: LineEnding) {
    let bytes = text.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match ending {
            LineEnding::Lf => {
                assert_ne!(b, b'\r', "unexpected CR in LF document: {text:?}");
            }
            LineEnding::CrLf => {
                if b == b'\n' {
                    assert!(
                        i > 0 && bytes[i - 1] == b'\r',
                        "bare LF in CRLF document: {text:?}"
                    );
                }
                if b == b'\r' {
                    assert!(
                        i + 1 < bytes.len() && bytes[i + 1] == b'\n',
                        "bare CR in CRLF document: {text:?}"
                    );
                }
            }
            LineEnding::Cr => {
                assert_ne!(b, b'\n', "unexpected LF in CR document: {text:?}");
            }
        }
    }
}

proptest! {
    #![proptest_config(prop_config())]

    #[test]
    fn random_edits_undo_and_redo_round_trip_preserving_line_endings(
        lines in proptest::collection::vec(
            prop_oneof![
                Just("hello world"),
                Just("中文段落"),
                Just("mix🚀文本"),
                Just(""),
            ],
            1..=5,
        ),
        crlf in any::<bool>(),
        steps in proptest::collection::vec(step_strategy(), 1..=10),
    ) {
        let nl = if crlf { "\r\n" } else { "\n" };
        let expected_eol = if crlf { LineEnding::CrLf } else { LineEnding::Lf };
        let initial = format!("{}{nl}", lines.join(nl));

        let mut doc = Document::from_text(DocumentId(1), &initial);
        doc.set_language("note.md");
        doc.line_ending = expected_eol;
        doc.selection = Selection::point(0);
        prop_assert_eq!(doc.line_ending, expected_eol);

        for step in steps {
            match step {
                Step::Move(pos) => {
                    let positions = valid_caret_positions(&doc);
                    doc.selection = Selection::point(positions[pos % positions.len()]);
                }
                Step::Insert(s) => {
                    doc.execute(Command::Insert(s.to_owned()), 10, 4);
                }
                Step::Newline => {
                    doc.execute(Command::Newline, 10, 4);
                }
                Step::Backspace { word } => {
                    doc.execute(Command::Backspace { word }, 10, 4);
                }
                Step::Delete { word } => {
                    doc.execute(Command::Delete { word }, 10, 4);
                }
            }
            let len = doc_len_chars(&doc);
            prop_assert!(doc.selection.head <= len, "head {} > len {}", doc.selection.head, len);
            prop_assert!(doc.selection.anchor <= len, "anchor {} > len {}", doc.selection.anchor, len);
            let cur = doc_text(&doc);
            assert_line_ending_consistent(&cur, expected_eol);
        }

        let after_edits = doc_text(&doc);

        for _ in 0..64 {
            let before = doc_text(&doc);
            doc.execute(Command::Undo, 10, 4);
            if doc_text(&doc) == before && before == initial {
                break;
            }
        }
        prop_assert_eq!(doc_text(&doc), initial);

        for _ in 0..64 {
            let before = doc_text(&doc);
            doc.execute(Command::Redo, 10, 4);
            if doc_text(&doc) == before && before == after_edits {
                break;
            }
        }
        prop_assert_eq!(doc_text(&doc), after_edits);
    }
}
