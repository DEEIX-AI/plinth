//! 用同一份局部块结构决定空项退格的归属和项内回车的去向。
//! 末尾放一个可见字符，让解析器也能确定尚未输入正文的空行属于哪个容器。
//! 片段坐标仅用于找行，绝不作为文档中的编辑偏移。

use super::{Action, Edit, LOOKBACK, Plan, depth, list_continuation, parse};
use crate::list_syntax::{ParsedListLine, parse_list_line};
use pulldown_cmark::{Event, Tag};
use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Position {
    EmptyItem,
    FirstParagraph,
    IndentedCode,
    Heading,
    Body,
}

struct Context {
    position: Position,
    blank: String,
    body: String,
    next: String,
    separated: bool,
}

struct Location {
    item: usize,
    previous: Option<usize>,
    position: Position,
}

fn probe_source(rows: &[&str], before: &str) -> (String, usize) {
    let mut source = String::new();
    for line in rows.iter().rev() {
        source.push_str(line);
        source.push('\n');
    }
    let start = source.len();
    source.push_str(before);
    source.push('x');
    (source, start)
}

fn locate(source: &str, start: usize, separated: bool) -> Option<Location> {
    let probe = source.len() - 1;
    let mut sibling: Option<Range<usize>> = None;
    let mut owner = None;
    let mut enclosing_item = None;
    let mut position = Position::FirstParagraph;
    for (event, range) in crate::math_source::block_events(source, crate::options()) {
        if !range.contains(&probe) {
            match event {
                Event::Start(Tag::Item)
                    if sibling.as_ref().is_none_or(|prev| range.start >= prev.end) =>
                {
                    sibling = Some(range);
                }
                // 紧列表省略段落事件。独立块后的正文已经不是首段内的换行。
                Event::Rule
                | Event::Start(
                    Tag::Heading { .. }
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::Table(_)
                    | Tag::List(_)
                    | Tag::BlockQuote(_),
                ) if owner.is_some() && range.end <= start => {
                    position = Position::Body;
                }
                _ => {}
            }
            continue;
        }
        let Event::Start(tag) = event else { continue };
        match tag {
            // 同级项只在当前列表有效。首个子项还没有同级项，退格时回到直接父项的正文列。
            Tag::List(_) => {
                sibling = None;
                enclosing_item = owner.take();
            }
            Tag::Item => {
                owner = Some(range.start);
                position = Position::FirstParagraph;
            }
            Tag::Paragraph
                if owner.is_some_and(|item| source[item..range.start].contains('\n')) =>
            {
                position = Position::Body;
            }
            Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Indented)
                if range.start >= start && separated =>
            {
                position = Position::IndentedCode;
            }
            // 项内标题与续段共用回车规则，但标题自身不是可粘入列表的空段。
            Tag::Heading { .. } => position = Position::Heading,
            Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Table(_) => return None,
            _ => {}
        }
    }
    Some(Location {
        item: owner?,
        previous: sibling.map(|range| range.start).or(enclosing_item),
        position,
    })
}

/// 只在原文的列表内容列允许手写标题。用同一份局部解析排除普通缩进、代码和任务正文。
pub fn item_heading_prefix<'a>(prefix: &str, above: impl Iterator<Item = &'a str>) -> bool {
    let rows: Vec<_> = above.take(LOOKBACK).collect();
    let (source, start) = probe_source(&rows, &format!("{prefix}# "));
    locate(&source, start, false).is_some_and(|loc| loc.position == Position::Heading)
}

fn item_at(source: &str, anchor: usize) -> Option<(&str, ParsedListLine<'_>)> {
    let start = source[..anchor].rfind('\n').map_or(0, |i| i + 1);
    let line = source[start..].lines().next()?;
    let marker = parse_list_line(line)?;
    (start + marker.marker_start == anchor).then_some((line, marker))
}

/// 从当前原文确认列表续段的结构前缀字节数。只传入本行的引用和缩进，
/// 额外空格留给正文。上文由近到远，无法确认父项时返回 None。
pub fn item_continuation_bytes<'a>(
    prefix: &str,
    above: impl Iterator<Item = &'a str>,
) -> Option<usize> {
    let rows: Vec<_> = above.take(LOOKBACK).collect();
    let (source, start) = probe_source(&rows, prefix);
    let owner = locate(&source, start, false)?.item;
    let (_, marker) = item_at(&source, owner)?;
    marker.continuation_bytes(prefix)
}

fn context<'a>(before: &str, above: impl Iterator<Item = &'a str>) -> Option<Context> {
    let current = parse(before);
    let rows: Vec<_> = above.take(LOOKBACK).collect();
    let previous = parse(rows.first()?);
    let separated = previous.marker.is_none()
        && previous.rest.trim().is_empty()
        && depth(previous.quote) == depth(current.quote);
    let (source, start) = probe_source(&rows, before);
    let Location {
        item,
        previous,
        position,
    } = locate(&source, start, separated)?;
    let (anchor, position) = if item >= start {
        current.marker.as_ref()?;
        (previous?, Position::EmptyItem)
    } else {
        if current.marker.is_some() {
            return None;
        }
        (item, position)
    };
    let (parent_line, owner) = item_at(&source, anchor)?;
    let parent = parse(parent_line);
    let marker = parent.marker.as_ref()?;
    if depth(parent.quote) != depth(current.quote)
        || (position == Position::EmptyItem && parent.rest.trim().is_empty() && !marker.task)
    {
        return None;
    }
    let body = format!("{}{}", parent.quote, list_continuation(&parent));
    // 正文允许在父项内容列后继续输入空格。不要把这些空格带到下一段，
    // 也不要把缩进不足的惰性续行或用户尚未填字的额外缩进当作段首。
    if position != Position::EmptyItem {
        let end = owner.continuation_bytes(before)?;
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

/// 标题和独立说明段的回车保持内容列，空说明段回到同级列表。首段内的换行仍属首段。
pub(super) fn enter<'a>(
    before: &str,
    after: &str,
    above: impl Iterator<Item = &'a str>,
) -> Option<Plan> {
    let ctx = context(before, above)?;
    let at_margin = parse(before).rest.trim().is_empty();
    if at_margin && after.is_empty() {
        return Some(Plan::new(
            Edit {
                before: before.len(),
                after: 0,
                text: ctx.next,
            },
            Action::ListItem,
        ));
    }
    // 续段段首还有正文时，在原项内拆段。不要把子项标记前的缩进当作说明段。
    if at_margin && (ctx.position != Position::Body || parse(after).marker.is_some()) {
        return None;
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
