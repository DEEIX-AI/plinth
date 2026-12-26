//! 用同一份局部块结构决定空项退格的归属和项内回车的去向。
//! 末尾放一个可见字符，让解析器也能确定尚未输入正文的空行属于哪个容器。
//! 片段坐标仅用于找行，绝不作为文档中的编辑偏移。

use super::{Action, Edit, LOOKBACK, Plan, depth, list_continuation, parse};
use pulldown_cmark::{Event, Parser, Tag};
use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Position {
    EmptyItem,
    FirstParagraph,
    Body,
}

struct Context {
    position: Position,
    blank: String,
    body: String,
    next: String,
    separated: bool,
}

fn context<'a>(before: &str, above: impl Iterator<Item = &'a str>) -> Option<Context> {
    let current = parse(before);
    let rows: Vec<_> = above.take(LOOKBACK).collect();
    let previous = parse(rows.first()?);
    let separated = previous.marker.is_none()
        && previous.rest.trim().is_empty()
        && depth(previous.quote) == depth(current.quote);
    let mut source = String::new();
    for line in rows.iter().rev() {
        source.push_str(line);
        source.push('\n');
    }
    let start = source.len();
    source.push_str(before);
    let probe = source.len();
    source.push('x');

    let mut sibling: Option<Range<usize>> = None;
    let mut owner = None;
    let mut enclosing_item = None;
    let mut paragraph = None;
    for (event, range) in Parser::new_ext(&source, crate::options()).into_offset_iter() {
        let Event::Start(tag) = event else { continue };
        match tag {
            // 同级项只在当前列表有效。首个子项还没有同级项，退格时回到直接父项的正文列。
            Tag::List(_) if range.contains(&probe) => {
                sibling = None;
                enclosing_item = owner.take();
            }
            Tag::Item if range.contains(&probe) => owner = Some(range.start),
            Tag::Item if sibling.as_ref().is_none_or(|prev| range.start >= prev.end) => {
                sibling = Some(range);
            }
            Tag::Paragraph if range.contains(&probe) => paragraph = Some(range.start),
            Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Table(_) | Tag::Heading { .. }
                if range.contains(&probe) =>
            {
                return None;
            }
            _ => {}
        }
    }
    let item = owner?;
    let (anchor, position) = if item >= start {
        current.marker.as_ref()?;
        let target = sibling.map(|range| range.start).or(enclosing_item)?;
        (target, Position::EmptyItem)
    } else {
        if current.marker.is_some() {
            return None;
        }
        let body = paragraph.is_some_and(|p| source[item..p].contains('\n'));
        (
            item,
            if body {
                Position::Body
            } else {
                Position::FirstParagraph
            },
        )
    };
    let line = source[..anchor].rfind('\n').map_or(0, |i| i + 1);
    let parent = parse(source[line..].lines().next()?);
    let marker = parent.marker.as_ref()?;
    if depth(parent.quote) != depth(current.quote)
        || anchor != line + parent.quote.len() + parent.indent.len()
        || (position == Position::EmptyItem && parent.rest.trim().is_empty() && !marker.task)
    {
        return None;
    }
    let body = format!("{}{}", parent.quote, list_continuation(&parent));
    // 不接管缩进不足的惰性续行、缩进代码和非列表的空白行。
    if position != Position::EmptyItem {
        let prefix = &before[..before.len() - current.rest.trim_start_matches([' ', '\t']).len()];
        if super::indent_columns(prefix) != super::indent_columns(&body) {
            return None;
        }
    }
    Some(Context {
        position,
        blank: parent.quote.trim_end().to_owned(),
        body,
        next: format!("{}{}{}", parent.quote, parent.indent, marker.next()),
        separated,
    })
}

/// 在独立说明段内保持内容列；首段换行后仍可续项，空说明段回到同级列表。
pub(super) fn enter<'a>(
    before: &str,
    after: &str,
    above: impl Iterator<Item = &'a str>,
) -> Option<Plan> {
    let ctx = context(before, above)?;
    let empty = parse(before).rest.trim().is_empty() && after.is_empty();
    if empty {
        return Some(Plan::new(
            Edit {
                before: before.len(),
                after: 0,
                text: ctx.next,
            },
            Action::ListItem,
        ));
    }
    if ctx.position == Position::FirstParagraph {
        return Some(Plan::new(
            Edit::insert(format!("\n{}", ctx.next)),
            Action::ListItem,
        ));
    }
    Some(Plan::new(
        Edit::insert(format!("\n{}\n{}", ctx.blank, ctx.body)),
        if after.is_empty() {
            Action::NewParagraph
        } else {
            Action::SplitParagraph
        },
    ))
}

/// 空项退格后在上一同级项内另起一段，首个子项则回到父项。已有分隔行时只补正文前缀。
pub fn item_paragraph<'a>(before: &str, above: impl Iterator<Item = &'a str>) -> Option<String> {
    let ctx = context(before, above)?;
    if ctx.position != Position::EmptyItem {
        return None;
    }
    Some(if ctx.separated {
        ctx.body
    } else {
        format!("{}\n{}", ctx.blank, ctx.body)
    })
}

/// 仅收回从上一段分隔出来且仍为空白的项内正文。
pub fn empty_item_paragraph<'a>(before: &str, above: impl Iterator<Item = &'a str>) -> bool {
    context(before, above).is_some_and(|ctx| ctx.position == Position::Body && ctx.separated)
}
