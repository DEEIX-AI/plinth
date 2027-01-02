//! 引用式链接可跨越编辑窗口。只从解析器已认可的定义表建立只读查询，
//! 由解析器决定引号、转义、标签换行、大小写、同名先后与实际链接位置。

use pulldown_cmark::{BrokenLink, BrokenLinkCallback, CowStr, Event, LinkType, RefDefs, Tag};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use unicase::UniCase;

// pulldown-cmark 0.13 的引用展开预算为 max(正文长度, 100_000)。窗口长度
// 与全文不同，且前文可能已用掉一部分。每一处左方括号至多发起一次引用。
// 用保守上界证明整篇不会耗尽，证明不了就不复用。大定义表也不复制到缓存。
const EXPANSION_FLOOR: usize = 100_000;
const MAX_OPENINGS: usize = 8192;
const MAX_STORAGE: usize = 512 * 1024;

#[derive(Debug, Default, PartialEq, Eq)]
struct Table {
    entries: HashMap<UniCase<String>, (String, String)>,
    longest: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Scope(Arc<Table>);

impl Scope {
    fn target(&self, label: &str) -> Option<&(String, String)> {
        self.0.entries.get(&UniCase::new(label.to_owned()))
    }

    // 每段解析器有自己的展开预算，还会优先选段内同名定义。合并时按
    // 原文顺序扣除一次全文预算，用尽后保留字面拼写，不能跳去后面的同名目标。
    pub fn reconcile_chunks<'a>(&self, text: &'a str, events: &mut Vec<(Event<'a>, Range<usize>)>) {
        let mut remaining = text.len().max(EXPANSION_FLOOR);
        let mut skip = 0usize;
        events.retain_mut(|(event, span)| {
            if skip > 0 {
                match event {
                    Event::Start(_) => skip += 1,
                    Event::End(_) => skip -= 1,
                    _ => {}
                }
                return false;
            }
            if let Event::Start(
                Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }
                | Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                },
            ) = event
                && matches!(
                    link_type,
                    LinkType::Reference
                        | LinkType::Collapsed
                        | LinkType::Shortcut
                        | LinkType::ReferenceUnknown
                        | LinkType::CollapsedUnknown
                        | LinkType::ShortcutUnknown
                )
                && let Some((url, caption)) = self.target(id)
            {
                if remaining == 0 {
                    *event = Event::Text(text[span.clone()].into());
                    skip = 1;
                    return true;
                }
                remaining = remaining.saturating_sub(url.len() + caption.len());
                if dest_url.as_ref() != url {
                    *dest_url = url.clone().into();
                }
                if title.as_ref() != caption {
                    *title = caption.clone().into();
                }
            }
            true
        });
    }
}

#[derive(Clone)]
pub(super) enum Resolver {
    Inherited(Scope),
    PreserveLabels,
}

impl<'a> BrokenLinkCallback<'a> for Resolver {
    fn handle_broken_link(&mut self, link: BrokenLink<'a>) -> Option<(CowStr<'a>, CowStr<'a>)> {
        let Self::Inherited(scope) = self else {
            // 仅供源码整理。让解析器标出尚无定义的引用，避免改写后误连到另一条定义。
            return Some(("".into(), "".into()));
        };
        let (url, title) = scope.target(&link.reference)?;
        Some((url.clone().into(), title.clone().into()))
    }
}

/// 同一轮解析内收集的全局信息。继承的定义只提供窗口外的答案，不能
/// 让局部结果把窗口外的定义记成自己的范围。
#[derive(Default)]
pub(super) struct Capture {
    pub resolver: Option<Resolver>,
    pub ranges: Vec<Range<usize>>,
    table: Table,
    storage: usize,
    fragmented: bool,
}

impl Capture {
    pub fn new(inherited: Option<Scope>) -> Self {
        Self {
            resolver: inherited.map(Resolver::Inherited),
            ..Self::default()
        }
    }

    pub fn preserve_labels() -> Self {
        Self {
            resolver: Some(Resolver::PreserveLabels),
            ..Self::default()
        }
    }

    // 临时片段需要整份定义表，但只供同一次解析使用。持久索引的容量不能
    // 决定实时画面里哪些链接可用。恢复后立即丢弃超出缓存上限的表。
    pub fn fragments() -> Self {
        Self {
            fragmented: true,
            ..Self::default()
        }
    }

    pub fn take_scope(&mut self) -> Option<Scope> {
        (!self.table.entries.is_empty()).then(|| Scope(Arc::new(std::mem::take(&mut self.table))))
    }

    pub fn collect(&mut self, base: usize, source: &str, defs: &RefDefs<'_>) {
        if matches!(self.resolver, Some(Resolver::PreserveLabels)) {
            return;
        }
        let first = self.ranges.len();
        for (label, def) in defs.iter() {
            // 还要覆盖列表、引用前缀和行尾，删容器标记也算动了定义。
            let start = source[..def.span.start]
                .rfind(['\r', '\n'])
                .map_or(0, |i| i + 1);
            let end = def.span.end
                + crate::source_map::lines_inclusive(&source[def.span.end..])
                    .next()
                    .map_or(0, str::len);
            self.ranges.push(base + start..base + end);
            let title = def.title.as_deref().unwrap_or("");
            let size = def.dest.len() + title.len();
            self.storage = self.storage.saturating_add(label.len() + size);
            if self.resolver.is_none()
                && (self.fragmented
                    || (self.storage <= MAX_STORAGE && self.ranges.len() <= MAX_OPENINGS))
            {
                self.table.longest = self.table.longest.max(size);
                self.table
                    .entries
                    .entry(UniCase::new(label.to_owned()))
                    .or_insert_with(|| (def.dest.to_string(), title.to_owned()));
            }
        }
        self.ranges[first..].sort_unstable_by_key(|r| r.start);
    }

    pub fn finish(&mut self, text: &str) -> Option<Index> {
        if self.table.entries.is_empty()
            || self.storage > MAX_STORAGE
            || self.ranges.len() > MAX_OPENINGS
        {
            return None;
        }
        let limit = (EXPANSION_FLOOR - 1)
            .checked_div(self.table.longest)
            .unwrap_or(MAX_OPENINGS)
            .min(MAX_OPENINGS);
        let openings = memchr::memchr_iter(b'[', text.as_bytes())
            .take(limit + 1)
            .collect::<Vec<_>>();
        (openings.len() <= limit).then(|| Index {
            scope: Scope(Arc::new(std::mem::take(&mut self.table))),
            openings,
            limit,
        })
    }
}

/// 范围单独映射，标签与目标无需因段落平移而复制。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Index {
    pub scope: Scope,
    openings: Vec<usize>,
    limit: usize,
}

impl Index {
    fn inside(&self, old: &Range<usize>) -> Range<usize> {
        self.openings.partition_point(|&b| b < old.start)
            ..self.openings.partition_point(|&b| b < old.end)
    }

    pub fn plan(&self, old: Range<usize>, text: &str) -> Option<Vec<usize>> {
        let available = self.limit - (self.openings.len() - self.inside(&old).len());
        let next = memchr::memchr_iter(b'[', text.as_bytes())
            .take(available + 1)
            .map(|n| old.start + n)
            .collect::<Vec<_>>();
        (next.len() <= available).then_some(next)
    }

    pub fn update(&mut self, old: Range<usize>, next: Vec<usize>, delta: isize) {
        let replace = self.inside(&old);
        for pos in &mut self.openings[replace.end..] {
            *pos = pos.saturating_add_signed(delta);
        }
        self.openings.splice(replace, next);
    }
}
