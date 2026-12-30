//! 与同一份原文、相同编辑位置下的完整解析比较。只在失败后定位首处差异。
//! 回放需要拿到偏差类别来缩短操作，其余用例直接断言。

use super::*;
use plinth_preview::markdown::Markdown;

pub(super) fn assert_parsed_matches_full(app: &App) -> Markdown {
    check_parsed(app, None).unwrap_or_else(|e| panic!("{}，{}", e.label, e.detail))
}

/// 光标可能已经移走，使用请求解析时送入的原文字节位置。
pub(super) fn assert_parsed_for_editing(app: &App, at: plinth_richtext::ByteOffset) -> Markdown {
    check_parsed(app, Some(at)).unwrap_or_else(|e| panic!("{}，{}", e.label, e.detail))
}

#[derive(Debug)]
pub(super) struct ParseMismatch {
    pub(super) label: &'static str,
    pub(super) detail: String,
}

fn first_diff<T: PartialEq>(a: &[T], b: &[T]) -> Option<usize> {
    a.iter()
        .zip(b)
        .position(|(a, b)| a != b)
        .or_else(|| (a.len() != b.len()).then_some(a.len().min(b.len())))
}

fn changed_slot<T: PartialEq + std::fmt::Debug>(
    label: &'static str,
    a: &[T],
    b: &[T],
) -> Option<ParseMismatch> {
    let i = first_diff(a, b)?;
    Some(ParseMismatch {
        label,
        detail: format!("索引 {i}，增量 {:?} → 全量 {:?}", a.get(i), b.get(i)),
    })
}

fn difference(parsed: &Markdown, full: &Markdown) -> Option<ParseMismatch> {
    // 全树相等仍是唯一的通过条件，包括所有私有索引。诊断不打印两棵完整的树。
    if parsed == full {
        return None;
    }
    if let Some(i) = first_diff(&parsed.blocks, &full.blocks) {
        return Some(ParseMismatch {
            label: "增量解析·块",
            detail: format!(
                "块 {i}，原文范围 {:?} → {:?}，总块数 {} → {}",
                parsed.ranges.get(i),
                full.ranges.get(i),
                parsed.blocks.len(),
                full.blocks.len()
            ),
        });
    }
    changed_slot("增量解析·范围", &parsed.ranges, &full.ranges)
        .or_else(|| changed_slot("增量解析·叶子", &parsed.leaves, &full.leaves))
        .or_else(|| changed_slot("增量解析·起始行", &parsed.lines, &full.lines))
        .or_else(|| changed_slot("增量解析·哈希", &parsed.hashes, &full.hashes))
        .or_else(|| {
            changed_slot(
                "增量解析·引用定义",
                &parsed.link_def_ranges,
                &full.link_def_ranges,
            )
        })
        .or_else(|| {
            let label = if parsed.render_index != full.render_index {
                "增量解析·渲染索引"
            } else if parsed.blank_rows != full.blank_rows {
                "增量解析·空行"
            } else if parsed.properties != full.properties {
                "增量解析·属性"
            } else {
                "增量解析·元数据"
            };
            Some(ParseMismatch {
                label,
                detail: format!(
                    "原文字节数 {} → {}，临时分块 {} → {}，引用定义 {} → {}，目录 {} → {}",
                    parsed.len,
                    full.len,
                    parsed.has_transient_blocks,
                    full.has_transient_blocks,
                    parsed.has_link_defs,
                    full.has_link_defs,
                    parsed.has_toc,
                    full.has_toc
                ),
            })
        })
}

pub(super) fn check_parsed(
    app: &App,
    at: Option<plinth_richtext::ByteOffset>,
) -> Result<Markdown, ParseMismatch> {
    assert!(
        app.preview
            .markdown
            .is_checked(app.editor.active().unwrap()),
        "尚未追平当前原文"
    );
    let text = doc_text(app);
    let parsed = app
        .preview
        .markdown
        .session
        .parsed
        .as_deref()
        .expect("live session parsed AST must exist");
    let options = app.markdown_parse_options();
    let full = match at {
        None => plinth_preview::markdown::parse_with_options(&text, options),
        Some(at) => {
            assert!(text.is_char_boundary(at.0));
            plinth_preview::markdown::parse_for_editing(&text, options, at.0)
        }
    };
    if let Some(mut error) = difference(parsed, &full) {
        error.detail.push_str(&format!("，编辑终点 {at:?}"));
        return Err(error);
    }
    Ok(full)
}

#[test]
fn parse_diagnostics_locate_the_first_difference_without_dumping_the_tree() {
    let full =
        plinth_preview::markdown::parse(&format!("前文\n\n# 标题\n\n{}", "内容".repeat(2000)));
    assert_eq!(full.blocks.len(), 3);
    assert!(difference(&full, &full).is_none());

    let mut stale = full.clone();
    stale.blocks.remove(1);
    let error = difference(&stale, &full).unwrap();
    assert_eq!(error.label, "增量解析·块");
    assert!(error.detail.contains("块 1"));
    assert!(!error.detail.contains("内容"));

    let mut stale = full.clone();
    stale.ranges.pop();
    let error = difference(&stale, &full).unwrap();
    assert_eq!(error.label, "增量解析·范围");
    assert!(error.detail.contains("索引 2"));

    let mut stale = full.clone();
    stale.leaves.clear();
    assert_eq!(difference(&stale, &full).unwrap().label, "增量解析·叶子");

    let mut stale = full.clone();
    stale.has_transient_blocks = !full.has_transient_blocks;
    assert_eq!(difference(&stale, &full).unwrap().label, "增量解析·元数据");
}
