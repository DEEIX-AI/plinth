//! Stage 4 覆盖矩阵测试：纯文本结构块与列表项扫描、原子拖拽重排、跨列表样式适配、
//! 子树保持、有序编号重编、多块删除与剪贴板提取（LF 与 CRLF）。

use plinth_markdown::{
    self as markdown,
    blocks::{
        DropTarget, ListMarker, extract_units_markdown, normalize_ranges, plan_delete_units,
        plan_move_units, scan_units,
    },
};

fn apply(text: &str, range: std::ops::Range<usize>, rep: &str) -> String {
    let mut out = text.to_owned();
    out.replace_range(range, rep);
    out
}

#[test]
fn list_item_with_nested_child_adapts_marker_and_renumbers_ordered() {
    let doc = "- first\n  - nested\n- second\n\n1. alpha\n2. beta\n";
    let parsed = markdown::parse(doc);
    let units = scan_units(doc, &parsed);
    assert_eq!(units[0].list_depth, 0);
    assert_eq!(units[1].list_depth, 1);

    // 将含嵌套子项的 `- first` 拖到有序列表第一项上方：自动适配为 `1.` 且有序列表整体重排为 1..3。
    let target = DropTarget {
        insert_at: units[3].range.start,
        list_context: Some((0, ListMarker::Ordered('.'))),
    };
    let (range, rep, _) =
        plan_move_units(doc, &parsed, &[units[0].range.clone()], &target, false).unwrap();
    let next = apply(doc, range, &rep);
    assert_eq!(
        next,
        "- second\n\n1. first\n   - nested\n2. alpha\n3. beta\n"
    );
    let reparsed = markdown::parse(&next);
    let nested = scan_units(&next, &reparsed)
        .into_iter()
        .find(|unit| next[unit.range.clone()].contains("- nested") && unit.list_depth == 1);
    assert!(nested.is_some(), "目标有序项必须包含原子项");
}

#[test]
fn task_preserves_check_across_list_markers_and_child_promotes_to_top() {
    let doc = "- parent\n  - [x] finished child\n\n* bullet\n";
    let parsed = markdown::parse(doc);
    let units = scan_units(doc, &parsed);

    // 1. 仅拖走子任务项到 `* bullet` 下方：去掉缩进并保持 `[x]`，前缀适配为 `*`。
    let target = DropTarget {
        insert_at: units[2].range.end,
        list_context: Some((0, ListMarker::Bullet('*'))),
    };
    let (range, rep, _) =
        plan_move_units(doc, &parsed, &[units[1].range.clone()], &target, false).unwrap();
    let moved = apply(doc, range, &rep);
    assert_eq!(moved, "- parent\n\n* bullet\n* [x] finished child\n");

    // 2. 从规范化选区（同时含父项与子项）中去重并提取 Markdown，多块删除保持 CRLF。
    let crlf_doc = "First\r\n\r\nSecond\r\n\r\nThird\r\n";
    let crlf_parsed = markdown::parse(crlf_doc);
    let crlf_units = scan_units(crlf_doc, &crlf_parsed);
    let norm = normalize_ranges(&[units[0].range.clone(), units[1].range.clone()]);
    assert_eq!(norm, vec![units[0].range.clone()]);
    assert_eq!(
        extract_units_markdown(
            crlf_doc,
            &[crlf_units[0].range.clone(), crlf_units[1].range.clone()]
        ),
        "First\r\n\r\nSecond"
    );
    let (dr, drep, _) = plan_delete_units(
        crlf_doc,
        &crlf_parsed,
        &[crlf_units[0].range.clone(), crlf_units[1].range.clone()],
        true,
    )
    .unwrap();
    assert_eq!(apply(crlf_doc, dr, &drep), "Third\r\n");
}

#[test]
fn move_then_delete_across_ten_keeps_the_task_nested() {
    let mut doc = (1..9).map(|n| format!("{n}. item\n")).collect::<String>();
    doc.push_str("9. parent\n   - [x] child\n10. last\n");
    let parsed = markdown::parse(&doc);
    let units = scan_units(&doc, &parsed);
    let target = DropTarget {
        insert_at: units[8].range.start,
        list_context: Some((0, ListMarker::Ordered('.'))),
    };
    let (range, rep, _) =
        plan_move_units(&doc, &parsed, &[units[10].range.clone()], &target, false).unwrap();
    let next = apply(&doc, range, &rep);
    assert!(
        next.ends_with("9. last\n10. parent\n    - [x] child\n"),
        "{next:?}"
    );
    let parsed = markdown::parse(&next);
    let units = scan_units(&next, &parsed);
    assert_eq!(units[10].list_depth, 1);
    let (range, rep, _) =
        plan_delete_units(&next, &parsed, &[units[8].range.clone()], false).unwrap();
    let last = apply(&next, range, &rep);
    assert!(last.ends_with("9. parent\n   - [x] child\n"), "{last:?}");
}
