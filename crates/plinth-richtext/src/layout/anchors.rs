//! 文档内锚点解析与 `<details>` 祖先展开路径计算。
//!
//! 与排版阶段共用 [`ToggleOrder`]、[`plinth_typeset::details_id`] 与
//! [`plinth_typeset::toggle_id_for`]，保证计算出的折叠块标识与布局中的
//! `PreviewAction::ToggleDetails(id)` 完全一致。

use std::collections::HashMap;

use plinth_markdown::{Block, Inline, Markdown, slug};
use plinth_typeset::{SUMMARY_ANCHOR_PREFIX, details_id, toggle_id_for};

use super::types::ToggleOrder;

/// 在文档 AST 中解析出的锚点目标及到达该目标必须展开的 `<details>` 祖先链。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAnchor {
    /// 所在的顶层块序号（供标题折叠自动展开定位）。
    pub top_block: usize,
    /// 从外到内需要确保处于展开态的 `(toggle_id, default_open)`。
    pub ancestors: Vec<(u64, bool)>,
    /// 排版结果 `out.anchors` 中对应的精确键。
    pub anchor_key: String,
}

#[derive(Default)]
struct CollectedAnchors {
    explicit_id: Option<ResolvedAnchor>,
    heading: Option<ResolvedAnchor>,
    summary_matches: HashMap<String, Vec<ResolvedAnchor>>,
}

struct Walk<'a> {
    target: &'a str,
    target_slug: &'a str,
    top_block: usize,
    repeat: u32,
    toggles: HashMap<u64, u32>,
    ancestors: Vec<(u64, bool)>,
    heading_seen: HashMap<String, usize>,
    found: CollectedAnchors,
}

impl Walk<'_> {
    fn next_toggle_id(&mut self, block: &Block) -> u64 {
        let base = details_id(block);
        let n = self.toggles.entry(base).or_default();
        let id = toggle_id_for(base, self.repeat, *n);
        *n += 1;
        id
    }

    fn visit_blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.visit_block(block);
        }
    }

    fn check_inline_ids(&mut self, inline: &Inline) {
        if self.found.explicit_id.is_some() {
            return;
        }
        if let Some(id) = inline
            .ids
            .iter()
            .find(|id| id.eq_ignore_ascii_case(self.target))
        {
            self.found.explicit_id = Some(ResolvedAnchor {
                top_block: self.top_block,
                ancestors: self.ancestors.clone(),
                anchor_key: id.clone(),
            });
        }
    }

    fn visit_block(&mut self, block: &Block) {
        match block {
            Block::Paragraph(inline) => {
                self.check_inline_ids(inline);
            }
            Block::Heading(_, inline) => {
                self.check_inline_ids(inline);
                let s = slug(&inline.text);
                let n = self.heading_seen.entry(s.clone()).or_default();
                let key = if *n == 0 {
                    s.clone()
                } else {
                    format!("{s}-{n}")
                };
                *n += 1;
                if self.found.heading.is_none()
                    && (key == self.target
                        || (!self.target_slug.is_empty() && key == self.target_slug)
                        || inline.text.trim().to_lowercase() == self.target)
                {
                    // `out.anchors` stores the raw heading slug for lookup in the laid block.
                    self.found.heading = Some(ResolvedAnchor {
                        top_block: self.top_block,
                        ancestors: self.ancestors.clone(),
                        anchor_key: s,
                    });
                }
            }
            Block::Details {
                open,
                summary,
                blocks,
            } => {
                // Compute toggle id in the exact same pre-order as `typeset::Cx::layout_block`.
                let id = self.next_toggle_id(block);
                self.check_inline_ids(summary);
                let s = slug(&summary.text);
                if !s.is_empty() {
                    self.found
                        .summary_matches
                        .entry(s.clone())
                        .or_default()
                        .push(ResolvedAnchor {
                            top_block: self.top_block,
                            ancestors: self.ancestors.clone(),
                            anchor_key: format!("{SUMMARY_ANCHOR_PREFIX}{s}"),
                        });
                }
                self.ancestors.push((id, *open));
                self.visit_blocks(blocks);
                self.ancestors.pop();
            }
            Block::Quote(_, inner) | Block::Footnote(_, inner) => {
                self.visit_blocks(inner);
            }
            Block::List(_, items) => {
                for item in items {
                    self.visit_blocks(&item.blocks);
                }
            }
            Block::Code { lang, .. } if lang == "mermaid" => {
                // Mermaid blocks share the toggle counter inside `typeset`.
                let _ = self.next_toggle_id(block);
            }
            _ => {}
        }
    }
}

/// 按优先级解析文档内锚点（已百分号解码并转小写）：
/// 1. 显式 HTML `id`（含 `<details>`、`<summary>`、标题和折叠块内的锚点）；
/// 2. 任意层级的标题（含 `<details>` 内部与嵌套 `<details>`）；
/// 3. 仅当全篇 `<summary>` 文本 slug 唯一时回退匹配 `<summary>`。
pub fn resolve_markdown_anchor(parsed: &Markdown, raw_anchor: &str) -> Option<ResolvedAnchor> {
    let target = raw_anchor.to_lowercase();
    let target_slug = slug(&target);
    let mut order = ToggleOrder::default();
    let mut walk = Walk {
        target: &target,
        target_slug: &target_slug,
        top_block: 0,
        repeat: 0,
        toggles: HashMap::new(),
        ancestors: Vec::new(),
        heading_seen: HashMap::new(),
        found: CollectedAnchors::default(),
    };
    for (i, block) in parsed.blocks.iter().enumerate() {
        walk.top_block = i;
        walk.repeat = order.visit(parsed, i);
        walk.toggles.clear();
        walk.visit_block(block);
    }
    if let Some(hit) = walk.found.explicit_id {
        return Some(hit);
    }
    if let Some(hit) = walk.found.heading {
        return Some(hit);
    }
    if target_slug.is_empty() {
        return None;
    }
    let matches = walk.found.summary_matches.get(&target_slug)?;
    if matches.len() == 1 {
        Some(matches[0].clone())
    } else {
        None
    }
}
