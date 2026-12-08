//! Stage 4 覆盖矩阵测试：纯文本结构块与列表项扫描、原子拖拽重排、跨列表样式适配、
//! 子树保持、有序编号重编、多块删除与剪贴板提取（LF 与 CRLF）。

use plinth_markdown::{
    self as markdown,
    blocks::{
        BlockUnitKind, DropTarget, ListMarker, extract_units_markdown, normalize_ranges,
        plan_delete_units, plan_move_units, scan_units,
    },
};

fn apply(text: &str, range: std::ops::Range<usize>, rep: &str) -> String {
    let mut out = text.to_owned();
    out.replace_range(range, rep);
    out
}

#[test]
fn top_level_blocks_reorder_and_keep_frontmatter_and_fences() {
    let doc = "---\ntitle: Demo\n---\n\n# Heading\n\nParagraph text\n\n> [!TIP]\n> Advice\n\n```rust\nlet x = 1;\n```\n";
    let parsed = markdown::parse(doc);
    let units = scan_units(doc, &parsed);
    assert_eq!(units.len(), 4);
    assert!(
        units
            .iter()
            .all(|u| matches!(u.kind, BlockUnitKind::TopBlock))
    );

    // 把底部代码块移到标题之前：保留 YAML Frontmatter 与空行分隔。
    let target = DropTarget {
        insert_at: units[0].range.start,
        list_context: None,
    };
    let (range, rep, caret) =
        plan_move_units(doc, &parsed, &[units[3].range.clone()], &target, false).unwrap();
    let next = apply(doc, range, &rep);
    assert_eq!(
        next,
        "---\ntitle: Demo\n---\n\n```rust\nlet x = 1;\n```\n\n# Heading\n\nParagraph text\n\n> [!TIP]\n> Advice\n"
    );
    assert!(next[caret..].starts_with("```rust"));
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
fn triple_newline_collapse_keeps_move_offsets_exact_and_guards_heading_syntax() {
    let doc = "# First\n\nMiddle\n\n\nTarget line\n";
    let parsed = markdown::parse(doc);
    let units = scan_units(doc, &parsed);
    assert_eq!(units.len(), 3);

    // Move `Middle` below `Target line`: collapsing `\n\n\n` must NOT shift `adjust_offset`.
    let target = DropTarget {
        insert_at: units[2].range.end,
        list_context: None,
    };
    let (range, rep, _) =
        plan_move_units(doc, &parsed, &[units[1].range.clone()], &target, false).unwrap();
    let moved = apply(doc, range, &rep);
    assert_eq!(moved, "# First\n\nTarget line\n\nMiddle\n");

    // Defensive guard: TopBlock heading passed with `list_context: Some(...)` stays heading.
    let doc2 = "## Title\n\n- bullet\n";
    let parsed2 = markdown::parse(doc2);
    let units2 = scan_units(doc2, &parsed2);
    let target2 = DropTarget {
        insert_at: units2[1].range.end,
        list_context: Some((0, ListMarker::Bullet('-'))),
    };
    let (r2, rep2, _) =
        plan_move_units(doc2, &parsed2, &[units2[0].range.clone()], &target2, false).unwrap();
    let moved2 = apply(doc2, r2, &rep2);
    assert!(!moved2.contains("- ## Title"), "{moved2:?}");
}
