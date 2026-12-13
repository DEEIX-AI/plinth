//! 模态编辑层所需接口的测试：按位置给出的修改与撤销分组、新开的行、行注释、折叠与显示行。

use plinth_core::{Change, Lines, Selection};

use crate::{Command, Document, DocumentId};

fn doc(text: &str) -> Document {
    Document::from_text(DocumentId(1), text)
}

fn text(doc: &Document) -> String {
    doc.text_range(0, doc.text().end_pos()).unwrap()
}

fn insertion(start: usize, inserted: &str) -> Change {
    Change {
        start,
        removed: String::new(),
        inserted: inserted.to_owned(),
    }
}

#[test]
fn changes_apply_with_the_given_carets_and_group_into_one_unit() {
    let mut d = doc("one two\n");
    d.selection = Selection::point(4);
    d.begin_undo_group();
    let removal = Change {
        start: 4,
        removed: "two".to_owned(),
        inserted: String::new(),
    };
    assert!(d.apply_changes(vec![removal], 4, 4));
    // 分组期间经编辑命令输入的文字属于同一个撤销单元。
    d.execute(Command::Insert("x".into()), 10, 4);
    d.execute(Command::Newline, 10, 4);
    d.end_undo_group();
    assert_eq!(text(&d), "one x\n\n");

    d.execute(Command::Undo, 10, 4);
    assert_eq!(
        (text(&d).as_str(), d.selection),
        ("one two\n", Selection::point(4))
    );
    // 重做之前可以取得该单元执行之前光标所在的位置。
    assert_eq!(d.redo_origin(), Some(4));
    d.execute(Command::Redo, 10, 4);
    assert_eq!((text(&d).as_str(), d.redo_origin()), ("one x\n\n", None));

    // 修改之后的光标与撤销之后的光标各按给定的位置。
    assert!(d.apply_changes(vec![insertion(0, "ab")], 3, 1));
    assert_eq!(d.selection, Selection::point(1));
    d.execute(Command::Undo, 10, 4);
    assert_eq!(d.selection, Selection::point(3));
}

#[test]
fn marks_move_with_edits_and_go_away_with_their_line() {
    let mut d = doc("one\ntwo\nthree\n");
    d.set_modal_mark('a', 5);
    d.set_modal_mark('b', 9);
    d.record_modal_change(5);
    // 标记之前的插入使标记后移；同一行上的再次修改只更新修改列表的末项。
    assert!(d.apply_changes(vec![insertion(0, "x\n")], 0, 0));
    assert_eq!((d.modal_mark('a'), d.modal_mark('b')), (Some(7), Some(11)));
    assert_eq!(d.modal_changes(), [7]);
    d.record_modal_change(8);
    assert_eq!(d.modal_changes(), [8]);
    d.record_modal_change(0);
    assert_eq!(d.modal_changes(), [8, 0]);

    // 整行被删除时该行上的标记一并删除，其余标记前移；撤销不恢复被删除的标记。
    let removal = Change {
        start: 6,
        removed: "two\n".to_owned(),
        inserted: String::new(),
    };
    assert!(d.apply_changes(vec![removal], 6, 6));
    assert_eq!((d.modal_mark('a'), d.modal_mark('b')), (None, Some(7)));
    d.execute(Command::Undo, 10, 4);
    assert_eq!((d.modal_mark('a'), d.modal_mark('b')), (None, Some(11)));

    // 行内的删除把其中的标记移到删除处。
    d.set_modal_mark('c', 3);
    let removal = Change {
        start: 2,
        removed: "one".to_owned(),
        inserted: String::new(),
    };
    assert!(d.apply_changes(vec![removal], 2, 2));
    assert_eq!(d.modal_mark('c'), Some(2));
    assert_eq!(d.modal_mark('z'), None);
}

#[test]
fn multiline_modal_pattern_maps_crlf_character_offsets_accurately() {
    use plinth_core::Lines;

    let d = Document::from_text(DocumentId(1), "foo\r\nbar\r\nbaz");
    let pattern = crate::ModalPattern::new(r"foo\nbar", false).unwrap();
    let matches = pattern.in_line(d.text(), 0);
    assert_eq!(matches, vec![(0, 8)]);
    assert_eq!(d.text().substring(0, 8), "foo\r\nbar");

    let capture_pattern = crate::ModalPattern::new(r"(foo)\n(bar)", false).unwrap();
    let groups = capture_pattern.groups_at(d.text(), 0).unwrap();
    assert_eq!(groups[0], Some((0, 8)));
    assert_eq!(groups[1], Some((0, 3)));
    assert_eq!(groups[2], Some((5, 8)));
}
