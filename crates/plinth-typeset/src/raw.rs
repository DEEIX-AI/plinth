//! 原样显示的块：实时编辑时光标所在的块按源文字排版，可以带预览、分隔线或边框。

use super::*;

/// 要显示原文的叶子块（可编辑的预览中光标所在的块）。
#[derive(Clone)]
pub struct Raw {
    /// 解析尚未追上输入时，当前空行上方由本次编辑创建的连续空段数。
    pub empty_paragraphs: usize,
    /// 所在顶层块现在的原文（从块的起点起，含解析之后的修改）。
    pub block: Arc<str>,
    /// 叶子块在 `block` 中的范围。
    pub leaf: std::ops::Range<usize>,
    /// 叶子块在解析结果中的终点（相对顶层块）。
    ///
    /// 块里记下的原文位置来自解析结果；输入之后、重新解析之前，`leaf` 的终点已按新增的字节
    /// 后移，其后的块仍是旧的位置。判断块是否属于该叶子块时与这个终点比较，其后的块不会落入
    /// 叶子块而被跳过。
    pub parsed_end: usize,
    /// Source shift for the parsed content following the live leaf.
    pub(crate) source_delta: isize,
    /// 已经显示过：同一个叶子块里排出的其余块（HTML 块里的几段、表格的其余单元格）不再显示。
    pub done: bool,
    /// 光标在 `block` 中的位置：表格只把光标所在的单元格显示为原文。
    pub caret: usize,
    /// 叶子块的种类，决定原文的显示方式。
    pub kind: RawKind,
    /// 输入法正在组合的文字（正文或单元格），排入光标所在的行，见 `reveal`。
    pub preedit: Option<Arc<str>>,
    preedit_end: Option<usize>,
    /// The quote container being laid out and the origin of the active blank quote row.
    pub(crate) quote_depth: usize,
    pub(crate) in_callout: bool,
    /// 光标所在空行的结构前缀字节数与正文起点。引用和嵌套列表逐层确定。
    pub(crate) blank_origin: Option<(usize, f32)>,
    /// 实时揭示正文时使用的完整语法开关。
    pub parse_options: plinth_markdown::ParseOptions,
    /// 纯净写作模式下隐藏所有语法符号（标题 `#`、引用 `>`、行内标记、代码块围栏、数学块原文）。
    pub hide_syntax: bool,
    typing_rule: bool,
}

/// 显示原文的叶子块的种类。
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum RawKind {
    /// 段落、标题：按排版显示，只显示光标接触到的标记，见 `reveal`。
    Prose,
    /// 围栏代码块、公式（`$$`）：放入代码框按语言着色，围栏行只在光标位于其上时显示；
    /// 公式和 mermaid 图的下方另外绘制渲染结果。
    Fenced(Box<str>),
    /// HTML 块：放入代码框按 HTML 着色，下方另外绘制渲染结果。
    Html,
    /// 其余块：使用等宽字体，按 Markdown 着色。
    Plain,
}

impl Raw {
    /// 光标位于 `block` 的 `caret` 处，所在的叶子块为 `leaf`，在解析结果中的终点为
    /// `parsed_end`；`prose` 表示正文。
    pub fn new(
        block: Arc<str>,
        leaf: std::ops::Range<usize>,
        parsed_end: usize,
        caret: usize,
        prose: bool,
        preedit: Option<Arc<str>>,
    ) -> Raw {
        let parsed_end = parsed_end.max(leaf.start);
        let mut raw = Raw {
            block,
            parsed_end,
            source_delta: leaf.end as isize - parsed_end as isize,
            leaf,
            done: false,
            caret,
            kind: RawKind::Plain,
            preedit,
            preedit_end: None,
            quote_depth: 0,
            in_callout: false,
            blank_origin: None,
            empty_paragraphs: 0,
            parse_options: plinth_markdown::ParseOptions::default(),
            hide_syntax: false,
            typing_rule: false,
        };
        raw.kind = if prose { RawKind::Prose } else { raw.guess() };
        raw
    }

    /// 预编辑替换的选区终点，相对当前块的字节偏移。
    pub fn with_preedit_end(mut self, end: Option<usize>) -> Self {
        self.preedit_end = end;
        self
    }

    pub(crate) fn preedit_selection(&self) -> Option<&str> {
        self.block.get(self.caret..self.preedit_end?)
    }

    /// Set the actual source shift when the live leaf also covers an adjacent blank row.
    pub fn with_source_delta(mut self, delta: isize) -> Self {
        self.source_delta = delta;
        self
    }

    /// 设置实时揭示正文时使用的完整解析配置。
    pub fn with_parse_options(mut self, opts: plinth_markdown::ParseOptions) -> Self {
        self.parse_options = opts;
        self
    }

    /// 设置是否在实时揭示与块级编辑态中隐藏 Markdown 语法标记。
    pub fn with_hide_syntax(mut self, hide: bool) -> Self {
        self.hide_syntax = hide;
        self
    }

    /// 手打第三个符号时沿用正文高度，聚焦原有分隔线时保持周围段落位置。
    pub fn with_typing_rule(mut self, typing: bool) -> Self {
        self.typing_rule = typing;
        self
    }

    pub(super) fn active_quote_blank(&self) -> Option<(usize, usize, usize)> {
        self.active_blank_row().filter(|&(_, _, depth)| depth > 0)
    }

    /// 当前叶子末尾的空行。前缀暂时只计引用，列表再按所属项的内容列折叠缩进。
    pub(super) fn active_blank_row(&self) -> Option<(usize, usize, usize)> {
        let start = self
            .block
            .get(..self.caret)?
            .rfind('\n')
            .map_or(0, |n| n + 1);
        if start <= self.leaf.start {
            return None;
        }
        let line = self.block.get(start..)?.split('\n').next()?;
        if line
            .trim_end_matches('\r')
            .bytes()
            .all(|b| matches!(b, b' ' | b'\t'))
        {
            return Some((start, 0, 0));
        }
        let prefix = quote_blank_prefix(line)?;
        let depth = line[..prefix].bytes().filter(|&b| b == b'>').count();
        (self.caret >= start + prefix).then_some((start, prefix, depth))
    }

    /// 文档解析把单独的 `-`、`1.` 等记作空项，叶子只包含行尾锚点。
    /// 编辑该行时把记号纳入原文排版，等输入分隔空格再显示圆点或序号。
    pub(super) fn reveal_bare_list_marker(&mut self, item: &ListItem) -> bool {
        if self.done || item.task.is_some() {
            return false;
        }
        let Some(meta) = &item.meta else { return false };
        let start = meta.range.start;
        if !(start..=meta.range.end).contains(&self.caret) {
            return false;
        }
        let Some(line) = self.block.get(start..).and_then(|s| s.lines().next()) else {
            return false;
        };
        if self.leaf.end != start + line.len()
            || !plinth_markdown::list_syntax::parse_list_line_allow_bare_no_quote(line)
                .is_some_and(|list| list.bullet == line)
        {
            return false;
        }
        self.leaf.start = start;
        true
    }

    /// 只在承接当前叶子的列表项内折叠结构缩进。缩进不足时仍沿用外层引用或列表。
    pub(super) fn list_blank_prefix(&self, item: &ListItem) -> Option<usize> {
        let marker = &item.meta.as_ref()?.range;
        if self.done || !marker.contains(&self.leaf.start) {
            return None;
        }
        let (row, _, depth) = self.active_blank_row()?;
        if depth != self.quote_depth {
            return None;
        }
        let start = self
            .block
            .get(..marker.start)?
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let line = self.block.get(start..)?.lines().next()?;
        let list = plinth_markdown::list_syntax::parse_list_line(line)?;
        if start + list.marker_start != marker.start {
            return None;
        }
        list.continuation_bytes(self.block.get(row..)?.lines().next()?)
    }

    /// 按叶子块原文的第一行识别其种类（仅用于非正文的块）。
    pub fn guess(&self) -> RawKind {
        let text = self.block.get(self.leaf.clone()).unwrap_or_default();
        let first = text.split('\n').next().unwrap_or_default();
        let line = first.trim_start_matches(' ');
        if first.len() - line.len() > 3 {
            return RawKind::Plain;
        }
        if let Some(info) = ["```", "~~~"].iter().find_map(|f| line.strip_prefix(f)) {
            let info = info.trim_start_matches(['`', '~']).trim();
            let lang = info.split_whitespace().next().unwrap_or_default();
            return RawKind::Fenced(lang.into());
        }
        if line.starts_with("$$") {
            return RawKind::Fenced("latex".into());
        }
        if line.starts_with('<') {
            return RawKind::Html;
        }
        RawKind::Plain
    }
}

pub(super) fn quote_blank_prefix(line: &str) -> Option<usize> {
    let (quote, _) = plinth_markdown::line_prefix::margins(line);
    (quote > 0 && line[quote..].trim().is_empty()).then_some(quote)
}

fn stripped_fenced_lines(raw: &Raw) -> Option<Vec<String>> {
    let text = raw.block.get(raw.leaf.clone())?;
    Some(
        text.lines()
            .map(|l| {
                let l = l.trim_end_matches('\r');
                let (q, _) = plinth_markdown::line_prefix::margins(l);
                l[q..].to_owned()
            })
            .collect(),
    )
}

/// 闭围栏必须与开围栏同种且至少等长，后面不能再有正文。
fn code_fence(first: &str) -> Option<impl Fn(&str) -> bool + use<>> {
    let first = first.trim_start_matches(' ');
    let mark = first.bytes().next().filter(|&c| matches!(c, b'`' | b'~'))?;
    let len = first.bytes().take_while(|&c| c == mark).count();
    (len >= 3).then_some(move |last: &str| {
        let last = last.trim();
        last.len() >= len && last.bytes().all(|c| c == mark)
    })
}

fn live_fenced_body(raw: &Raw) -> Option<String> {
    let stripped = stripped_fenced_lines(raw)?;
    let closes = code_fence(stripped.first()?)?;
    let end = if stripped.len() > 1 && stripped.last().is_some_and(|l| closes(l)) {
        stripped.len() - 1
    } else {
        stripped.len()
    };
    Some(stripped[1..end].join("\n"))
}

/// 从当前正编辑的公式叶子块原文直接提取 LaTeX 内容，消除后台解析延迟。
fn live_math_tex(raw: &Raw) -> Option<(String, usize)> {
    let stripped = stripped_fenced_lines(raw)?;
    let first = stripped.first()?.trim_start_matches(' ');
    if let Some(after_open) = first.strip_prefix("$$") {
        if stripped.len() == 1 {
            let inner = after_open.trim();
            let inner = inner.strip_suffix("$$").unwrap_or(inner).trim();
            return Some((inner.to_owned(), raw.leaf.start));
        }
        let end = if stripped.last().is_some_and(|l| l.trim() == "$$") {
            stripped.len() - 1
        } else {
            stripped.len()
        };
        return Some((stripped[1..end].join("\n"), raw.leaf.start));
    }
    let body = live_fenced_body(raw)?;
    Some((body, raw.leaf.start))
}

/// 可编辑的预览中光标所在的单元格：第几行（解析出的行，不含表头下面那一行）、第几列，和这一格
/// 两个 `|` 之间的原文在顶层块中的范围。
pub(super) type LiveCell = (usize, usize, std::ops::Range<usize>);

/// [`Cx::raw_state`] 的结果：块不在光标所在的叶子块里、显示原文、或者原文已经显示过。
pub(super) enum RawState {
    Laid,
    Show,
    Skip,
    /// 光标所在的段落、标题：按排版显示，只显示光标接触到的标记。
    ///
    /// 规则见 `plinth_markdown::reveal`。当编辑期间拆出多个块时逐块保持排版；
    /// 引用首行前留下的空引用行在 `leading_blanks` 中占位；光标位于段落之后的空行上时，
    /// `trailing` 指向当前空行的块内字节起点。
    Reveal {
        leading_blanks: Vec<usize>,
        blocks: Vec<Block>,
        clean_blocks: Vec<Block>,
        caret: Option<usize>,
        trailing: Option<usize>,
    },
    /// 光标所在的分隔线，见 [`Cx::raw_rule`]。
    Rule,
}

/// 解析未追平时只定位光标所在的尾部空行，空段数量由编辑会话提供。
pub(super) fn trailing_blank(raw: &Raw) -> Option<usize> {
    let text = raw.block.get(raw.leaf.clone())?;
    let caret = raw.caret.saturating_sub(raw.leaf.start).min(text.len());
    let content = text.trim_end().len();
    let newline = text.get(content..caret)?.rfind('\n')?;
    Some(raw.leaf.start + content + newline + 1)
}

/// 返回最后一个非空白行的行尾（不含 `\r`/`\n`，保留该行末尾的空格与制表符）；
/// 若全是水平空白则保留到第一个换行符之前，使输入行尾空格时仍可正常排版并推动光标。
fn content_end(text: &str) -> usize {
    let trimmed = text.trim_end().len();
    let end = match text[trimmed..].find('\n') {
        Some(rel) => trimmed + rel,
        None => text.len(),
    };
    text[..end].trim_end_matches('\r').len()
}

pub(super) struct RevealedProse {
    pub leading_blanks: Vec<usize>,
    pub blocks: Vec<Block>,
    pub clean_blocks: Vec<Block>,
    pub caret: Option<usize>,
    pub trailing: Option<usize>,
    pub placed_preedit: bool,
}

fn may_contain_revealable_syntax(slice: &str) -> bool {
    slice.bytes().any(|b| {
        matches!(
            b,
            b'*' | b'_'
                | b'`'
                | b'~'
                | b'^'
                | b'='
                | b'['
                | b']'
                | b'$'
                | b'\\'
                | b'<'
                | b'&'
                | b'>'
                | b'#'
        )
    })
}

/// 紧接父项的空子项可能仍解析在上一段中。只拆出填字后能打断段落的标记，
/// 保留普通续行、代码缩进与非 1 起始的数字原文。两段沿用相同的正文与组字排版。
fn pending_child(raw: &Raw) -> Option<RevealedProse> {
    use plinth_markdown::list_syntax::parse_list_line;
    let text = raw
        .block
        .get(raw.leaf.clone())?
        .trim_end_matches(['\r', '\n']);
    let (before, row) = text.rsplit_once('\n')?;
    let child = parse_list_line(row)?;
    if child.task.is_some() || !child.rest.is_empty() || child.number().is_some_and(|n| n != 1) {
        return None;
    }
    let first = raw.block[..raw.leaf.start].rfind('\n').map_or(0, |n| n + 1);
    let parent = parse_list_line(raw.block[first..].lines().next()?)?;
    if parent.quote_depth != child.quote_depth
        || !(parent.content_col()..parent.content_col() + 4).contains(&child.indent_cols)
    {
        return None;
    }
    let start = raw.leaf.start + before.len() + 1;
    let mut tail = raw.clone();
    tail.leaf.start = start + child.editing_start();
    if raw.caret < tail.leaf.start {
        return None;
    }
    let mut head = raw.clone();
    head.leaf.end = start - 1;
    let mut result = reveal(&head);
    let body = reveal(&tail);
    result.placed_preedit = body.placed_preedit;
    result.caret = body.caret;
    result.blocks.push(Block::List(
        child.number(),
        vec![ListItem {
            meta: plinth_markdown::ListItemMeta::from_source(
                &raw.block,
                start + child.marker_start..raw.leaf.end,
            ),
            task: None,
            task_source: 0,
            blocks: body.blocks,
            blank_lines_before: 0,
            bare: false,
        }],
    ));
    Some(result)
}

/// 返回光标所在的段落、标题按当前原文生成的块列表（见 `plinth_markdown::reveal`）、
/// 未展开标记时的干净基准块列表、引用首行之前的空引用行起点、段落之后的空行起点，以及组字是否已排入该块。
pub(super) fn reveal(raw: &Raw) -> RevealedProse {
    let before = &raw.block[..raw.leaf.start];
    let prefix = before
        .rsplit(['\n', '\r'])
        .next()
        .unwrap_or_default()
        .trim_start_matches([' ', '\t']);
    // 列表续段已把结构缩进留在叶子外。重新拼上引用前缀会连同正文前的空格一起剥掉。
    let before_quote = prefix.starts_with('>')
        && !matches!(raw.block.as_bytes().get(raw.leaf.start), Some(b' ' | b'\t'))
        && prefix.bytes().all(|c| matches!(c, b'>' | b' ' | b'\t'))
        && !raw
            .block
            .get(raw.leaf.clone())
            .unwrap_or_default()
            .trim()
            .is_empty();
    let start = raw.leaf.start - if before_quote { prefix.len() } else { 0 };
    let text = raw.block.get(start..raw.leaf.end).unwrap_or_default();
    let mut leading_blanks = Vec::new();
    let mut body_rel = 0;
    while let Some(nl) = text[body_rel..].find('\n') {
        let line = text[body_rel..body_rel + nl].trim_end_matches('\r');
        let next_rel = body_rel + nl + 1;
        if quote_blank_prefix(line).is_none() || text[next_rel..].trim().is_empty() {
            break;
        }
        leading_blanks.push(start + body_rel);
        body_rel = next_rel;
    }
    let body_start = start + body_rel;
    let body_text = &text[body_rel..];
    let quote_body = body_text.trim_start_matches([' ', '\t', '>']);
    // A callout opener displayed at its own source position must keep its line.
    let alert = quote_body.lines().next().is_some_and(|line| {
        [
            "[!NOTE]",
            "[!TIP]",
            "[!IMPORTANT]",
            "[!WARNING]",
            "[!CAUTION]",
        ]
        .iter()
        .any(|kind| line.trim_end().eq_ignore_ascii_case(kind))
    });
    let leading_quote = body_text.trim_start_matches([' ', '\t']).starts_with('>')
        && !quote_body.trim().is_empty()
        && !alert;
    // 已作为开头空行排过的引用行早于正文起点，不能再用它截断正文或补一个尾行。
    let trailing_quote = raw
        .active_quote_blank()
        .filter(|(row, _, _)| *row >= body_start);
    let (content, trailing) = if let Some((row, _, _)) = trailing_quote {
        let mut first = row;
        for previous in raw.block[body_start..row].rsplit_terminator('\n') {
            if quote_blank_prefix(previous).is_none() {
                break;
            }
            first -= previous.len() + 1;
        }
        (content_end(&raw.block[body_start..first]), Some(row))
    } else {
        (content_end(body_text), trailing_blank(raw))
    };
    let at = raw.caret.checked_sub(body_start).filter(|&c| c <= content);
    let preedit = raw.preedit.as_deref().filter(|_| at.is_some());
    let mut blocks = if raw.hide_syntax {
        plinth_markdown::reveal::reveal_blocks_hidden(
            &body_text[..content],
            at,
            preedit,
            leading_quote,
            raw.parse_options,
        )
    } else {
        // 叶子之前的引用前缀已有竖线表示。光标进入前缀时仍可编辑它，
        // 在正文起点则保持收起，避免第一个缩进被消失的前缀抵消。
        let at_quote_body_start = before_quote && raw.caret == raw.leaf.start;
        plinth_markdown::reveal::reveal_blocks_with_quote_reveal(
            &body_text[..content],
            at,
            preedit,
            leading_quote,
            raw.parse_options,
            !(raw.in_callout || at_quote_body_start),
        )
    };
    for block in &mut blocks {
        match block {
            Block::Paragraph(inline) => {
                inline.source = if raw.hide_syntax && inline.map.is_empty() {
                    body_start + inline.source
                } else {
                    body_start
                };
            }
            Block::Heading(_, inline) => {
                inline.source = if inline.map.is_empty() {
                    body_start + inline.source
                } else {
                    body_start
                };
            }
            _ => {}
        }
    }
    if preedit.is_some()
        && let Some(selected) = raw.preedit_selection()
    {
        for block in &mut blocks {
            if let Block::Paragraph(inline) | Block::Heading(_, inline) = block {
                inline.hide_preedit_selection(raw.caret, selected);
            }
        }
    }
    let slice = &body_text[..content];
    let clean_blocks = if at.is_some()
        && (!raw.hide_syntax || preedit.is_some())
        && (preedit.is_some() || may_contain_revealable_syntax(slice))
    {
        let mut clean = plinth_markdown::reveal::reveal_blocks_hidden(
            slice,
            None,
            None,
            leading_quote,
            raw.parse_options,
        );
        for block in &mut clean {
            match block {
                Block::Paragraph(inline) | Block::Heading(_, inline) => {
                    inline.source = if inline.map.is_empty() {
                        body_start + inline.source
                    } else {
                        body_start
                    };
                }
                _ => {}
            }
        }
        clean
    } else {
        Vec::new()
    };
    RevealedProse {
        leading_blanks,
        blocks,
        clean_blocks,
        caret: at.map(|_| raw.caret),
        trailing,
        placed_preedit: preedit.is_some(),
    }
}

impl Cx<'_, '_> {
    /// `block` 是否在光标所在的叶子块里（按块里第一处有原文对照的位置判断）。
    pub(super) fn raw_state(&mut self, block: &Block, mermaid_enabled: bool) -> RawState {
        let Some(raw) = &mut self.raw else {
            return RawState::Laid;
        };
        // 空引用也只有一个行尾锚点。单独输入 > 时先显示原文，不提前画引用栏。
        let bare_quote = matches!(block, Block::Quote(None, _))
            && !raw.done
            && raw.leaf.end > 0
            && raw.block.trim_end_matches(['\r', '\n']).len() == raw.leaf.end
            && raw.block[..raw.leaf.end].bytes().all(|b| b == b'>');
        let start = match block {
            _ if bare_quote => {
                raw.leaf.start = 0;
                Some(0)
            }
            Block::Paragraph(inline) => (!inline.map.is_empty()).then_some(inline.source),
            Block::Heading(_, inline) => Some(inline.source),
            Block::Code { map, .. } => map.source(0),
            Block::Math(_, source) => Some(*source),
            Block::Rule(at) => *at,
            Block::Table(_, rows, _) => rows
                .iter()
                .flatten()
                .find(|cell| !cell.map.is_empty())
                .or_else(|| rows.iter().flatten().next())
                .map(|cell| cell.source),
            _ => None,
        };
        match start {
            Some(start) if raw.leaf.start <= start && start <= raw.parsed_end => {
                // 非正文抽屉类块（独立公式、Mermaid 图、Base 嵌入、HTML 块）点击时不自动展开源码。
                if raw.kind == RawKind::Html
                    || source_drawer::is_source_drawer_block(
                        block,
                        mermaid_enabled,
                        self.base_embeds.is_some(),
                    )
                {
                    let _ = std::mem::replace(&mut raw.done, true);
                    return RawState::Laid;
                }
                if std::mem::replace(&mut raw.done, true) {
                    // HTML 块生成的其余各块排在代码框下方，作为该块的渲染结果。
                    return match raw.kind {
                        RawKind::Html => RawState::Laid,
                        _ => RawState::Skip,
                    };
                }
                // 表格永远保持所见即所得排版，只在光标所在的单元格按需要展开行内标记；
                // 光标落在分隔行或结构微调期间也不退化为源码。
                if let Block::Table(_, rows, _) = block {
                    self.cell = self.live_cell(rows);
                    return RawState::Laid;
                }
                if (bare_quote
                    || matches!(
                        block,
                        Block::Paragraph(_) | Block::Heading(..) | Block::Code { fence: None, .. }
                    ))
                    && let Some(raw) = self.raw.as_ref().filter(|r| r.kind == RawKind::Prose)
                {
                    let revealed = pending_child(raw).unwrap_or_else(|| reveal(raw));
                    self.preedit |= revealed.placed_preedit;
                    return RawState::Reveal {
                        leading_blanks: revealed.leading_blanks,
                        blocks: revealed.blocks,
                        clean_blocks: revealed.clean_blocks,
                        caret: revealed.caret,
                        trailing: revealed.trailing,
                    };
                }
                if matches!(block, Block::Rule(_)) {
                    return RawState::Rule;
                }
                RawState::Show
            }
            _ => RawState::Laid,
        }
    }

    /// 排一个引用块开头留出的空 `> ` 行列表，保持每行的正文高度与基线以便光标落位。
    pub(super) fn leading_quote_blanks(
        &mut self,
        leading: &[usize],
        x: f32,
        y: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let metrics = self.body_line();
        let Some(raw) = self.raw.as_ref() else {
            return Flow::default();
        };
        let size = self.base;
        let line_h = metrics.height();
        let color = env.color;
        let mut top = y;
        let mut first_baseline = None;
        for &row_start in leading {
            let line = raw
                .block
                .get(row_start..)
                .and_then(|rest| rest.split('\n').next())
                .map(|s| s.trim_end_matches('\r'))
                .unwrap_or("");
            let prefix = quote_blank_prefix(line).unwrap_or(0);
            let source = u32::try_from(row_start + prefix).unwrap_or(0);
            let baseline = top + metrics.above;
            if first_baseline.is_none() {
                first_baseline = Some(baseline);
            }
            out.items.push(Item::Text {
                x,
                baseline,
                text: "".into(),
                font: FontKind::Body,
                faux: Faux::default(),
                size,
                color,
                span: Some(Span {
                    line: metrics,
                    rise: 0.0,
                    row_size: size,
                    preedit: false,
                    start: self.chars,
                    advances: Arc::new([]),
                    lead_shift: 0.0,
                    rtl: false,
                    source: Some(source),
                    jumps: None,
                    shaped: None,
                }),
            });
            self.text.push('\n');
            self.chars += 1;
            top += line_h;
        }
        Flow {
            height: top - y,
            first_baseline,
            first_marker_baseline: None,
        }
    }

    /// 返回光标所在的表格（`rows` 是解析出的各行）里光标所在的单元格。
    ///
    /// 按现在的原文切分（见 `plinth_markdown::cells`）；光标在表头下面那一行或列数尚未
    /// 对齐时返回 `None`，表格仍按所见即所得绘制而不退化为源码。
    pub(crate) fn live_cell(&self, rows: &[Vec<Inline>]) -> Option<LiveCell> {
        use plinth_markdown::cells;
        let raw = self.raw.as_ref()?;
        let text = raw.block.get(raw.leaf.clone())?;
        let caret = raw.caret.checked_sub(raw.leaf.start)?;
        let (r, c, segment) = cells::focused_cell(raw.parse_options, text, caret)?;
        rows.get(r)?.get(c)?;
        let start = raw.leaf.start;
        Some((r, c, start + segment.start..start + segment.end))
    }

    /// 排版光标所在叶子块的原文。
    ///
    /// 公式、mermaid 图和 HTML 的下方另外绘制渲染结果，编辑时可以直接查看效果。
    /// `$$` 与 `math` 代码块直接根据当前原文实时排版公式；HTML 等其它块沿用最近一次解析结果。
    pub fn raw_with_preview(
        &mut self,
        block: &Block,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let can_patch = env.depth == 0
            && x == 0.0
            && y == 0.0
            && out.items.is_empty()
            && self.raw.as_ref().is_some_and(|r| {
                matches!(&r.kind, RawKind::Fenced(lang) if !matches!(&**lang, "mermaid" | "latex" | "math" | "base"))
            });
        // 嵌套块不能增量更新，但应继承当前窗格的排版选项。
        let flow = self.raw_into(x, y, width, can_patch, out);
        let boxed = self
            .raw
            .as_ref()
            .is_some_and(|r| matches!(r.kind, RawKind::Fenced(_) | RawKind::Html));
        let gap = (self.base * 0.75).round();
        // 代码框自带底色，与下方的渲染结果之间不再绘制分隔线。
        let below = if boxed {
            y + flow.height + gap
        } else {
            y + flow.height + gap * 2.0 + 1.0
        };
        let is_live_math = matches!(block, Block::Math(..))
            || self.raw.as_ref().is_some_and(
                |r| matches!(&r.kind, RawKind::Fenced(lang) if matches!(&**lang, "latex" | "math")),
            );
        let live_tex = if is_live_math {
            self.raw.as_ref().and_then(live_math_tex)
        } else {
            None
        };
        let html = self.raw.as_ref().is_some_and(|r| r.kind == RawKind::Html);
        let is_live_base = self.base_embeds.is_some()
            && self.raw.as_ref().is_some_and(
                |r| matches!(&r.kind, RawKind::Fenced(lang) if lang.eq_ignore_ascii_case("base")),
            );
        let first = out.items.len() as u32;
        let preview = if let Some((tex, source)) = live_tex {
            (!tex.trim().is_empty()).then(|| {
                let saved = self.raw.take();
                let flow = self.math_block(&tex, source, x, below, width, env, out);
                self.raw = saved;
                flow
            })
        } else if is_live_base {
            let yaml = self
                .raw
                .as_ref()
                .and_then(live_fenced_body)
                .unwrap_or_default();
            let saved = self.raw.take();
            let flow = self.base_embed_inline(&yaml, x, below, width, out);
            self.raw = saved;
            flow
        } else {
            match block {
                Block::Math(..) => self.preview(block, x, below, width, env, out),
                Block::Code {
                    lang, text, fence, ..
                } if out.options.mermaid_enabled && lang == "mermaid" => self.diagram(
                    text,
                    fence.and_then(|f| u32::try_from(f).ok()),
                    (x, below),
                    width,
                    env,
                    out,
                ),
                Block::Code { lang, text, .. } if lang.eq_ignore_ascii_case("base") => {
                    let saved = self.raw.take();
                    let flow = self.base_embed_inline(text, x, below, width, out);
                    self.raw = saved;
                    flow
                }
                _ if html => self.preview(block, x, below, width, env, out),
                _ => None,
            }
        };
        let Some(preview) = preview.filter(|p| p.height > 0.0) else {
            return flow;
        };
        out.preview = Some((first, below));
        if !boxed {
            // 原文与渲染结果之间绘制一条细分隔线。
            out.items.push(Item::Fill {
                rect: Rect::new(x, y + flow.height + gap, width, 1.0),
                color: self.colors.border,
                radius: 0.0,
            });
        }
        Flow {
            height: below + preview.height - y,
            first_baseline: flow.first_baseline,
            first_marker_baseline: flow.first_marker_baseline,
        }
    }

    /// 在 `(x, y)` 处按排版显示 `block`（不显示原文），作为原文下方的渲染结果。
    pub(super) fn preview(
        &mut self,
        block: &Block,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Option<Flow> {
        let raw = self.raw.take();
        let flow = self.block(block, x, y, width, env, out);
        self.raw = raw;
        Some(flow)
    }

    /// 排版光标所在叶子块的原文（见 [`Raw`]）。
    ///
    /// 代码、公式、HTML 放入代码框（见 `Cx::raw_box_into`）；其余块使用等宽字体并按 Markdown 着色，
    /// 保留原有换行，过长时在字符之间折行。每段文字的原文位置即其在原文中的位置。
    pub(super) fn raw_into(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        record_patch: bool,
        out: &mut Out,
    ) -> Flow {
        let Some(raw) = &self.raw else {
            return Flow::default();
        };
        match &raw.kind {
            RawKind::Fenced(lang) => {
                let lang = lang.clone();
                return self.raw_box_into(&lang, x, y, width, record_patch, out);
            }
            RawKind::Html => return self.raw_box_into("html", x, y, width, false, out),
            RawKind::Prose | RawKind::Plain => {}
        }
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let text = block.get(leaf.clone()).unwrap_or_default();
        let size = self.base * self.style.code_scale;
        let line_h = (size * self.style.code_line_height).round();
        let m = self.fonts.metrics(FontKind::Mono, size);
        let row = Row {
            room: width.max(size),
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let language = plinth_syntax::find("markdown");
        let mut state = plinth_syntax::LineState::default();
        let (mut top, mut first_baseline) = (y, None);
        let mut start = leaf.start;
        for line in text.split('\n') {
            let source = u32::try_from(start).unwrap_or(0);
            start += line.len() + 1;
            let piece = self.code_piece(line, source, "markdown", language, &mut state, row);
            first_baseline.get_or_insert(top + piece.first_baseline.unwrap_or(0.0));
            self.paste(&piece, x, top, source, &mut out.items);
            top += piece.height;
        }
        Flow {
            height: top - y,
            first_baseline,
            first_marker_baseline: None,
        }
    }

    /// 排版光标所在的分隔线：原文（`---`）以次要色写在左侧，分隔线从原文之后画到右边缘。
    ///
    /// 键入第三个符号时沿用正文行高，横线在编辑行中垂直居中。移出后恢复主题分隔线高度。
    pub(super) fn raw_rule(&mut self, x: f32, y: f32, width: f32, env: Env, out: &mut Out) -> Flow {
        let h = self.style.hr_height;
        let flow = Flow {
            height: h,
            ..Flow::default()
        };
        let Some(raw) = &self.raw else {
            return flow;
        };
        let typing = raw.typing_rule;
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let text = block.get(leaf.clone()).unwrap_or_default();
        let mut leading = Vec::new();
        let mut body_rel = 0;
        while let Some(nl) = text[body_rel..].find('\n') {
            let candidate = text[body_rel..body_rel + nl].trim_end_matches('\r');
            let next_rel = body_rel + nl + 1;
            if quote_blank_prefix(candidate).is_none() || text[next_rel..].trim().is_empty() {
                break;
            }
            leading.push(leaf.start + body_rel);
            body_rel = next_rel;
        }
        let lead = if leading.is_empty() {
            Flow::default()
        } else {
            self.leading_quote_blanks(&leading, x, y, env, out)
        };
        let rule_y = y + lead.height;
        let line = text[body_rel..]
            .split('\n')
            .next()
            .unwrap_or_default()
            .trim_end_matches('\r');
        let size = self.base * self.style.code_scale;
        let (line_h, body_baseline) = if typing {
            let body = self.body_line();
            let height = body.height().max(h);
            (height, Some(body.above + (height - body.height()) / 2.))
        } else {
            ((size * self.style.code_line_height).round(), None)
        };
        let m = self.fonts.metrics(FontKind::Mono, size);
        let row = Row {
            room: width.max(size),
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let language = plinth_syntax::find("markdown");
        let mut state = plinth_syntax::LineState::default();
        let source = u32::try_from(leaf.start + body_rel).unwrap_or(0);
        let piece = self.code_piece(line, source, "markdown", language, &mut state, row);
        let first = out.items.len();
        // 仅移入已有分隔线时，原文字形在上下边距之间居中，不撑开后文。
        let height = if typing { piece.height } else { h };
        let text_y = rule_y + (height - piece.height) / 2.;
        self.paste(&piece, x, text_y, source, &mut out.items);
        let mut right = x;
        for item in &mut out.items[first..] {
            right = right.max(item.span_x().1);
            if let Item::Text { color, span, .. } = item {
                *color = self.colors.muted;
                // 保留等宽字形，光标和选区沿用输入前的正文基线与字号。
                // 只调整本次排版的副本，缓存里的代码行仍使用自己的行框。
                if let (Some(above), Some(span)) = (body_baseline, span) {
                    span.rise = above - span.line.above;
                    span.row_size = self.base;
                }
            }
        }
        let gap = (self.base * 0.6).round();
        if right + gap < x + width {
            out.items.push(Item::Fill {
                rect: Rect::new(
                    right + gap,
                    rule_y + (height - h) / 2.,
                    x + width - right - gap,
                    h,
                ),
                color: self.colors.border,
                radius: 0.0,
            });
        }
        Flow {
            height: lead.height + height,
            first_baseline: lead.first_baseline,
            first_marker_baseline: None,
        }
    }

    /// 将光标所在的代码、公式或 HTML 块的原文放入代码框，内容按 `lang` 着色。
    ///
    /// 代码框的底色、边距、字号与排版后的代码块相同；框后光标所在的空行排在框外。围栏行只在
    /// 光标位于其上时显示，并以较淡的颜色绘制。因此点击进入代码块时外观不变、文字不移动；
    /// 用 ←→ 移出内容首尾时显示围栏，可以修改语言标识。
    pub(super) fn raw_box_into(
        &mut self,
        lang: &str,
        x: f32,
        y: f32,
        width: f32,
        record_patch: bool,
        out: &mut Out,
    ) -> Flow {
        let Some(raw) = &self.raw else {
            return Flow::default();
        };
        let (block, leaf) = (Arc::clone(&raw.block), raw.leaf.clone());
        let fenced = matches!(raw.kind, RawKind::Fenced(_));
        let text = block.get(leaf.clone()).unwrap_or_default();
        let pad = self.base;
        let size = self.base * self.style.code_scale;
        let m = self.fonts.metrics(FontKind::Mono, size);
        let show_numbers = self.line_numbers && fenced && !matches!(lang, "latex" | "math");
        let depth = if fenced { raw.quote_depth } else { 0 };
        // 列表标记和开围栏前的缩进属于 Markdown 容器。原文可能刚改过，
        // 以当前开围栏的列数为上限，不能把代码自身的缩进一起 trim 掉。
        let quote = |line: &str| plinth_markdown::line_prefix::quote_prefix_bytes(line, depth);
        let indent = if fenced {
            let before = block
                .get(..leaf.start)
                .unwrap_or_default()
                .rsplit('\n')
                .next()
                .unwrap_or_default();
            let spaces = text.len() - text.trim_start_matches(' ').len();
            plinth_markdown::line_prefix::indent_columns(&before[quote(before)..]) + spaces
        } else {
            0
        };
        let prefix = |line: &str| {
            let mut skip = quote(line);
            let mut col = 0;
            for b in line[skip..].bytes().take(indent) {
                let next = match b {
                    b' ' => col + 1,
                    b'\t' => col + 4 - col % 4,
                    _ => break,
                };
                if next > indent {
                    break;
                }
                col = next;
                skip += 1;
            }
            skip
        };
        let trimmed = text.trim_end();
        let closes = code_fence(text);
        let has_close = fenced
            && trimmed.rsplit_once('\n').is_some_and(|(_, last)| {
                let last = &last[prefix(last)..];
                match &closes {
                    Some(matches) => matches(last),
                    None => is_fence(last),
                }
            });
        // 未闭合围栏的末尾空格和换行仍是代码，交给等宽行排版，避免在框外再排正文空行。
        let (text, trailing) = if fenced && closes.is_some() && !has_close {
            (text, None)
        } else {
            (trimmed, trailing_blank(raw))
        };
        let count = text.split('\n').count();
        let body_lines = if fenced && count > 1 {
            count.saturating_sub(1 + usize::from(has_close)).max(1)
        } else {
            count.max(1)
        };
        let gutter = if show_numbers {
            (body_lines.to_string().len() + 1) as f32 * m.cell
        } else {
            0.0
        };
        let code_x = x + pad + gutter;
        let line_h = (size * self.style.code_line_height).round();
        let row = Row {
            room: (width - pad * 2.0 - gutter).max(size),
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let (outer_pad_y, fence_slot) = code::code_vertical_pads(pad, line_h, fenced);
        let language = plinth_syntax::resolve_fence(lang);
        let mut state = plinth_syntax::LineState::default();
        let bg_at = out.items.len();
        // 先占位底色矩形，避免排完数万行后 `Vec::insert(0, ...)` 整体搬移所有项。
        out.items.push(Item::Fill {
            rect: Rect::new(x, y, width, 0.0),
            color: self.colors.code_block,
            radius: self.style.code_radius,
        });
        let has_tools = fenced && !matches!(lang, "mermaid" | "latex");
        let first_row = y + outer_pad_y;
        let (mut top, mut first_baseline) = (first_row, None);
        let mut body_top: Option<f32> = None;
        let mut body_bottom: Option<f32> = None;
        let mut start = leaf.start;
        let record = record_patch
            && self.style.code == plinth_theme::CodeStyle::Flat
            && self.colors.elements.code_border.is_none()
            && has_tools
            && has_close
            && indent == 0
            && count >= block::HUGE_CODE_LINES
            && trailing.is_none();
        let mut line_spans = if record {
            Vec::with_capacity(count)
        } else {
            Vec::new()
        };
        let hide_fence = raw.hide_syntax;
        let mut body_line_num: u32 = 0;
        let number_color = self.colors.muted.alpha(self.colors.muted.a * 0.6);
        for (i, line) in text.split('\n').enumerate() {
            // 引用标记属于外层，不参与代码着色。光标和源码范围仍以未剥离的原行为准。
            let skip = if i == 0 { 0 } else { prefix(line) };
            let source = u32::try_from(start + skip).unwrap_or(0);
            let source_end = u32::try_from(start + line.len()).unwrap_or(0);
            start += line.len() + 1;
            let line = line[skip..].trim_end_matches('\r');
            let fence = fenced && count > 1 && (i == 0 || (i + 1 == count && has_close));
            let body_line = if fence {
                0
            } else {
                body_line_num += 1;
                body_line_num
            };
            let line_top = top;
            let item_start = out.items.len() as u32;
            let tb_start = self.text.len();
            let ch_start = self.chars;
            if fence && hide_fence {
                let slot_h = if fenced { line_h } else { 0.0 };
                top += slot_h;
                if record {
                    line_spans.push(block::CodeLineSpan {
                        items: item_start..item_start,
                        text_bytes: tb_start..tb_start,
                        chars: ch_start..ch_start,
                        source_start: source,
                        source_end,
                        top: line_top,
                        height: slot_h,
                        end_state: state,
                        fence,
                        shown: false,
                        body_line,
                    });
                }
                continue;
            }
            let (line_height, line_first_baseline) = if fence {
                let fence_row = if i == 0 && has_tools {
                    Row {
                        room: (row.room - 34.0).max(row.size),
                        ..row
                    }
                } else {
                    row
                };
                let flow =
                    self.layout_fence_line(line, source, fence_row, code_x, top, &mut out.items);
                first_baseline.get_or_insert(top + flow.first_baseline.unwrap_or(0.0));
                (flow.height, flow.first_baseline)
            } else {
                let piece = self.code_piece(line, source, lang, language, &mut state, row);
                let baseline = top + piece.first_baseline.unwrap_or(0.0);
                first_baseline.get_or_insert(baseline);
                body_top.get_or_insert(line_top);
                body_bottom = Some(line_top + piece.height);
                if show_numbers && body_line > 0 {
                    let number = body_line.to_string();
                    let w = number.len() as f32 * m.cell;
                    out.items.push(Item::Text {
                        x: code_x - m.cell - w,
                        baseline,
                        text: number.into(),
                        font: FontKind::Mono,
                        faux: Faux::default(),
                        size,
                        color: number_color,
                        span: None,
                    });
                }
                self.paste(&piece, code_x, top, source, &mut out.items);
                (piece.height, piece.first_baseline)
            };
            let _ = line_first_baseline;
            top += line_height;
            if record {
                line_spans.push(block::CodeLineSpan {
                    items: item_start..out.items.len() as u32,
                    text_bytes: tb_start..self.text.len(),
                    chars: ch_start..self.chars,
                    source_start: source,
                    source_end,
                    top: line_top,
                    height: line_height,
                    end_state: state,
                    fence,
                    shown: true,
                    body_line,
                });
            }
        }
        let divider_item = if show_numbers {
            let divider = code_x - m.cell * 0.5;
            let idx = out.items.len() as u32;
            let d_top = body_top.unwrap_or(first_row);
            let d_bottom = body_bottom.unwrap_or(top);
            out.items.push(Item::path(
                vec![Stroke::Line(divider, d_top, divider, d_bottom)],
                1.0,
                self.colors.border,
            ));
            Some(idx)
        } else {
            None
        };
        let bottom_fence = if fenced && !has_close {
            fence_slot
        } else {
            0.0
        };
        let height = top + bottom_fence + outer_pad_y - y;
        let rect = Rect::new(x, y, width, height);
        out.items[bg_at] = Item::Fill {
            rect,
            color: self.colors.code_block,
            radius: self.style.code_radius,
        };
        // 代码块在编辑时同样显示复制按钮，复制围栏之间的代码（直接按字节切片，避免拷贝整块行表）。
        let mut code_item = None;
        if has_tools {
            let body = if depth == 0 && indent == 0 {
                block::fenced_body(text).into()
            } else {
                text.split('\n')
                    .skip(1)
                    .take(count.saturating_sub(1 + usize::from(has_close)))
                    .map(|line| &line[prefix(line)..])
                    .collect::<Vec<_>>()
                    .join("\n")
                    .into()
            };
            code_item = Some(out.items.len() as u32);
            out.items.push(Item::Code {
                rect,
                text: body,
                lang: lang.into(),
                fence: Some(u32::try_from(leaf.start).unwrap_or(0)),
                diagram: false,
                editing: true,
                label_width: 0.0,
                slot_cy: outer_pad_y + line_h * 0.5,
            });
        }
        self.code_border(Rect::new(x, y, width, height), &mut out.items);
        if record {
            out.patch = Some(Box::new(block::PatchIndex::CodeBox(block::CodeBoxPatch {
                lang: lang.into(),
                width,
                code_x,
                show_numbers,
                cell: m.cell,
                number_size: size,
                number_color,
                row,
                bg_item: bg_at as u32,
                divider_item,
                code_item,
                lines: line_spans,
                raw_len: text.len(),
                leaf_start: leaf.start,
            })));
        }
        let extra = self.blank_line(trailing, x, y + height, width, out);
        Flow {
            height: height + extra,
            first_baseline,
            first_marker_baseline: None,
        }
    }
}
