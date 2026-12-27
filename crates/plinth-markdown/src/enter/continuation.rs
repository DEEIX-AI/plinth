//! 用同一份局部块结构决定空项退格的归属和项内回车的去向。
//! 末尾放一个可见字符，让解析器也能确定尚未输入正文的空行属于哪个容器。
//! 片段坐标仅用于找行，绝不作为文档中的编辑偏移。

use super::{Action, Edit, LOOKBACK, Plan, depth, list_continuation, parse};
use pulldown_cmark::{Event, Tag};
use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Position {
    EmptyItem,
    FirstParagraph,
    IndentedCode,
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
    let mut indented = false;
    for (event, range) in crate::math_source::block_events(&source, crate::options()) {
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
            Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Indented)
                if range.contains(&probe) && range.start >= start && separated =>
            {
                indented = true;
            }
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
            if indented {
                Position::IndentedCode
            } else if body {
                Position::Body
            } else {
                Position::FirstParagraph
            },
        )
    };
    let line = source[..anchor].rfind('\n').map_or(0, |i| i + 1);
    let parent_line = source[line..].lines().next()?;
    let parent = parse(parent_line);
    let marker = parent.marker.as_ref()?;
    if depth(parent.quote) != depth(current.quote)
        || anchor != line + parent.quote.len() + parent.indent.len()
        || (position == Position::EmptyItem && parent.rest.trim().is_empty() && !marker.task)
    {
        return None;
    }
    let body = format!("{}{}", parent.quote, list_continuation(&parent));
    // 正文允许在父项内容列后继续输入空格。不要把这些空格带到下一段，
    // 也不要把缩进不足的惰性续行或用户尚未填字的额外缩进当作段首。
    if position != Position::EmptyItem {
        let marker = crate::list_syntax::parse_list_line(parent_line)?;
        let end = marker.continuation_bytes(before)?;
        if before.len() > end && before[end..].trim().is_empty() {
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
    if ctx.position == Position::IndentedCode {
        return None;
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

/// 粘贴还要承接显式硬换行。仅有空格的普通行不能据此认作项内段落。
pub fn item_paste_line<'a>(before: &str, above: impl Iterator<Item = &'a str>) -> bool {
    let mut above = above.peekable();
    let hard_break = above
        .peek()
        .is_some_and(|line| line.ends_with("  ") && !line.trim().is_empty());
    context(before, above).is_some_and(|ctx| {
        (ctx.position == Position::Body && ctx.separated)
            || (hard_break && matches!(ctx.position, Position::FirstParagraph | Position::Body))
    })
}

/// 独立缩进代码的首行仍由实时输入处理。只返回父项前缀，不改变代码本身的缩进。
pub fn indented_item_margin<'a>(
    before: &str,
    above: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let ctx = context(before, above)?;
    (ctx.position == Position::IndentedCode).then_some(ctx.body)
}
