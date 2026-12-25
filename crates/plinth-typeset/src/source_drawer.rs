//! 统一源码抽屉与块级悬停操作目标（数学公式、Mermaid 图、Callout、图片、表格、折叠块、HTML、Base）。

use super::*;

/// 源码抽屉所覆盖的 Markdown / 嵌入块类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceBlockKind {
    /// 独立数学公式（`$$...$$`、`\[...\]`、```` ```math ````、```` ```latex ````）。
    Math,
    /// Mermaid 图表（```` ```mermaid ````）。
    Mermaid,
    /// Callout 提示块（`> [!NOTE]` 等；普通 `>` 引用不包含在内）。
    Callout,
    /// 图片（`![]()`、`![[...]]`、`<img>`、`<picture>`）。
    Image,
    /// 表格（`| a | b |`）。
    Table,
    /// `<details>` 折叠块（不含 YAML 属性面板）。
    Details,
    /// 原始 HTML 块。
    Html,
    /// 嵌入的 Base 块（```` ```base ```` 或 `![[...base]]`）。
    Base,
}

impl SourceBlockKind {
    /// 展开时保留预览上沿，在下方编辑源码。
    pub const fn preview_first(self) -> bool {
        matches!(self, Self::Math | Self::Mermaid | Self::Image | Self::Table)
    }

    /// 该类型是否提供「放大预览」按钮（仅 Mermaid 与图片）。
    pub const fn has_preview_zoom(self) -> bool {
        matches!(self, Self::Mermaid | Self::Image)
    }

    /// 该类型是否需要在悬停时绘制柔和外框（仅 Mermaid 与图片）。
    pub const fn has_hover_outline(self) -> bool {
        matches!(self, Self::Mermaid | Self::Image)
    }

    /// 该类型是否提供上下/左右分栏排布切换（仅 Mermaid）。
    pub const fn supports_split_layout(self) -> bool {
        matches!(self, Self::Mermaid)
    }
}

/// 源码抽屉与实时预览的排布模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SourceDrawerLayout {
    /// 上下分栏（预览在上、源码在下，或源码在上、预览在下）。
    #[default]
    Stacked,
    /// 左右分栏（源码在左、预览在右）。
    SideBySide,
}

/// 宿主传入排版管线的活动源码抽屉状态（文档字节范围与排布参数）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveSourceDrawer {
    /// 抽屉对应的文档 UTF-8 字节范围。
    pub range: std::ops::Range<usize>,
    /// 块类型。
    pub kind: SourceBlockKind,
    /// 排布模式。
    pub layout: SourceDrawerLayout,
    /// 展开抽屉期间固定的长 Mermaid 图开合标识，避免输入时哈希变化导致自动收起。
    pub mermaid_toggle_id: Option<u64>,
    /// 编辑 Mermaid 出错时保留显示的最近一次有效源码。
    pub fallback_mermaid: Option<Arc<str>>,
}

/// 传入 `plinth-typeset` 的当前打开源码抽屉描述。
#[derive(Clone)]
pub struct SourceDrawerInput {
    /// 所属顶层块当前的完整原文（直接取自 `rope`）。
    pub block_text: Arc<str>,
    /// 抽屉对应的字节范围（相对顶层块起点）。
    pub rel_range: std::ops::Range<usize>,
    /// 块类型，决定源码着色语言与围栏识别。
    pub kind: SourceBlockKind,
    /// 源码抽屉与预览的排布模式（上下分栏或左右分栏）。
    pub layout: SourceDrawerLayout,
    /// 展开抽屉期间固定的长 Mermaid 图开合标识。
    pub mermaid_toggle_id: Option<u64>,
    /// 编辑 Mermaid 出错时保留显示的最近一次有效源码。
    pub fallback_mermaid: Option<Arc<str>>,
    /// 解析实时预览使用的语法开关。
    pub parse_options: plinth_markdown::ParseOptions,
}

/// 排版阶段输出的块级源码按钮 / 抽屉命中目标（坐标相对顶层块左上角）。
#[derive(Clone, Debug)]
pub struct SourceTarget {
    /// 闭合态为渲染块本身；展开态为源码抽屉框。
    pub rect: Rect,
    /// 展开态时实时渲染预览的区域（供 Mermaid / 图片在预览上仍可操作）。
    pub preview_rect: Option<Rect>,
    /// 相对顶层块起点的源码字节范围；`0..u32::MAX` 表示整个顶层块。
    pub rel_range: std::ops::Range<u32>,
    /// 块类型。
    pub kind: SourceBlockKind,
    /// 源码抽屉是否当前处于打开状态。
    pub drawer_open: bool,
    /// 用于 `[复制]`（或 Mermaid 放大查看）的源码文本。
    pub text: Arc<str>,
    /// 当前生效的长 Mermaid 图开合标识（展开抽屉期间可能固定为打开时的 ID）。
    pub toggle_id: Option<u64>,
    /// 按当前源码内容计算出的规范长 Mermaid 图开合标识，用于关闭抽屉时迁移状态。
    pub canonical_toggle_id: Option<u64>,
    /// 当前实时预览成功解析出的有效 Mermaid 源码。
    pub valid_mermaid: Option<Arc<str>>,
    /// 原 Mermaid 块已被替换为非 Mermaid 内容，应清除回退预览缓存。
    pub clear_fallback_mermaid: bool,
}

/// 展开态源码抽屉右上角 `[复制]` + `[×]` 按钮区预留的宽度（逻辑像素）。
pub const DRAWER_TOOLS_W: f32 = 66.0;
/// 展开态 Mermaid 源码抽屉右上角 `[分栏]` + `[复制]` + `[×]` 按钮区预留的宽度（逻辑像素）。
pub const DRAWER_TOOLS_W_THREE: f32 = 96.0;
/// 展开态源码抽屉右上角 `[复制]` + `[×]` 按钮区预留的高度（逻辑像素）。
pub const DRAWER_TOOLS_H: f32 = 30.0;
/// 左右分栏模式生效所需的最小可用宽度（逻辑像素）。
const SIDE_BY_SIDE_MIN_WIDTH: f32 = 360.0;

/// 识别围栏/数学定界行，返回 `(mark_end_byte, is_open_or_close_info)`。
///
/// 例如 `"```rust"` 返回 `Some((3, true))`；`"```"` 返回 `Some((3, false))`；`"$$"` 返回 `Some((2, false))`。
pub(super) fn fence_mark_end(line: &str) -> Option<(usize, bool)> {
    let trimmed_start = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[trimmed_start..];
    if let Some(mark) = rest.chars().next().filter(|&c| matches!(c, '`' | '~')) {
        let n = rest.chars().take_while(|&c| c == mark).count();
        if n >= 3 {
            let after = &rest[n..];
            return Some((trimmed_start + n, !after.trim().is_empty()));
        }
    }
    if let Some(after) = rest.strip_prefix("$$") {
        return Some((trimmed_start + 2, !after.trim().is_empty()));
    }
    if let Some(after) = rest
        .strip_prefix("\\[")
        .or_else(|| rest.strip_prefix("\\]"))
    {
        return Some((trimmed_start + 2, !after.trim().is_empty()));
    }
    None
}

/// 按 UTF-8 字符边界向上/向下夹紧字节偏移。
fn clamp_char_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// 顶层块是否属于「点击不展开源码，改由源码抽屉编辑」的非正文类型。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(super) fn is_source_drawer_block(
    block: &Block,
    mermaid_enabled: bool,
    has_base_embeds: bool,
) -> bool {
    match block {
        Block::Math(..) => true,
        Block::Code { lang, text, .. } => {
            (mermaid_enabled && lang == "mermaid" && diagram::is_supported(text))
                || (has_base_embeds && lang.eq_ignore_ascii_case("base"))
        }
        Block::Paragraph(inline) => {
            has_base_embeds
                && inline.images.len() == 1
                && inline.text.trim() == "\u{FFFC}"
                && plinth_markdown::base::parse_base_embed_url(&inline.images[0].url).is_some()
        }
        _ => false,
    }
}

/// 判断一个未命中的 `Raw` 叶子是否属于应该由抽屉而非 `raw_with_preview` 接管的非正文块。
pub(super) fn raw_is_drawer_managed(raw: &Raw, options: BlockLayoutOptions) -> bool {
    match &raw.kind {
        RawKind::Html => true,
        RawKind::Fenced(lang) => {
            matches!(lang.as_ref(), "latex" | "math")
                || lang.eq_ignore_ascii_case("base")
                || (options.mermaid_enabled && lang.as_ref() == "mermaid")
        }
        RawKind::Plain | RawKind::Prose => false,
    }
}

/// 为抽屉内源码选择语法高亮语言，并决定是否将首尾行作为围栏行处理。
fn drawer_language(kind: SourceBlockKind, text: &str) -> (&'static str, bool) {
    let trimmed = text.trim_start();
    // 提升到外层容器（引用 / 列表）的抽屉统一按 Markdown 高亮。
    let has_list_prefix =
        trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") || {
            let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
            digits > 0
                && trimmed
                    .get(digits..)
                    .is_some_and(|rest| rest.starts_with(". ") || rest.starts_with(") "))
        };
    if trimmed.starts_with('>') || has_list_prefix {
        return ("markdown", false);
    }
    match kind {
        SourceBlockKind::Math => {
            let first = trimmed.lines().next().unwrap_or_default().trim_start();
            let fenced = first.starts_with("```")
                || first.starts_with("~~~")
                || first.starts_with("$$")
                || first.starts_with("\\[");
            ("latex", fenced)
        }
        SourceBlockKind::Mermaid => {
            let first = trimmed.lines().next().unwrap_or_default().trim_start();
            let fenced = first.starts_with("```") || first.starts_with("~~~");
            ("mermaid", fenced)
        }
        SourceBlockKind::Base => {
            let first = trimmed.lines().next().unwrap_or_default().trim_start();
            if first.starts_with("```") || first.starts_with("~~~") {
                ("yaml", true)
            } else {
                ("markdown", false)
            }
        }
        SourceBlockKind::Details | SourceBlockKind::Html => ("html", false),
        SourceBlockKind::Callout | SourceBlockKind::Table | SourceBlockKind::Image => {
            if trimmed.starts_with('<') {
                ("html", false)
            } else {
                ("markdown", false)
            }
        }
    }
}

enum MermaidPreviewState<'a> {
    Valid(&'a str),
    InvalidEditing(&'a str),
    Replaced,
}

fn find_code_blocks<'a>(blocks: &'a [Block], out: &mut Vec<(&'a str, &'a str)>) {
    for block in blocks {
        match block {
            Block::Code { lang, text, .. } => out.push((lang.as_str(), text.as_str())),
            Block::Quote(_, inner)
            | Block::Footnote(_, inner)
            | Block::Details { blocks: inner, .. } => find_code_blocks(inner, out),
            Block::List(_, items) => {
                for item in items {
                    find_code_blocks(&item.blocks, out);
                }
            }
            _ => {}
        }
    }
}

fn has_code_fence_line(full: &str) -> bool {
    full.lines().any(|line| {
        let mut rest = line;
        loop {
            let trimmed = rest.trim_start_matches([' ', '\t']);
            if let Some(after) = trimmed.strip_prefix('>') {
                rest = after;
                continue;
            }
            if let Some(after) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
                .or_else(|| trimmed.strip_prefix("+ "))
            {
                rest = after;
                continue;
            }
            let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0
                && let Some(after) = trimmed
                    .get(digits..)
                    .and_then(|s| s.strip_prefix(". ").or_else(|| s.strip_prefix(") ")))
            {
                rest = after;
                continue;
            }
            rest = trimmed;
            break;
        }
        rest.starts_with("```") || rest.starts_with("~~~")
    })
}

fn inspect_mermaid_preview<'a>(full: &str, blocks: &'a [Block]) -> MermaidPreviewState<'a> {
    let mut codes = Vec::new();
    find_code_blocks(blocks, &mut codes);
    if codes.len() == 1 && codes[0].0 == "mermaid" && diagram::is_supported(codes[0].1) {
        return MermaidPreviewState::Valid(codes[0].1);
    }
    if has_code_fence_line(full) {
        if codes.is_empty() {
            return MermaidPreviewState::InvalidEditing("");
        }
        if codes.len() == 1 {
            let (lang, text) = codes[0];
            let lang_low = lang.to_ascii_lowercase();
            if lang_low.is_empty() || "mermaid".starts_with(&lang_low) || lang_low == "mermaid" {
                return MermaidPreviewState::InvalidEditing(text);
            }
        }
    }
    MermaidPreviewState::Replaced
}

fn count_mermaid_blocks(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            Block::Code { lang, .. } if lang == "mermaid" => 1,
            Block::Quote(_, inner)
            | Block::Footnote(_, inner)
            | Block::Details { blocks: inner, .. } => count_mermaid_blocks(inner),
            Block::List(_, items) => items
                .iter()
                .map(|item| count_mermaid_blocks(&item.blocks))
                .sum(),
            _ => 0,
        })
        .sum()
}

impl Cx<'_, '_> {
    /// 记录一个可触发源码抽屉的渲染目标。
    pub(super) fn push_source_target(
        &self,
        out: &mut Out,
        rect: Rect,
        rel_range: std::ops::Range<u32>,
        kind: SourceBlockKind,
        text: Arc<str>,
    ) {
        if self.in_property_panel || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        out.source_targets.push(SourceTarget {
            rect,
            preview_rect: None,
            rel_range,
            kind,
            drawer_open: false,
            text,
            toggle_id: None,
            canonical_toggle_id: None,
            valid_mermaid: None,
            clear_fallback_mermaid: false,
        });
    }

    /// 按「定界符 `muted` + 语言名 `TokenKind::Type` + 其余属性 `muted`」排一行围栏标记。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn layout_fence_line(
        &mut self,
        line: &str,
        source: u32,
        row: Row,
        x: f32,
        y: f32,
        out: &mut Vec<Item>,
    ) -> Flow {
        let chars: Vec<char> = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let widths = self
            .fonts
            .advances_faux(FontKind::Mono, Faux::default(), row.size, &chars);
        let mark_end = fence_mark_end(line).map_or(line.len(), |(end, _)| end);
        let (lang_start, lang_end) = {
            let after = &line[mark_end..];
            let lead = after.len() - after.trim_start_matches([' ', '\t']).len();
            let s = mark_end + lead;
            let e = line[s..]
                .find(|c: char| c.is_whitespace() || c == ',' || c == '{')
                .map_or(line.len(), |off| s + off);
            (s, e)
        };
        let muted = self.colors.muted;
        let lang_color = (self.token)(TokenKind::Type);
        let mut top = y;
        let mut pen = 0.0f32;
        let mut first_baseline = None;
        let mut run_text = String::new();
        let mut run_adv = Vec::new();
        let mut run_color = muted;
        let mut run_start = self.chars;
        let mut run_source = source;
        let mut byte = 0usize;
        let flush = |out: &mut Vec<Item>,
                     top: f32,
                     pen_x: f32,
                     run_text: &mut String,
                     run_adv: &mut Vec<f32>,
                     run_color: Color,
                     run_start: usize,
                     run_source: u32| {
            if run_text.is_empty() {
                return;
            }
            let baseline = top + row.line().above;
            out.push(Item::Text {
                x: x + pen_x,
                baseline,
                text: std::mem::take(run_text).into(),
                font: FontKind::Mono,
                faux: Faux::default(),
                size: row.size,
                color: run_color,
                span: Some(Span {
                    line: row.line(),
                    rise: 0.0,
                    row_size: row.size,
                    preedit: false,
                    start: run_start,
                    advances: std::mem::take(run_adv).into(),
                    lead_shift: 0.0,
                    rtl: false,
                    source: Some(run_source),
                    jumps: None,
                    shaped: None,
                }),
            });
        };
        let mut run_x = 0.0f32;
        for (i, &c) in chars.iter().enumerate() {
            let color = if byte >= lang_start && byte < lang_end {
                lang_color
            } else {
                muted
            };
            let w = widths[i];
            if pen + w > row.room && pen > 0.0 && !run_text.is_empty() {
                flush(
                    out,
                    top,
                    run_x,
                    &mut run_text,
                    &mut run_adv,
                    run_color,
                    run_start,
                    run_source,
                );
                first_baseline.get_or_insert(top + row.line().above);
                top += row.line_h;
                pen = 0.0;
                run_x = 0.0;
                run_start = self.chars;
                run_source = source + byte as u32;
                run_color = color;
            } else if !run_text.is_empty() && color != run_color {
                flush(
                    out,
                    top,
                    run_x,
                    &mut run_text,
                    &mut run_adv,
                    run_color,
                    run_start,
                    run_source,
                );
                run_x = pen;
                run_start = self.chars;
                run_source = source + byte as u32;
                run_color = color;
            } else if run_text.is_empty() {
                run_x = pen;
                run_start = self.chars;
                run_source = source + byte as u32;
                run_color = color;
            }
            byte += c.len_utf8();
            run_text.push(c);
            run_adv.push(w);
            self.text.push(c);
            self.chars += 1;
            pen += w;
        }
        let baseline = top + row.line().above;
        first_baseline.get_or_insert(baseline);
        flush(
            out,
            top,
            run_x,
            &mut run_text,
            &mut run_adv,
            run_color,
            run_start,
            run_source,
        );
        self.end_paragraph();
        Flow {
            height: top + row.line_h - y,
            first_baseline,
            first_marker_baseline: None,
        }
    }

    /// 源码框只排指定范围，摆放位置由外层的预览或图片所在段落决定。
    fn drawer_box(
        &mut self,
        drawer: &SourceDrawerInput,
        caret: Option<usize>,
        (x, y, drawer_w): (f32, f32, f32),
        out: &mut Out,
    ) -> (SourceTarget, Option<f32>) {
        let full = &drawer.block_text;
        let rs = clamp_char_boundary(full, drawer.rel_range.start);
        let re = clamp_char_boundary(full, drawer.rel_range.end).max(rs);
        let raw_slice = &full[rs..re];
        let trimmed_end = raw_slice.trim_end_matches(['\r', '\n']).len();
        let display_end = if caret.is_some_and(|c| c > rs + trimmed_end && c <= re) {
            raw_slice.len()
        } else {
            trimmed_end
        };
        let src_display = &raw_slice[..display_end];
        let (lang, fenced) = drawer_language(drawer.kind, src_display);
        let language = plinth_syntax::resolve_fence(lang);
        let mut state = plinth_syntax::LineState::default();

        let tools_w = if drawer.kind == SourceBlockKind::Mermaid {
            DRAWER_TOOLS_W_THREE
        } else {
            DRAWER_TOOLS_W
        };

        let pad_x = self.base;
        let pad_y = (self.base * 0.65).round().max(10.0);
        let drawer_radius = self.style.code_radius.max(8.0);
        let size = self.base * self.style.code_scale;
        let line_h = (size * self.style.code_line_height).round();
        let m = self.fonts.metrics(FontKind::Mono, size);
        let bg_at = out.items.len();
        out.items.push(Item::Fill {
            rect: Rect::new(x, y, drawer_w, 0.0),
            color: self.colors.code_block,
            radius: drawer_radius,
        });

        let lines: Vec<&str> = src_display.split('\n').collect();
        let count = lines.len();
        let last_clean = lines.last().map_or("", |l| l.trim_end_matches('\r'));
        let has_close = fenced && count > 1 && fence_mark_end(last_clean).is_some();
        let mut top = pad_y;
        let mut first_baseline = None;
        let mut byte_off = 0usize;
        for (i, raw_line) in lines.iter().enumerate() {
            let clean = raw_line.trim_end_matches('\r');
            let source = u32::try_from(rs + byte_off).unwrap_or(0);
            byte_off += raw_line.len() + 1;
            let reserve = if top < pad_y + DRAWER_TOOLS_H {
                tools_w
            } else {
                0.0
            };
            let row = Row {
                room: (drawer_w - pad_x * 2.0 - reserve).max(size),
                size,
                line_h,
                ascent: m.ascent,
                descent: m.descent,
            };
            let is_fence_line = fenced
                && ((i == 0 && fence_mark_end(clean).is_some()) || (i + 1 == count && has_close));
            let flow = if is_fence_line {
                self.layout_fence_line(clean, source, row, x + pad_x, y + top, &mut out.items)
            } else {
                let piece = self.code_piece(clean, source, lang, language, &mut state, row);
                let baseline = top + piece.first_baseline.unwrap_or(0.0);
                first_baseline.get_or_insert(baseline);
                self.paste(&piece, x + pad_x, y + top, source, &mut out.items);
                Flow {
                    height: piece.height,
                    first_baseline: piece.first_baseline,
                    first_marker_baseline: None,
                }
            };
            first_baseline.get_or_insert(top + flow.first_baseline.unwrap_or(0.0));
            top += flow.height;
        }
        let drawer_h = (top + pad_y).max(pad_y * 2.0 + line_h);
        let drawer_rect = Rect::new(x, y, drawer_w, drawer_h);
        out.items[bg_at] = Item::Fill {
            rect: drawer_rect,
            color: self.colors.code_block,
            radius: drawer_radius,
        };

        let target = SourceTarget {
            rect: drawer_rect,
            preview_rect: None,
            rel_range: rs as u32..re as u32,
            kind: drawer.kind,
            drawer_open: true,
            text: Arc::from(src_display),
            toggle_id: drawer.mermaid_toggle_id,
            canonical_toggle_id: None,
            valid_mermaid: None,
            clear_fallback_mermaid: false,
        };
        (target, first_baseline)
    }

    /// 在包含目标图片的最内层段落、标题或表格之后插入源码。保留其他项的
    /// 原文映射和交互，外层列表和引用按正常布局为这个框留出空间。
    pub(super) fn place_image_drawer(
        &mut self,
        out: &mut Out,
        first_item: usize,
        (x, bottom, width): (f32, f32, f32),
        fallback: bool,
    ) -> f32 {
        let Some(pending) = &self.drawer else {
            return 0.0;
        };
        let start = pending.rel_range.start;
        let preview = out.items[first_item..]
            .iter_mut()
            .find_map(|item| match item {
                Item::Image { rect, at, .. } if at.is_some_and(|(_, s)| s as usize == start) => {
                    *at = None;
                    Some(*rect)
                }
                Item::Spot { rect, at: (_, s) } if *s as usize == start => Some(*rect),
                _ => None,
            });
        if preview.is_none() && !fallback {
            return 0.0;
        }
        let Some(drawer) = self.drawer.take() else {
            return 0.0;
        };
        let gap = (self.base * 0.75).round();
        let (mut target, _) = self.drawer_box(&drawer, None, (x, bottom + gap, width), out);
        target.preview_rect = preview;
        let height = gap + target.rect.h;
        out.source_targets.push(target);
        height
    }

    /// 在过期 Mermaid 回退预览上方绘制一条温和的提示条，返回总高度（逻辑像素）。
    fn layout_stale_mermaid_notice(
        &mut self,
        current_src: &str,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> f32 {
        let mix = |a: Color, b: Color, t: f32| Color {
            r: a.r + (b.r - a.r) * t,
            g: a.g + (b.g - a.g) * t,
            b: a.b + (b.b - a.b) * t,
            a: 1.0,
        };
        let warn = Color::hex(0xe8b339);
        let bg = mix(self.surface, warn, if self.dark { 0.14 } else { 0.11 });
        let border = mix(self.surface, warn, if self.dark { 0.42 } else { 0.36 });
        let text_color = mix(self.colors.muted, self.colors.text, 0.7);
        let radius = self.style.code_radius.clamp(6.0, 8.0);
        let size = (self.base * 0.8125).round();
        let pad_x = 10.0;
        let pad_y = 6.0;
        let dot = 6.0;
        let dot_gap = 7.0;
        let text_w = (width - pad_x * 2.0 - dot - dot_gap).max(size);
        let base = plinth_i18n::t!("preview-mermaid-stale-notice");
        let label = match diagram::error_message(current_src) {
            Some(detail) => format!("{base}\n{detail}"),
            None => base.to_owned(),
        };
        let para = Para {
            font: FontKind::Ui,
            weight: None,
            size,
            bold: false,
            strike: false,
            color: text_color,
            line: 1.35,
            letter_spacing: None,
            align: Align::Left,
            prose: false,
            balance: false,
            keep_spaces: false,
            first_line_indent: 0.0,
            direction: TextDirection::Auto,
            flush_leading_code: false,
        };
        let inline = Inline {
            text: label.clone(),
            runs: vec![plinth_markdown::Run {
                end: label.len(),
                style: Style::default(),
            }],
            ..Inline::default()
        };
        let piece = self.isolated(|cx, items| cx.flow_at(&inline, 0.0, 0.0, text_w, para, items));
        let h = (piece.height + pad_y * 2.0).ceil();
        let rect = Rect::new(x, y, width, h);
        out.items.push(Item::Fill {
            rect,
            color: bg,
            radius,
        });
        out.items.push(Item::Path {
            rect,
            strokes: plinth_render::rounded_outline(
                rect.x + 0.5,
                rect.y + 0.5,
                (rect.w - 1.0).max(0.0),
                (rect.h - 1.0).max(0.0),
                radius,
            )
            .into(),
            width: 1.0,
            color: border,
        });
        let dot_y = (rect.y + pad_y + (size * 1.35 - dot) * 0.5).round();
        out.items.push(Item::Fill {
            rect: Rect::new(rect.x + pad_x, dot_y, dot, dot),
            color: warn,
            radius: dot * 0.5,
        });
        self.paste(
            &piece,
            rect.x + pad_x + dot + dot_gap,
            rect.y + pad_y,
            0,
            &mut out.items,
        );
        h
    }

    /// 排版源码抽屉和实时预览。
    pub(super) fn layout_with_source_drawer(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        out: &mut Out,
    ) -> Flow {
        let Some(drawer) = self.drawer.take() else {
            return self.block(block, 0.0, 0.0, width, env, out);
        };
        let saved_raw = self.raw.take();
        if drawer.kind == SourceBlockKind::Image {
            self.drawer = Some(drawer);
            let mut flow = self.block(block, 0.0, 0.0, width, env, out);
            // 编辑过程中暂时失去图片语法时，仍能在源码框里继续输入。
            if self.drawer.is_some() {
                flow.height += self.place_image_drawer(out, 0, (0.0, flow.height, width), true);
            }
            out.preview = Some((0, 0.0));
            self.raw = saved_raw;
            return flow;
        }
        let full = &drawer.block_text;
        let caret = saved_raw.as_ref().map(|r| r.caret);
        let gap = (self.base * 0.75).round();
        let side_by_side = drawer.kind.supports_split_layout()
            && drawer.layout == SourceDrawerLayout::SideBySide
            && width >= SIDE_BY_SIDE_MIN_WIDTH;
        let (drawer_w, preview_x, preview_w) = if side_by_side {
            let left_w = ((width - gap) * 0.5).floor().max(120.0);
            (left_w, left_w + gap, (width - left_w - gap).max(120.0))
        } else {
            (width, 0.0, width)
        };
        let bg_at = out.items.len();
        let (mut target, mut first_baseline) =
            self.drawer_box(&drawer, caret, (0.0, 0.0, drawer_w), out);
        let drawer_h = target.rect.h;
        let preview_y = if side_by_side || drawer.kind.preview_first() {
            0.0
        } else {
            drawer_h + gap
        };
        let first_preview = out.items.len();
        let saved_text_len = self.text.len();
        let saved_chars = self.chars;
        let saved_targets_len = out.source_targets.len();
        let saved_scrolls_len = out.scrolls.len();

        let reparsed = plinth_markdown::parse_with_options(full, drawer.parse_options);
        let single_mermaid =
            drawer.kind == SourceBlockKind::Mermaid && count_mermaid_blocks(&reparsed.blocks) <= 1;
        let prev_mermaid_override = self.mermaid_toggle_override;
        if single_mermaid {
            self.mermaid_toggle_override = drawer.mermaid_toggle_id;
        }
        let mut preview_top = preview_y;
        let mut valid_mermaid: Option<Arc<str>> = None;
        let mut clear_fallback_mermaid = false;
        let mut stale_mermaid_source: Option<Arc<str>> = None;
        if single_mermaid {
            match inspect_mermaid_preview(full, &reparsed.blocks) {
                MermaidPreviewState::Valid(live_src) => {
                    valid_mermaid = Some(Arc::from(live_src));
                    let mut prev_bottom: Option<f32> = None;
                    for b in &reparsed.blocks {
                        let (mt, mb) =
                            themed_margins(b, self.base, self.paragraph_gap, false, self.style);
                        if let Some(prev_mb) = prev_bottom {
                            preview_top += prev_mb.max(mt);
                        }
                        let flow = self.block(b, preview_x, preview_top, preview_w, env, out);
                        preview_top += flow.height;
                        prev_bottom = Some(mb);
                    }
                }
                MermaidPreviewState::InvalidEditing(current_src) => {
                    if let Some(prev) = drawer.fallback_mermaid.as_deref()
                        && let Some(parsed) = diagram::supported(prev)
                    {
                        let notice_h = self.layout_stale_mermaid_notice(
                            current_src,
                            preview_x,
                            preview_y,
                            preview_w,
                            out,
                        );
                        let gap_after = (self.base * 0.5).round();
                        let flow = self.diagram_parsed(
                            parsed,
                            diagram::DiagramSlot {
                                source: prev,
                                fence: None,
                                origin: (preview_x, preview_y + notice_h + gap_after),
                                width: preview_w,
                            },
                            env,
                            out,
                        );
                        preview_top += notice_h + gap_after + flow.height;
                        stale_mermaid_source = Some(Arc::from(current_src));
                    }
                }
                MermaidPreviewState::Replaced => {
                    clear_fallback_mermaid = true;
                    let mut prev_bottom: Option<f32> = None;
                    for b in &reparsed.blocks {
                        let (mt, mb) =
                            themed_margins(b, self.base, self.paragraph_gap, false, self.style);
                        if let Some(prev_mb) = prev_bottom {
                            preview_top += prev_mb.max(mt);
                        }
                        let flow = self.block(b, preview_x, preview_top, preview_w, env, out);
                        preview_top += flow.height;
                        prev_bottom = Some(mb);
                    }
                }
            }
        } else if reparsed.blocks.is_empty() {
            let flow = self.block(block, preview_x, preview_top, preview_w, env, out);
            preview_top += flow.height;
        } else {
            let mut prev_bottom: Option<f32> = None;
            for b in &reparsed.blocks {
                let (mt, mb) = themed_margins(b, self.base, self.paragraph_gap, false, self.style);
                if let Some(prev_mb) = prev_bottom {
                    preview_top += prev_mb.max(mt);
                }
                let flow = self.block(b, preview_x, preview_top, preview_w, env, out);
                preview_top += flow.height;
                prev_bottom = Some(mb);
            }
        }
        self.mermaid_toggle_override = prev_mermaid_override;
        let preview_h = (preview_top - preview_y).max(0.0);
        if !side_by_side && preview_h > 0.0 && drawer.kind.preview_first() {
            // 只平移源码项，预览中的图形、图片和命中区从一开始就使用最终坐标。
            target.rect.y = preview_h + gap;
            for item in &mut out.items[bg_at..first_preview] {
                item.shift_in_place(target.rect.y, 0, 0, false);
            }
            first_baseline = first_baseline.map(|y| y + target.rect.y);
        }
        let preview_rect =
            (preview_h > 0.0).then(|| Rect::new(preview_x, preview_y, preview_w, preview_h));

        // 预览区只做可视化渲染：剥离所有 span / spot / 图片偏移及交互项，避免 truncate(saved_chars) 后产生越界或误命中。
        for item in &mut out.items[first_preview..] {
            match item {
                Item::Text { span, .. } => {
                    *span = None;
                }
                Item::Image { at, .. } => {
                    *at = None;
                }
                _ => {}
            }
        }
        let mut idx = first_preview;
        while idx < out.items.len() {
            let drop_item = match &out.items[idx] {
                Item::Spot { .. } | Item::Table { .. } => true,
                Item::Link { url, .. } => url.starts_with(super::CALLOUT),
                _ => false,
            };
            if drop_item {
                out.items.remove(idx);
                let removed = idx as u32;
                for scroller in &mut out.scrolls[saved_scrolls_len..] {
                    if removed < scroller.items.start {
                        scroller.items.start -= 1;
                        scroller.items.end -= 1;
                    } else if removed < scroller.items.end {
                        scroller.items.end -= 1;
                    }
                }
            } else {
                idx += 1;
            }
        }
        if side_by_side {
            for scroller in &mut out.scrolls[saved_scrolls_len..] {
                scroller.clip_to_rect = true;
            }
        }
        // 抽屉打开时，光标/复制/查找文本以抽屉源码为准，避免与预览区重复拼接。
        self.text.truncate(saved_text_len);
        self.chars = saved_chars;
        // 按钮锚定原来的预览对象，避免拿整段或含滚动条的外框给表格、公式重新定位。
        let preview = out.source_targets[saved_targets_len..]
            .iter()
            .find(|t| t.kind == drawer.kind);
        target.preview_rect = preview.map(|t| t.rect).or(preview_rect);
        if let Some(preview) = preview.filter(|t| t.kind == SourceBlockKind::Mermaid) {
            target.text = stale_mermaid_source.unwrap_or_else(|| Arc::clone(&preview.text));
            target.toggle_id = preview.toggle_id.or(drawer.mermaid_toggle_id);
            target.canonical_toggle_id = preview.canonical_toggle_id;
        }
        target.valid_mermaid = valid_mermaid;
        target.clear_fallback_mermaid = clear_fallback_mermaid;
        out.source_targets.truncate(saved_targets_len);
        out.source_targets.push(target);

        if preview_h > 0.0 {
            out.preview = Some((first_preview as u32, preview_y));
        }

        self.raw = saved_raw;
        Flow {
            height: if side_by_side {
                drawer_h.max(preview_h)
            } else if preview_h > 0.0 {
                drawer_h + gap + preview_h
            } else {
                drawer_h
            },
            first_baseline,
            first_marker_baseline: None,
        }
    }
}
