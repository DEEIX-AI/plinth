use super::*;

#[test]
fn m1_x_backspace_joins_two_paragraphs_across_one_line_only_when_mid_doc_not_blocked() {
    let doc = "上段\n\n下段";
    let rope = Rope::from_str(doc);
    let parsed = markdown::parse(doc);
    let at = doc.find("下段").unwrap();
    let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(at);
    let act = commands::plan_backspace(
        &rope,
        Some(&parsed),
        leaf.as_ref(),
        rope.byte_to_char(at),
        1,
        Some(1),
    )
    .unwrap();
    assert_eq!(apply_bs(doc, act), "上段下段");
}

#[test]
fn m_x_in_fence_tracks_backtick_and_tilde_depths_accurately() {
    let doc = "````\n```\ninside\n````\noutside\n";
    let rope = Rope::from_str(doc);
    assert!(plinth_richtext::in_fence(rope.lines_at(0).take(2)));
    assert!(plinth_richtext::in_fence(rope.lines_at(0).take(3)));
    assert!(!plinth_richtext::in_fence(rope.lines_at(0).take(4)));
}
