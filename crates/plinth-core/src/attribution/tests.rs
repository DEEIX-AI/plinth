//! [`AttributionMap`] 与归属重映射逻辑的单元测试。

use super::*;

fn ai(agent: &str, model: &str) -> Contributor {
    Contributor {
        kind: ContributorKind::Ai,
        agent: Some(agent.to_owned()),
        model: Some(model.to_owned()),
        vendor: None,
    }
}

#[test]
fn apply_change_splits_ai_span_on_manual_typing_and_shrinks_on_delete() {
    let text = "Hello AI world.";
    let mut map = AttributionMap::default();
    map.mark_range(6..14, ai("cursor", "gpt-5"), None, None, Some(text));

    // 在 "AI world" 中间手动插入 "human "（位置 9）。
    let change = Change {
        start: 9,
        removed: String::new(),
        inserted: "human ".to_owned(),
    };
    let after = "Hello AI human world.";
    map.apply_change(&change, Some(after));

    assert_eq!(map.spans().len(), 2);
    assert_eq!(
        slice_chars(after, map.spans()[0].start..map.spans()[0].end),
        "AI "
    );
    assert_eq!(
        slice_chars(after, map.spans()[1].start..map.spans()[1].end),
        "world"
    );

    // 在第二个 AI 区间内删掉 "or"，相邻同源片段自动合并收敛。
    let del = Change {
        start: 16,
        removed: "or".to_owned(),
        inserted: String::new(),
    };
    let after_del = "Hello AI human wld.";
    map.apply_change(&del, Some(after_del));
    assert_eq!(
        slice_chars(after_del, map.spans()[1].start..map.spans()[1].end),
        "wld"
    );
}

#[test]
fn remap_from_baseline_and_quotes_track_external_edits() {
    let old_text = "# 标题\n\n第一段人类文本。\n\nAI 生成的核心结论段落。\n\n结尾。\n";
    let ai_start = old_text.chars().count() - "AI 生成的核心结论段落。\n\n结尾。\n".chars().count();
    let ai_end = ai_start + "AI 生成的核心结论段落。".chars().count();

    let mut map = AttributionMap::default();
    map.mark_range(
        ai_start..ai_end,
        ai("codex", "gpt-5"),
        None,
        None,
        Some(old_text),
    );

    let new_text =
        "# 标题\n\n新增的前言段落。\n\n第一段人类文本。\n\nAI 生成的核心结论段落。\n\n结尾。\n";
    let mut by_diff = map.clone();
    by_diff.remap_from_baseline(old_text, new_text);
    assert_eq!(by_diff.spans().len(), 1);
    assert_eq!(
        slice_chars(new_text, by_diff.spans()[0].start..by_diff.spans()[0].end),
        "AI 生成的核心结论段落。"
    );

    // 没有基线文件时，仅凭 TextQuote 锚点也能重定位到最新偏移。
    let mut by_quote = map;
    by_quote.remap_with_quotes(new_text);
    assert_eq!(by_quote.spans().len(), 1);
    assert_eq!(
        slice_chars(new_text, by_quote.spans()[0].start..by_quote.spans()[0].end),
        "AI 生成的核心结论段落。"
    );
}
