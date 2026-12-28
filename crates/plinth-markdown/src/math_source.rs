//! Keep Markdown block and table syntax from splitting recognized mathematics or inline code.

mod fence_tabs;

use super::references::{Capture, Scope};
use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub(super) struct Protected {
    pub(super) text: String,
    latex: String,
    has_latex_delims: bool,
    swapped: Vec<usize>,
    table_spans: Vec<Range<usize>>,
}

impl Protected {
    /// Restore byte-for-byte source content and delimiter flavor after parsing `self.text`.
    pub(super) fn restore(
        &self,
        mut event: Event<'_>,
        local_range: &Range<usize>,
        orig_slice: &str,
    ) -> Event<'static> {
        if self
            .table_spans
            .binary_search_by_key(&local_range.start, |range| range.start)
            .is_ok_and(|index| self.table_spans[index] == *local_range)
        {
            match &mut event {
                Event::Code(value) => {
                    // A single-line code span loses one padding space on each side
                    // unless it is all spaces. GFM also unescapes pipes in tables.
                    let raw = orig_slice.trim_matches('`');
                    let code = raw
                        .strip_prefix(' ')
                        .and_then(|s| s.strip_suffix(' '))
                        .unwrap_or(raw);
                    *value = code.replace("\\|", "|").into();
                }
                Event::InlineMath(value) => {
                    let source = &self.latex[local_range.clone()];
                    if source.len() >= 2 {
                        *value = source[1..source.len() - 1].replace("\\|", "|").into();
                    }
                }
                Event::DisplayMath(value) => {
                    let source = &self.latex[local_range.clone()];
                    if source.len() >= 4 {
                        *value = source[2..source.len() - 2].replace("\\|", "|").into();
                    }
                }
                _ => {}
            }
        }

        let k = self.swapped.partition_point(|&at| at < local_range.start);
        let has_swapped = self.swapped.get(k).is_some_and(|&at| at < local_range.end);
        if has_swapped {
            match &mut event {
                Event::Text(value)
                | Event::Code(value)
                | Event::InlineMath(value)
                | Event::DisplayMath(value) => {
                    if let Some(restored) = super::delims::unprotect(value) {
                        *value = restored.into();
                    }
                }
                _ => {}
            }
        }

        if self.has_latex_delims
            && let Event::DisplayMath(value) = event
        {
            let (inline, restored) = super::delims::restore(orig_slice, &value);
            return if inline {
                Event::InlineMath(restored.into_owned().into())
            } else {
                Event::DisplayMath(restored.into_owned().into())
            };
        }

        event.into_static()
    }
}

/// 对照原文过滤单个 `$...$` 数学事件：当开关关闭或右侧紧邻数字（货币 `$100`）时还原为纯文本。
pub(super) fn filter_math_event<'a>(
    event: Event<'a>,
    range: &Range<usize>,
    text: &'a str,
    single_dollar: bool,
) -> Event<'a> {
    if matches!(event, Event::InlineMath(_))
        && let Some(slice) = text.get(range.clone())
        && slice.starts_with('$')
        && !slice.starts_with("$$")
        && (!single_dollar
            || text
                .as_bytes()
                .get(range.end)
                .is_some_and(u8::is_ascii_digit))
    {
        Event::Text(slice.into())
    } else {
        event
    }
}

// A single-dollar pair can join a prefix price to a suffix price across
// cells. Prefer the column boundary for numeric amounts only. Code, escaped
// pipes, absolute values and expressions such as $a | b$ stay protected.
fn price_columns(source: &str) -> bool {
    let Some((left, right)) = source.split_once('|') else {
        return false;
    };
    let amount = |s: &str| {
        let s = s.trim();
        s.starts_with(|c: char| c.is_ascii_digit())
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b','))
    };
    left.strip_prefix('$').is_some_and(amount) && right.strip_suffix('$').is_some_and(amount)
}

fn line_table_spans(line: &str, options: Options, single_dollar: bool) -> Vec<Range<usize>> {
    if !line.contains('|') || !line.contains(['$', '`']) {
        return Vec::new();
    }
    Parser::new_ext(line, options - Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let event = filter_math_event(event, &range, line, single_dollar);
            let source = &line[range.clone()];
            let protect = match event {
                Event::InlineMath(_) => !price_columns(source),
                Event::DisplayMath(_) | Event::Code(_) => true,
                _ => false,
            };
            (protect && source.contains('|')).then_some(range)
        })
        .collect()
}

pub(super) fn table_spans(opts: crate::ParseOptions, line: &str) -> Vec<Range<usize>> {
    if !line.contains('|')
        || (!line.contains(['$', '`'])
            && !line.contains("\\(")
            && !line.contains("\\[")
            && !line.contains("\\begin{"))
    {
        return Vec::new();
    }
    let opts = opts.effective();
    let options = opts.cmark_options();
    let (latex, _, _) = protected_latex(line, options, opts.math_latex_delimiters);
    line_table_spans(&latex, options, opts.math_single_dollar)
}

fn mask_table_pipes(
    latex: &str,
    options: Options,
    single_dollar: bool,
) -> (Option<String>, Vec<Range<usize>>) {
    if !options.contains(Options::ENABLE_TABLES)
        || !latex.contains(['$', '`'])
        || !latex.contains('|')
    {
        return (None, Vec::new());
    }
    let mut masked: Option<String> = None;
    let mut candidates = Vec::new();
    let mut start = 0;
    for line in crate::source_map::lines_inclusive(latex) {
        for span in line_table_spans(line, options, single_dollar) {
            let range = start + span.start..start + span.end;
            let out = masked.get_or_insert_with(|| latex.to_owned());
            let mut escaped = false;
            for (i, byte) in latex[range.clone()].bytes().enumerate() {
                if byte == b'|' && !escaped {
                    let at = range.start + i;
                    out.replace_range(at..at + 1, ":");
                }
                escaped = byte == b'\\' && !escaped;
            }
            candidates.push(range);
        }
        start += line.len();
    }
    let Some(mut masked) = masked else {
        return (None, Vec::new());
    };
    let found = |list: &[Range<usize>], range: &Range<usize>| {
        list.binary_search_by_key(&range.start, |r| r.start)
            .is_ok_and(|i| list[i] == *range)
    };
    let mut table = false;
    let mut confirmed = Vec::new();
    for (event, range) in Parser::new_ext(&masked, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(_)) => table = true,
            Event::End(TagEnd::Table) => table = false,
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::Code(_)
                if table && found(&candidates, &range) =>
            {
                confirmed.push(range);
            }
            _ => {}
        }
    }
    if confirmed.is_empty() {
        return (None, confirmed);
    }
    for range in candidates {
        if !found(&confirmed, &range) {
            masked.replace_range(range.clone(), &latex[range]);
        }
    }
    (Some(masked), confirmed)
}

/// O(n) 字节级预筛：判断非顶层围栏区域内是否存在同一段落里被反引号对夹住的 `$`。
/// 仅在存在候选时才运行 `Parser` 精确提取 `Event::Code`，避免含 `$` 和代码块的长文重复解析。
pub(super) fn has_code_dollar_candidate(source: &str) -> bool {
    let mut fence: Option<(u8, usize)> = None;
    let mut seen_tick = false;
    let mut seen_dollar_after_tick = false;

    for raw_line in crate::source_map::lines_inclusive(source) {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let bytes = line.as_bytes();
        let lead = bytes.iter().take_while(|&&b| b == b' ').count();

        if let Some((ch, len)) = fence {
            if lead <= 3 {
                let run = bytes[lead..].iter().take_while(|&&b| b == ch).count();
                if run >= len
                    && bytes[lead + run..]
                        .iter()
                        .all(|&b| matches!(b, b' ' | b'\t'))
                {
                    fence = None;
                }
            }
            continue;
        }

        if lead <= 3
            && let Some(&ch @ (b'`' | b'~')) = bytes.get(lead)
        {
            let run = bytes[lead..].iter().take_while(|&&b| b == ch).count();
            if run >= 3 && (ch == b'~' || !bytes[lead + run..].contains(&b'`')) {
                fence = Some((ch, run));
                seen_tick = false;
                seen_dollar_after_tick = false;
                continue;
            }
        }

        if bytes.iter().all(|&b| matches!(b, b' ' | b'\t')) {
            seen_tick = false;
            seen_dollar_after_tick = false;
            continue;
        }

        for &b in bytes {
            if b == b'`' {
                if seen_dollar_after_tick {
                    return true;
                }
                seen_tick = true;
            } else if b == b'$' && seen_tick {
                seen_dollar_after_tick = true;
            }
        }
    }
    false
}

/// 在启用数学公式解析前，把合法 `CommonMark` 行内代码（`` `...` ``）内的 `$` 临时替换为等长控制字符，
/// 防止前面的价格 `$25` 跨越反引号与代码里的 `$` 误配成行内公式（例如 ``价格 $25，示例 `$x$`。``）。
fn protect_code_dollars(source: &str, options: Options) -> (Cow<'_, str>, Vec<usize>) {
    if !source.contains('$') || !source.contains('`') || !has_code_dollar_candidate(source) {
        return (Cow::Borrowed(source), Vec::new());
    }
    let sentinel = super::delims::CODE_DOLLAR_SENTINEL;
    let scan_opts = options - Options::ENABLE_MATH - Options::ENABLE_TABLES;
    let mut out: Option<Vec<u8>> = None;
    let mut swapped = Vec::new();
    for (event, range) in Parser::new_ext(source, scan_opts).into_offset_iter() {
        if !matches!(event, Event::Code(_)) {
            continue;
        }
        let slice = source.as_bytes()[range.clone()].as_ref();
        if !slice.contains(&b'$') || slice.contains(&sentinel) {
            continue;
        }
        let buf = out.get_or_insert_with(|| source.as_bytes().to_vec());
        for (i, &b) in slice.iter().enumerate() {
            if b == b'$' {
                let at = range.start + i;
                buf[at] = sentinel;
                swapped.push(at);
            }
        }
    }
    match out {
        Some(bytes) => (
            Cow::Owned(String::from_utf8(bytes).unwrap_or_else(|_| source.to_owned())),
            swapped,
        ),
        None => (Cow::Borrowed(source), swapped),
    }
}

// The full parser and the immediate editing path must mask exactly the same
// delimiters, even when the user disables math or selects strict Markdown.
fn protected_latex(
    source: &str,
    options: Options,
    latex_delims: bool,
) -> (Cow<'_, str>, bool, Vec<usize>) {
    if !options.contains(Options::ENABLE_MATH) {
        return (Cow::Borrowed(source), false, Vec::new());
    }
    let (code_safe, mut code_swapped) = protect_code_dollars(source, options);
    let (masked_delims, has_latex_delims) = if latex_delims {
        match code_safe {
            Cow::Borrowed(text) => {
                let masked = super::delims::mask(text, options);
                let has = matches!(masked, Cow::Owned(_));
                (masked, has)
            }
            Cow::Owned(owned) => match super::delims::mask(&owned, options) {
                Cow::Borrowed(_) => (Cow::Owned(owned), false),
                Cow::Owned(masked) => (Cow::Owned(masked), true),
            },
        }
    } else {
        (code_safe, false)
    };
    let (latex, mut swapped) = match masked_delims {
        Cow::Borrowed(text) => super::delims::protect(text),
        Cow::Owned(masked) => {
            let (protected, swapped) = super::delims::protect(&masked);
            (Cow::Owned(protected.into_owned()), swapped)
        }
    };
    if !code_swapped.is_empty() {
        if swapped.is_empty() {
            swapped = code_swapped;
        } else {
            swapped.append(&mut code_swapped);
            swapped.sort_unstable();
        }
    }
    (latex, has_latex_delims, swapped)
}

fn protect(source: &str, options: Options, syntax: super::ParseOptions) -> Option<Protected> {
    let fences = fence_tabs::normalized(source, options);
    let (latex, has_latex_delims, swapped) = protected_latex(
        fences.as_deref().unwrap_or(source),
        options,
        syntax.math_latex_delimiters,
    );
    let (table_masked, table_spans) = mask_table_pipes(&latex, options, syntax.math_single_dollar);
    if fences.is_none() && !has_latex_delims && swapped.is_empty() && table_masked.is_none() {
        return None;
    }
    let latex_owned = latex.into_owned();
    let text = table_masked.unwrap_or_else(|| latex_owned.clone());
    Some(Protected {
        text,
        latex: latex_owned,
        has_latex_delims,
        swapped,
        table_spans,
    })
}

struct Definitions<'a> {
    base: usize,
    capture: &'a mut Capture,
}

// 在解析器仍持有当前片段的定义表时定位引用，避免二次解析或在代码块中查找同名标签。
struct OffsetEvents<'a, const REWRITE: bool> {
    events: pulldown_cmark::OffsetIter<'a, Scope>,
    source: &'a str,
    options: Options,
    collapsed: Vec<Range<usize>>,
    codes: Option<std::collections::BTreeMap<usize, pulldown_cmark::CowStr<'static>>>,
}

impl<'a, const REWRITE: bool> OffsetEvents<'a, REWRITE> {
    fn new(source: &'a str, options: Options, defs: Option<Definitions<'_>>) -> Self {
        let inherited = defs
            .as_ref()
            .and_then(|defs| defs.capture.inherited.clone());
        let events =
            Parser::new_with_broken_link_callback(source, options, inherited).into_offset_iter();
        if let Some(defs) = defs {
            defs.capture
                .collect(defs.base, source, events.reference_definitions());
        }
        Self {
            events,
            source,
            options,
            collapsed: Vec::new(),
            codes: None,
        }
    }
}

// pulldown-cmark 0.13 将代码片段内的 CR 和 LF 分别变成空格。只在确实遇到这种
// 跨行片段时计算一次 LF 视图，仍由块解析器剥离引用和列表前缀，原始字节范围不变。
fn multiline_codes(
    source: &str,
    options: Options,
) -> std::collections::BTreeMap<usize, pulldown_cmark::CowStr<'static>> {
    let lf = source.replace("\r\n", "\n");
    let mut breaks = source.match_indices("\r\n").map(|(at, _)| at).peekable();
    let mut removed = 0;
    let mut codes = std::collections::BTreeMap::new();
    for (event, range) in Parser::new_ext(&lf, options).into_offset_iter() {
        if let Event::Code(value) = event {
            while breaks.next_if(|&at| at < range.start + removed).is_some() {
                removed += 1;
            }
            if breaks.peek().is_some_and(|&at| at < range.end + removed) {
                codes.insert(range.start + removed, value.into_static());
            }
        }
    }
    codes
}

impl<'a, const REWRITE: bool> Iterator for OffsetEvents<'a, REWRITE> {
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        use pulldown_cmark::LinkType;
        let (mut event, mut range) = self.events.next()?;
        if let Event::Code(value) = &mut event
            && self.source[range.clone()].contains("\r\n")
            && let Some(code) = self
                .codes
                .get_or_insert_with(|| multiline_codes(self.source, self.options))
                .remove(&range.start)
        {
            *value = code;
        }
        // pulldown-cmark 0.13 消费了 `[茶][]` 的空标签，事件范围却只覆盖
        // `[茶]`。在统一的偏移层补齐起止事件，紧凑列表没有段落事件可兜底。
        // 只认解析器确认的空标签，不吞掉行内链接或普通文字后的 `[]`。
        match &event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. })
                if matches!(link_type, LinkType::Collapsed | LinkType::CollapsedUnknown)
                    && self.source[range.end..].starts_with("[]")
                    && !self.source[range.clone()].ends_with("][]") =>
            {
                self.collapsed.push(range.clone());
                range.end += 2;
            }
            Event::End(TagEnd::Link | TagEnd::Image) if self.collapsed.last() == Some(&range) => {
                self.collapsed.pop();
                range.end += 2;
            }
            _ => {}
        }
        if REWRITE
            && let Event::Start(Tag::Link { link_type, id, .. } | Tag::Image { link_type, id, .. }) =
                &event
            && matches!(
                link_type,
                LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut
            )
            && let Some(def) = self.events.reference_definitions().get(id)
        {
            range = def.span.clone();
        }
        Some((event, range))
    }
}

enum SourceEvents<'a, const REWRITE: bool> {
    Direct {
        iter: Box<OffsetEvents<'a, REWRITE>>,
        text: &'a str,
        single_dollar: bool,
    },
    Buffered(std::vec::IntoIter<(Event<'a>, Range<usize>)>),
}

impl<'a, const REWRITE: bool> Iterator for SourceEvents<'a, REWRITE> {
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Direct {
                iter,
                text,
                single_dollar,
            } => {
                let (event, range) = iter.next()?;
                let event = filter_math_event(event, &range, text, *single_dollar);
                Some((event, range))
            }
            Self::Buffered(iter) => iter.next(),
        }
    }
}

/// 按默认全能力（保留表格、LaTeX 定界符与单美元符规则）生成底层事件流。
pub(crate) fn source_events(
    text: &str,
    options: Options,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    source_events_inner::<false>(text, options, super::ParseOptions::default(), None)
}

/// 仅用于路径改写，链接和图片的起始事件返回包含目标地址的源码范围。
pub(super) fn rewrite_events(
    text: &str,
    options: Options,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    source_events_inner::<true>(text, options, super::ParseOptions::default(), None)
}

/// 按 [`ParseOptions`](crate::ParseOptions) 生成带原文字节范围的 Markdown 事件流。
/// 解析、光标揭示、选区和导出共用这些范围，紧排上下标的起止事件覆盖完整标记。
pub fn source_events_with(
    text: &str,
    opts: super::ParseOptions,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    configured_events(text, opts, None, None)
}

// 被正在输入的开围栏暂时截断的两侧，仍共享同一篇笔记的链接定义。
// 首次解析得到正确的容器、代码和定义范围，确有跨段定义时再补齐引用。
fn chunk_events<'a>(
    text: &'a str,
    options: Options,
    eff: super::ParseOptions,
    chunks: &[super::transient::Chunk],
    capture: &mut Capture,
) -> Vec<(Event<'a>, Range<usize>)> {
    let mut events = Vec::new();
    for chunk in chunks.iter().cloned() {
        match chunk {
            super::transient::Chunk::Parse(range) => {
                let base = range.start;
                let mut local = options;
                if base != 0 {
                    local.remove(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
                }
                events.extend(
                    source_events_inner::<false>(
                        &text[range],
                        local,
                        eff,
                        Some(Definitions { base, capture }),
                    )
                    .map(|(event, r)| (event, base + r.start..base + r.end)),
                );
            }
            super::transient::Chunk::Literal(range) => {
                events.push((Event::Start(Tag::Paragraph), range.clone()));
                events.push((Event::Text(text[range.clone()].into()), range.clone()));
                events.push((Event::End(TagEnd::Paragraph), range));
            }
        }
    }
    events
}

pub(super) fn configured_events<'a>(
    text: &'a str,
    opts: super::ParseOptions,
    chunks: Option<Vec<super::transient::Chunk>>,
    definitions: Option<&mut Capture>,
) -> impl Iterator<Item = (Event<'a>, Range<usize>)> + 'a {
    let eff = opts.effective();
    let options = eff.cmark_options();
    let (buffered, direct) = if let Some(chunks) = chunks {
        let mut capture = Capture::fragments();
        let mut events = chunk_events(text, options, eff, &chunks, &mut capture);
        if chunks
            .iter()
            .filter(|c| matches!(c, super::transient::Chunk::Parse(_)))
            .count()
            > 1
            && let Some(scope) = capture.take_scope()
        {
            let mut inherited = Capture::new(Some(scope.clone()));
            events = chunk_events(text, options, eff, &chunks, &mut inherited);
            scope.reconcile_chunks(text, &mut events);
        }
        if let Some(output) = definitions {
            output.ranges = capture.ranges;
        }
        (events, None)
    } else {
        (
            Vec::new(),
            Some(source_events_inner::<false>(
                text,
                options,
                eff,
                definitions.map(|capture| Definitions { base: 0, capture }),
            )),
        )
    };
    let events = buffered.into_iter().chain(direct.into_iter().flatten());
    super::scripts::expand(text, events, eff.super_sub)
}

/// 已从文档剥离属性的正文。开头即便又有一对分隔线也不能再识别一次属性。
pub fn body_events_with(
    text: &str,
    opts: super::ParseOptions,
) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    let eff = opts.effective();
    let options = eff.cmark_options() - Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    super::scripts::expand(
        text,
        body_events::<false>(text, options, eff, None),
        eff.super_sub,
    )
}

// pulldown-cmark 的 YAML 开关会匹配每个块首（含引用内）。只在已校验的
// 文首范围内启用。正文整段解析，保留跨段引用定义，所有事件仍使用原文字节坐标。
fn scoped_events<'a, I>(
    text: &'a str,
    options: Options,
    parse_body: impl FnOnce(&'a str, Options) -> I,
) -> impl Iterator<Item = (Event<'a>, Range<usize>)> + 'a
where
    I: Iterator<Item = (Event<'a>, Range<usize>)> + 'a,
{
    let yaml = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let base = if options.contains(yaml) {
        super::properties::document_header(text).map_or(0, |(end, _)| end)
    } else {
        0
    };
    let header = (base != 0).then(|| {
        let prefix = text[..base].trim_start_matches('\u{feff}');
        let bom = base - prefix.len();
        Box::new(
            Parser::new_ext(prefix, options)
                .into_offset_iter()
                .map(move |(event, range)| (event, bom + range.start..bom + range.end)),
        )
    });
    let body = parse_body(&text[base..], options - yaml);
    header
        .into_iter()
        .flatten()
        .chain(body.map(move |(event, range)| (event, base + range.start..base + range.end)))
}

fn source_events_inner<'a, const REWRITE: bool>(
    text: &'a str,
    options: Options,
    syntax: super::ParseOptions,
    mut defs: Option<Definitions<'_>>,
) -> impl Iterator<Item = (Event<'a>, Range<usize>)> + 'a {
    scoped_events(text, options, move |body, opts| {
        if let Some(defs) = &mut defs {
            defs.base += text.len() - body.len();
        }
        body_events::<REWRITE>(body, opts, syntax, defs)
    })
}

fn body_events<'a, const REWRITE: bool>(
    text: &'a str,
    options: Options,
    syntax: super::ParseOptions,
    defs: Option<Definitions<'_>>,
) -> SourceEvents<'a, REWRITE> {
    let single_dollar = syntax.math_single_dollar;
    if let Some(protected) = protect(text, options, syntax) {
        return SourceEvents::Buffered(
            protected_events::<REWRITE>(text, options, single_dollar, &protected, defs).into_iter(),
        );
    }
    SourceEvents::Direct {
        iter: Box::new(OffsetEvents::<REWRITE>::new(text, options, defs)),
        text,
        single_dollar,
    }
}

fn protected_events<'a, const REWRITE: bool>(
    text: &'a str,
    options: Options,
    single_dollar: bool,
    protected: &Protected,
    defs: Option<Definitions<'_>>,
) -> Vec<(Event<'a>, Range<usize>)> {
    OffsetEvents::<REWRITE>::new(&protected.text, options, defs)
        .map(|(event, range)| {
            let event = protected.restore(event, &range, &text[range.clone()]);
            (filter_math_event(event, &range, text, single_dollar), range)
        })
        .collect()
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use crate::ParseOptions;

    #[test]
    fn collapsed_references_and_images_own_exactly_one_empty_label() {
        for eol in ["\n", "\r\n"] {
            for (spelling, rest) in [
                ("[茶][]", ""),
                ("[茶][]", "[]"),
                ("![茶][]", "[]"),
                ("[茶](x)", "[]"),
                ("![茶](x)", "[]"),
                ("[茶][茶]", "[]"),
                ("[茶]", " []"),
            ] {
                let text = format!("- 先 {spelling}{rest}{eol}{eol}[茶]: /hot{eol}");
                let ranges: Vec<_> = source_events_with(&text, ParseOptions::default())
                    .filter(|(event, _)| {
                        matches!(
                            event,
                            Event::Start(Tag::Link { .. } | Tag::Image { .. })
                                | Event::End(TagEnd::Link | TagEnd::Image)
                        )
                    })
                    .map(|(_, span)| &text[span])
                    .collect();
                assert_eq!(ranges, [spelling, spelling], "{text:?}");
            }
        }
    }

    #[test]
    fn tight_items_keep_collapsed_reference_suffixes_in_their_prose() {
        for eol in ["\n", "\r\n"] {
            for margin in ["- ", "1. ", "> - ", "- [ ] "] {
                let text = format!("{margin}看 [茶][]  {eol}{eol}[茶]: /hot{eol}");
                let doc = crate::parse(&text);
                let span = doc.leaves.iter().find(|leaf| leaf.kind.is_prose()).unwrap();
                assert_eq!(&text[span.range.clone()], "看 [茶][]  ", "{text:?}");
            }
        }
    }

    #[test]
    fn multiline_code_uses_one_space_per_crlf_and_preserves_offsets() {
        let lf = "> - `a\n>   b` 和 `c  d`\n\n第二段 `x\ny`";
        let crlf = lf.replace('\n', "\r\n");
        let spans = |src: &str| {
            source_events_with(src, ParseOptions::default())
                .filter_map(|(e, r)| {
                    let Event::Code(value) = e else { return None };
                    Some((value.to_string(), src[r].replace("\r\n", "\n")))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(spans(lf), spans(&crlf));
        assert_eq!(spans(&crlf).last().unwrap().0, "x y");
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use crate::{Block, ParseOptions};

    #[test]
    fn body_rules_inside_and_outside_quotes_are_never_metadata() {
        let body = "引言\n\n---\ntitle: 正文中的键值对\n\n---\n尾声\n\n下划线标题\n---\n\n> 引言\n>\n> ---\n> 引文段落\n>\n> ---\n> 结束\n\n```yaml\n---\nx: 1\n---\n```\n";
        for nl in ["\n", "\r\n"] {
            for header in [
                "",
                "---\ntitle: 真实标题\ntags: [一, 二]\n---\n\n",
                "\u{feff}---\ntitle: 真标题\n...\n",
            ] {
                let src = format!("{header}{body}").replace('\n', nl);
                for strict_mode in [false, true] {
                    let opts = ParseOptions {
                        strict_mode,
                        ..Default::default()
                    };
                    let doc = crate::parse_with_options(&src, opts);
                    assert_eq!(doc.properties.is_some(), !header.is_empty());
                    let events = source_events_with(&src, opts).collect::<Vec<_>>();
                    assert_eq!(
                        events
                            .iter()
                            .filter(|(e, _)| matches!(e, Event::Start(Tag::MetadataBlock(_))))
                            .count(),
                        usize::from(!header.is_empty())
                    );
                    assert_eq!(
                        events
                            .iter()
                            .filter(|(e, _)| matches!(e, Event::Rule))
                            .count(),
                        4
                    );
                    assert!(
                        doc.blocks
                            .iter()
                            .any(|b| matches!(b, Block::Heading(2, ..)))
                    );
                    assert!(doc.blocks.iter().any(|b| matches!(b, Block::Code { lang, fence: Some(_), text, .. } if lang == "yaml" && text.contains("x: 1"))));
                    for needle in ["正文中的键值对", "引文段落"] {
                        let at = src.find(needle).unwrap();
                        assert!(
                            events
                                .iter()
                                .any(|(e, r)| matches!(e, Event::Text(_)) && r.contains(&at))
                        );
                        let editing = crate::parse_for_editing(&src, opts, at);
                        assert_eq!(editing, doc);
                    }
                }
            }
        }
    }

    #[test]
    fn body_rules_keep_search_hits_at_source_lines() {
        for header in ["", "---\ntitle: 属性值\n---\n\n"] {
            let src =
                format!("{header}开场\n\n---\n第一段\n\n第二段\n\n---\n末尾").replace('\n', "\r\n");
            assert_eq!(crate::search_source_line(&src, "属性值"), None);
            assert_eq!(
                crate::search_source_line(&src, "第二段"),
                Some(header.lines().count() + 5)
            );
        }
    }
}
