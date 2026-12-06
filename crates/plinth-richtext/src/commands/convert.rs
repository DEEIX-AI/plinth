//! 左侧手柄的原地块转换。

use plinth_preview::markdown::{
    Block,
    blocks::{BlockUnit, BlockUnitKind},
};
use ropey::Rope;

use super::{EditPlan, diff_replace_plan};

/// 块类型转换的菜单目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockConversion {
    /// 普通段落。
    Paragraph,
    /// 标题级别，从一至六。
    Heading(u8),
    /// 无序列表。
    Bullet,
    /// 有序列表。
    Ordered,
    /// 任务列表。
    Task,
    /// 引用块。
    Quote,
    /// 提示块。
    Callout,
}

impl BlockConversion {
    /// 可转换的类型，按菜单顺序排列。
    pub const ALL: [Self; 12] = [
        Self::Paragraph,
        Self::Heading(1),
        Self::Heading(2),
        Self::Heading(3),
        Self::Heading(4),
        Self::Heading(5),
        Self::Heading(6),
        Self::Bullet,
        Self::Ordered,
        Self::Task,
        Self::Quote,
        Self::Callout,
    ];
}

/// 为受支持的单个块或列表项生成最小原文替换，同类型转换为空操作。
pub fn plan_block_convert(
    rope: &Rope,
    unit: &BlockUnit,
    block: &Block,
    target: BlockConversion,
    crlf: bool,
) -> Option<EditPlan> {
    use BlockConversion::*;
    use plinth_preview::markdown::blocks::ListMarker;
    let raw = rope.get_byte_slice(unit.range.clone())?.to_string();
    let mut lines = raw.lines().map(str::to_owned).collect::<Vec<_>>();
    let first = raw.lines().next()?;
    let indented = first.trim_start_matches([' ', '\t']);
    let padding = &first[..first.len() - indented.len()];
    let is_list_unit = matches!(unit.kind, BlockUnitKind::ListItem { .. });
    let (current, content, mut pad, old_marker_col) = match unit.kind {
        BlockUnitKind::ListItem { marker, .. } => {
            let (kind, skip) = match marker {
                ListMarker::Bullet(_) => (Bullet, 1),
                ListMarker::Ordered(_) => (Ordered, indented.find(['.', ')'])? + 1),
                ListMarker::Task { .. } => (Task, 1),
            };
            let rest_after_marker = &indented[skip..];
            let marker_ws =
                rest_after_marker.len() - rest_after_marker.trim_start_matches([' ', '\t']).len();
            let rest = &rest_after_marker[marker_ws..];
            let rest = if kind == Task {
                rest.get(3..)?.trim_start_matches([' ', '\t'])
            } else {
                rest
            };
            (
                kind,
                rest.to_owned(),
                padding.to_owned(),
                skip + marker_ws.max(1),
            )
        }
        BlockUnitKind::TopBlock => match block {
            Block::Paragraph(_) => (Paragraph, indented.to_owned(), padding.to_owned(), 0),
            Block::Heading(level, _) => {
                let hashes = indented.bytes().take_while(|&b| b == b'#').count();
                let text = if hashes > 0 {
                    indented[hashes..].trim_start().trim_end()
                } else {
                    indented
                };
                (Heading(*level), text.to_owned(), padding.to_owned(), 0)
            }
            Block::Quote(alert, _) => (
                if alert.is_some() { Callout } else { Quote },
                String::new(),
                String::new(),
                0,
            ),
            _ => return None,
        },
    };
    if current == target {
        return None;
    }
    if matches!(current, Quote | Callout) {
        for line in &mut lines {
            let text = line.trim_start_matches([' ', '\t']);
            if let Some(text) = text.strip_prefix('>') {
                *line = text.strip_prefix(' ').unwrap_or(text).to_owned();
            }
        }
        if current == Callout {
            let end = lines[0].find(']')?;
            let rest = lines[0][end + 1..].trim_start().to_owned();
            if rest.is_empty() {
                lines.remove(0);
            } else {
                lines[0] = rest;
            }
        }
    } else {
        if matches!(current, Heading(_)) {
            if lines.len() > 1
                && lines.last().is_some_and(|line| {
                    let line = line.trim();
                    !line.is_empty()
                        && (line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-'))
                })
            {
                lines.pop();
            }
            lines[0] = strip_closing_hashes(&content).to_owned();
        } else {
            lines[0] = content;
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    if is_list_unit && !matches!(target, Bullet | Ordered | Task) {
        let dedent = pad.len() + old_marker_col;
        pad.clear();
        for line in lines
            .iter_mut()
            .skip(1)
            .filter(|line| !line.trim().is_empty())
        {
            strip_leading_indent(line, dedent);
        }
    }
    let marker = match target {
        Paragraph => String::new(),
        Heading(level @ 1..=6) => format!("{} ", "#".repeat(level.into())),
        Heading(_) => return None,
        Bullet => "- ".into(),
        Ordered => "1. ".into(),
        Task => "- [ ] ".into(),
        Quote | Callout => "> ".into(),
    };
    if matches!(target, Quote | Callout) {
        for line in &mut lines {
            *line = if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            };
        }
        if target == Callout {
            lines.insert(0, "> [!NOTE]".into());
        }
    } else {
        lines[0] = format!("{pad}{marker}{}", lines[0]);
        if matches!(target, Bullet | Ordered | Task) {
            let new_col: usize = if target == Ordered { 3 } else { 2 };
            for line in lines
                .iter_mut()
                .skip(1)
                .filter(|line| !line.trim().is_empty())
            {
                if new_col >= old_marker_col {
                    line.insert_str(0, &" ".repeat(new_col - old_marker_col));
                } else {
                    strip_leading_indent(line, old_marker_col - new_col);
                }
            }
        }
        if matches!(target, Heading(_)) && lines.len() > 1 && !lines[1].is_empty() {
            lines.insert(1, String::new());
        }
    }
    let eol = if crlf || raw.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let new = lines.join(eol);
    Some(diff_replace_plan(
        rope,
        unit.range.start,
        &raw,
        &new,
        new.len(),
        false,
    ))
}

fn strip_leading_indent(line: &mut String, max_cols: usize) {
    let mut dropped = 0;
    let mut bytes = 0;
    for byte in line.bytes() {
        if dropped >= max_cols {
            break;
        }
        match byte {
            b' ' => {
                dropped += 1;
                bytes += 1;
            }
            b'\t' => {
                dropped += 4;
                bytes += 1;
            }
            _ => break,
        }
    }
    line.drain(..bytes);
}

fn strip_closing_hashes(text: &str) -> &str {
    let trimmed = text.trim_end_matches('#');
    if trimmed.ends_with([' ', '\t']) || trimmed.is_empty() {
        trimmed.trim_end()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_preview::markdown::{blocks::scan_units, parse};

    #[test]
    fn single_line_paragraph_to_callout_preserves_crlf() {
        let source = "hello\r\n";
        let rope = Rope::from_str(source);
        let parsed = parse(source);
        let units = scan_units(source, &parsed);
        let plan = plan_block_convert(
            &rope,
            &units[0],
            &parsed.blocks[0],
            BlockConversion::Callout,
            true,
        )
        .unwrap();
        assert_eq!(plan.insert, "> [!NOTE]\r\n> ");
        let mut out = source.to_owned();
        let start = rope.char_to_byte(plan.replace.start);
        let end = rope.char_to_byte(plan.replace.end);
        out.replace_range(start..end, &plan.insert);
        assert_eq!(out, "> [!NOTE]\r\n> hello\r\n");
    }

    #[test]
    fn multi_digit_ordered_list_to_bullet_dedents_child_columns() {
        let source = "10. parent\n    - child\n";
        let rope = Rope::from_str(source);
        let parsed = parse(source);
        let units = scan_units(source, &parsed);
        let plan = plan_block_convert(
            &rope,
            &units[0],
            &parsed.blocks[units[0].block_index],
            BlockConversion::Bullet,
            false,
        )
        .unwrap();
        let mut out = source.to_owned();
        let start = rope.char_to_byte(plan.replace.start);
        let end = rope.char_to_byte(plan.replace.end);
        out.replace_range(start..end, &plan.insert);
        assert_eq!(out, "- parent\n  - child\n");
    }

    #[test]
    fn nested_list_item_to_paragraph_dedents_item_and_children() {
        let source = "- top\n    - item\n      - sub\n";
        let rope = Rope::from_str(source);
        let parsed = parse(source);
        let units = scan_units(source, &parsed);
        let nested = &units[1];
        let plan = plan_block_convert(
            &rope,
            nested,
            &parsed.blocks[nested.block_index],
            BlockConversion::Paragraph,
            false,
        )
        .unwrap();
        let start = rope.char_to_byte(plan.replace.start);
        let end = rope.char_to_byte(plan.replace.end);
        let mut converted = source[nested.range.clone()].to_owned();
        let rel_start = start - nested.range.start;
        let rel_end = end - nested.range.start;
        converted.replace_range(rel_start..rel_end, &plan.insert);
        assert_eq!(converted, "item\n- sub");
    }
}
