//! 把预览识别的补充强调定界符投影为导出事件。保持原有的链接、代码和转义边界。
use super::{Event, LinkType, Spanned, Tag};
use crate::syntax::{prose_group_at, push_prose_chunk};
use crate::{Style, emphasis, html, mark};

pub(super) fn expand<'a>(
    source: &'a str,
    leaf: Vec<Spanned<'a>>,
    autolink: bool,
) -> Vec<Spanned<'a>> {
    if !leaf
        .iter()
        .any(|(e, _)| matches!(e, Event::Text(s) if s.contains(['*', '~'])))
    {
        return leaf;
    }
    // 两端必须在同一层、同一个容器内，避免补出的标签与现有链接或样式交叉。
    let mut chunks = Vec::new();
    let mut parents = Vec::new();
    let mut code = 0;
    let mut literal = None;
    for (id, (event, span)) in leaf.iter().enumerate() {
        match event {
            Event::End(end) if Some(*end) == literal => literal = None,
            _ if literal.is_some() => {}
            Event::Start(
                tag @ (Tag::Image { .. }
                | Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                }),
            ) => literal = Some(tag.to_end()),
            Event::Start(_) => parents.push(id + 1),
            Event::End(_) => {
                parents.pop();
            }
            Event::InlineHtml(raw) => code = html::code_depth(code, raw),
            Event::Text(text) if code == 0 && source.get(span.clone()) == Some(text.as_ref()) => {
                push_prose_chunk(
                    source,
                    &mut chunks,
                    span.clone(),
                    parents.last().copied().unwrap_or(0),
                    autolink,
                );
            }
            _ => {}
        }
    }
    let (Some((first, _)), Some((last, _))) = (chunks.first(), chunks.last()) else {
        return leaf;
    };
    let base = first.start;
    let protected =
        |i| prose_group_at(&chunks, base + i).is_none() || mark::escaped(source, base + i);
    let mut markers = Vec::new();
    for span in emphasis::pairs(&source[base..last.end], protected) {
        if prose_group_at(&chunks, base + span.open.start)
            != prose_group_at(&chunks, base + span.close.start)
        {
            continue;
        }
        for (range, opening) in [(span.open, true), (span.close, false)] {
            markers.push((base + range.start..base + range.end, span.flags, opening));
        }
    }
    if markers.is_empty() {
        return leaf;
    }
    markers.sort_unstable_by_key(|(range, ..)| range.start);
    let mut markers = markers.into_iter().peekable();
    let mut out = Vec::new();
    // 一个定界符可能被解析器分成几个相邻的 Text 事件。
    let mut skip = 0;
    for (event, range) in leaf {
        if !matches!(event, Event::Text(_)) {
            out.push((event, range));
            continue;
        }
        let mut at = range.start.max(skip);
        let text = |r: std::ops::Range<usize>| (Event::Text(source[r.clone()].into()), r);
        while let Some((marker, flags, opening)) = markers.next_if(|(m, ..)| m.start < range.end) {
            if at < marker.start {
                out.push(text(at..marker.start));
            }
            let tags = [
                (Style::EMPHASIS, Tag::Emphasis),
                (Style::STRONG, Tag::Strong),
                (Style::STRIKE, Tag::Strikethrough),
            ];
            if opening {
                for (flag, tag) in tags {
                    if flags & flag != 0 {
                        out.push((Event::Start(tag), marker.clone()));
                    }
                }
            } else {
                for (flag, tag) in tags.into_iter().rev() {
                    if flags & flag != 0 {
                        out.push((Event::End(tag.to_end()), marker.clone()));
                    }
                }
            }
            at = marker.end;
            skip = at;
        }
        if at == range.start {
            out.push((event, range));
        } else if at < range.end {
            out.push(text(at..range.end));
        }
    }
    out
}
