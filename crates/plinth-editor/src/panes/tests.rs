//! `panes` 的测试：拆分、切换和合并窗格，各窗格的标签与视图状态，以及视图状态随修改移动。

use super::*;
use crate::{Command, Document, Editor};
use plinth_core::Selection;

/// 前台窗格开着三个未命名文档，内容各是十行。
fn editor() -> Editor {
    let mut editor = Editor::default();
    for _ in 0..3 {
        let index = editor.new_untitled();
        let text = (0..10).map(|i| format!("line {i}\n")).collect::<String>();
        editor.documents[index].execute(Command::Insert(text), 10, 4);
    }
    editor
}

fn ids(editor: &Editor) -> Vec<u64> {
    editor.tabs().iter().map(|d| d.id.0).collect()
}

fn caret(doc: &Document) -> usize {
    doc.selection.head
}

#[test]
fn splitting_opens_the_current_tab_in_a_new_pane_with_its_own_view() {
    let mut editor = editor();
    editor.active = Some(1);
    editor.documents[1].selection = Selection::point(12);
    editor.documents[1].scroll_line = 2.0;
    let first = editor.panes.focused;

    let second = editor.split(Axis::Row).unwrap();
    assert_eq!(editor.panes.focused, second);
    assert_eq!(ids(&editor), [2]);
    assert_eq!(editor.panes.tree.panes(), [first, second]);
    // 新窗格从同一处开始，之后各走各的。
    assert_eq!(caret(editor.active().unwrap()), 12);
    editor.documents[0].selection = Selection::point(30);

    assert!(editor.focus_pane(first));
    assert_eq!(ids(&editor), [1, 2, 3]);
    assert_eq!(editor.active().unwrap().id.0, 2);
    assert_eq!(caret(editor.active().unwrap()), 12);
    assert_eq!(editor.active().unwrap().scroll_line, 2.0);

    editor.focus_pane(second);
    assert_eq!(caret(editor.active().unwrap()), 30);
    // 所有文档都还在，只在其他窗格里的排在后面。
    assert_eq!(editor.documents.len(), 3);
    assert_eq!(editor.tab_count(), 1);
}

#[test]
fn tabs_open_in_the_focused_pane_and_closing_keeps_documents_shown_elsewhere() {
    let mut editor = editor();
    editor.active = Some(0);
    let first = editor.panes.focused;
    let second = editor.split(Axis::Row).unwrap();

    // 新建的文档只进前台窗格。
    editor.new_untitled();
    assert_eq!(ids(&editor), [1, 4]);
    editor.focus_pane(first);
    assert_eq!(ids(&editor), [1, 2, 3]);

    // 关掉另一个窗格里也开着的文档：只去掉这里的标签，文档还在。
    assert!(editor.close(0).is_none());
    assert_eq!(ids(&editor), [2, 3]);
    assert!(editor.document(crate::DocumentId(1)).is_some());
    // 只在这里开着的文档真正关掉。
    assert!(editor.close(0).is_some());

    // 打开只在另一个窗格里的文档：成为这里的一个标签。
    let index = editor.index_of(crate::DocumentId(4)).unwrap();
    assert_eq!(editor.bring(index), 1);
    assert_eq!(ids(&editor), [3, 4]);
    assert_eq!(
        editor.pane_tabs(second).0,
        [crate::DocumentId(1), crate::DocumentId(4)]
    );
}

#[test]
fn restoring_drops_closed_documents_and_empty_panes() {
    let mut editor = editor();
    let tree = Node::Split {
        axis: Axis::Row,
        share: 0.3,
        first: Box::new(Node::Pane(PaneId(4))),
        second: Box::new(Node::Split {
            axis: Axis::Column,
            share: 0.5,
            first: Box::new(Node::Pane(PaneId(5))),
            second: Box::new(Node::Pane(PaneId(6))),
        }),
    };
    let tabs = |id, tabs: &[u64], active| PaneTabs {
        id: PaneId(id),
        tabs: tabs.iter().map(|&t| crate::DocumentId(t)).collect(),
        active: Some(crate::DocumentId(active)),
    };
    let panes = vec![tabs(4, &[1, 2], 2), tabs(5, &[9], 9), tabs(6, &[3], 3)];
    editor.restore_panes(tree, panes);
    assert_eq!(editor.panes.focused, PaneId(4));
    assert_eq!(ids(&editor), [1, 2]);
    assert_eq!(editor.active().unwrap().id.0, 2);
    assert_eq!(editor.panes.tree.panes(), [PaneId(4), PaneId(6)]);
    assert_eq!(editor.panes.allocate(), PaneId(7));
}
