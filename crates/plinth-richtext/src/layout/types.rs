//! 排版层公共常量、缓存键、外部输入上下文与辅助几何函数。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::{Color, FontMeasurer};
use plinth_syntax::TokenKind;
use plinth_typeset::{Colors, Cx, ImageMetrics, LaidBlock, Memo, Raw};

use crate::decorations::DecorationSet;
use crate::mapping::LiveLeaf;

/// 正文字号与编辑器字号之比：编辑器字号 13 逻辑像素时，正文为 16 逻辑像素。
pub const BASE_RATIO: f32 = 16.0 / 13.0;
/// 正文宽度为「窄」（`markdown.textWidth`）时正文的最大宽度（逻辑像素）。
pub const NARROW_WIDTH: f32 = 600.0;
/// 正文宽度为「标准」（`markdown.textWidth`）时正文的最大宽度（逻辑像素，经验值）：更宽时居中、
/// 两侧留白。
pub const MAX_WIDTH: f32 = 680.0;
/// 「较宽」给表格和双语长段留出空间，保留两侧页边距。
pub const WIDE_WIDTH: f32 = 900.0;
/// 区域不窄于 600 逻辑像素时文档四周的留白（逻辑像素，经验值）。
pub const PAD: f32 = 40.0;
/// 窄的时候（分栏，区域宽不足 600 逻辑像素）两边的留白（逻辑像素，经验值）。
pub const PAD_NARROW: f32 = 20.0;
/// Wide viewport (`>= 720px`) horizontal left/right margin for Markdown documents.
pub const PAD_X: f32 = 60.0;
/// Medium viewport (`540..720px`) horizontal left/right margin.
pub const PAD_X_MEDIUM: f32 = 36.0;
/// Narrow viewport (`< 540px`) horizontal left/right margin.
pub const PAD_X_NARROW: f32 = 24.0;

/// Computes the horizontal left/right margin for a Markdown viewport of `area_width`.
pub fn horizontal_pad(area_width: f32) -> f32 {
    if area_width >= 720.0 {
        PAD_X
    } else if area_width >= 540.0 {
        PAD_X_MEDIUM
    } else {
        PAD_X_NARROW
    }
}

/// 顶层块超过该数量（块）的文档只保留 [`Near`] 范围内的块的排版结果，其余的块释放要画的项
/// （见 [`LaidBlock::shed`]），排版缓存也只保留这些块用到的条目。
///
/// 取自调参：512 块以内的文档全部保留时，排版结果与缓存合计不超过几 MB。在 Apple M 系列芯片上
/// 实测，2 万段、4 MB 的文档全部保留时二者占用 91 MB 堆内存。
pub const SHED_BLOCKS: usize = 512;

/// 光标所在的块前后各保留排版结果的块数。取自调参：32 块超过一屏能显示的段数，光标上下移动、
/// 翻页时落到的块都已排好。
pub const NEAR_BLOCKS: usize = 32;

/// 一帧中排版 [`Later::window`] 之外的块的时限：4 毫秒，约为 60 Hz 下一帧间隔的四分之一。
pub const LAYOUT_BUDGET: std::time::Duration = std::time::Duration::from_millis(4);

/// 内容一栏两侧仍按点在文字上处理的宽度（逻辑像素，经验值）。
pub(super) const CONTENT_SLACK: f32 = 12.0;

/// 预览上的一个位置：左边缘（相对内容左边）、所在那一行铺底色的上边缘（和滚动位置同一个
/// 量法）和高度，均为逻辑像素；见 [`super::Laid::point_of`]。
pub type Point = (f32, f32, f32);

/// 分帧排版的依据：排版条件变化而文字未变时，视口内的块立即重排，其余的块在超过时限后沿用
/// 旧结果，由之后的各帧继续重排。
pub struct Later<'a> {
    /// 旧的各顶层块，与本次排版的各块一一对应。
    pub old: &'a [(u64, Arc<LaidBlock>)],
    /// 必须按当前条件重排的块，即视口内的块。
    pub window: std::ops::Range<usize>,
    /// 截止时刻：此后 `window` 之外的块沿用旧结果。
    pub deadline: web_time::Instant,
}

/// 需要保留排版结果的块：内容坐标在 `rows` 范围内的块，以及序号在 `blocks` 范围内的块（光标和
/// 选区所在的块及其前后）。
#[derive(Debug, Clone, PartialEq)]
pub struct Near {
    /// 需要保留的内容纵坐标范围 `(top, bottom)`（逻辑像素）。
    pub rows: (f32, f32),
    /// 需要保留的顶层块序号区间列表。
    pub blocks: Vec<std::ops::Range<usize>>,
}

impl Near {
    /// 按本范围保留的排版结果是否够 `wanted` 使用：`wanted` 的各块都在其中，视口（高 `view`）
    /// 前后各留有一定余量。
    pub fn covers(&self, wanted: &Near, view: f32) -> bool {
        let rows = (wanted.rows.0 + view * 0.75, wanted.rows.1 - view * 0.75);
        let inside = |want: &std::ops::Range<usize>| {
            (self.blocks.iter()).any(|kept| kept.start <= want.start && want.end <= kept.end)
        };
        self.rows.0 <= rows.0 && rows.1 <= self.rows.1 && wanted.blocks.iter().all(inside)
    }

    /// 上边缘在 `top`、高 `height` 的第 `i` 块是否在范围内。
    pub(super) fn holds(&self, i: usize, top: f32, height: f32) -> bool {
        (top < self.rows.1 && top + height > self.rows.0)
            || self.blocks.iter().any(|blocks| blocks.contains(&i))
    }
}

/// 决定排版结果的外部条件：任何一项变了都要整份重排。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// 正文排版区域宽度（逻辑像素）。
    pub width: f32,
    /// 正文字号（逻辑像素）。
    pub base: f32,
    /// 正文行高倍数。
    pub line_height: f32,
    /// 段落间距倍数（em）。
    pub paragraph_gap: f32,
    /// 顶层纯文本段落首行缩进（字符 / `em`，`0` 为关闭）。
    pub first_line_indent: u8,
    /// Markdown 正文与块级容器的文字方向（自动 / LTR / RTL）。
    pub text_direction: plinth_typeset::TextDirection,
    /// 正文字间距（em）。
    pub letter_spacing: f32,
    /// 正文字重覆盖（`350` / `400` / `450`）；为空时使用默认常规体。
    pub body_weight: Option<u16>,
    /// 字体版本号（切换正文或代码字体时递增）。
    pub fonts: u64,
    /// 当前主题的排版版本。
    pub theme_rev: u64,
    /// 正文字色。
    pub text: Color,
    /// 背景底色。
    pub background: Color,
    /// 图片池版本号，变化时触发图片尺寸重排。
    pub images: u64,
    /// 代码块是否显示行号。
    pub numbers: bool,
    /// 正在手写的 ATX 标题首个井号（原文字节位置）。由编辑宿主决定何时确认。
    pub draft_heading: Option<usize>,
    /// 代码行中真实制表符的显示列宽，沿用文档的制表位。
    pub code_tab_width: usize,
    /// Preview viewport height used to scale tall diagrams/math.
    pub tall: f32,
    /// Whether wide elements can scroll independently in this view.
    pub horizontal_scroll: bool,
    /// 是否给语言选择和复制按钮留出独立空间。导出时关闭。
    pub code_toolbar: bool,
    /// 代码块是否自动软折行；为 `false` 时长行可横向滚动。
    pub code_word_wrap: bool,
    /// 超宽表格是否允许横向滚动（关闭时压缩折行）。
    pub table_horizontal_scroll: bool,
    /// 已勾选任务项 `- [x]` 是否绘制删除线。
    pub task_strikethrough: bool,
    /// 是否将 `mermaid` 代码块渲染为图表。
    pub mermaid_enabled: bool,
    /// 块级公式是否左对齐。
    pub math_left_align: bool,
    /// 是否隐藏文档开头的 YAML 属性头块（`i == 0` 且 `parsed.properties.is_some()`）。
    pub hide_front_matter: bool,
    /// 纯净写作模式下隐藏所有 Markdown 原始语法符号。
    pub hide_syntax: bool,
    /// Embedded Base context & data generation (`0` when no embedded Bases exist).
    pub base_embeds_rev: u64,
}

impl Key {
    /// 提取传给块级排版器的行为选项。
    pub fn block_options(&self) -> plinth_typeset::BlockLayoutOptions {
        plinth_typeset::BlockLayoutOptions {
            code_toolbar: self.code_toolbar,
            code_word_wrap: self.code_word_wrap,
            table_horizontal_scroll: self.table_horizontal_scroll,
            task_strikethrough: self.task_strikethrough,
            mermaid_enabled: self.mermaid_enabled,
            math_left_align: self.math_left_align,
        }
    }
}

/// [`super::Laid::build`] 所需的外部上下文：只传入排版真正依赖的原文、配色、图片池与缓存，
/// 不依赖顶层 `App`。
pub struct LayoutInput<'a> {
    /// 当前文档会话里由回车创建的可写行首，按原文 UTF-8 字节偏移升序。
    pub paragraph_starts: &'a [usize],
    /// 当前主题的排版参数。
    pub style: &'a plinth_theme::TypesetStyle,
    /// 当前文档原文（用于光标所在叶子块的即时排版）。
    pub rope: Option<&'a ropey::Rope>,
    /// 输入法正在组合的预编辑文字。
    pub preedit: &'a str,
    /// 界面表层背景色。
    pub surface: Color,
    /// 强调色（用于选区、链接、勾选框等）。
    pub accent: Color,
    /// Markdown 排版配色表。
    pub colors: Colors,
    /// 当前是否为深色主题。
    pub dark: bool,
    /// 代码块语法高亮配色回调。
    pub token: &'a dyn Fn(TokenKind) -> Color,
    /// 可选的完整语法样式回调（颜色 + 粗体/斜体）。
    pub token_style: Option<&'a dyn Fn(TokenKind) -> (Color, plinth_render::Faux)>,
    /// 图片池（只读引用，按规范化路径查询已加载图片）。
    pub images: &'a dyn ImageMetrics,
    /// 将文档中的图片相对/绝对地址解析为本地路径的函数。
    pub image_path: &'a dyn Fn(&str) -> Option<PathBuf>,
    /// 跨块复用的排版测字缓存。
    pub memo: &'a mut Memo,
    /// 已切换展开/折叠状态的 `<details>` 或高图集合。
    pub toggled: &'a HashSet<u64>,
    /// 当前是否处于可编辑的实时预览模式。
    pub editable: bool,
    /// 解析结果是否与当前文档版本号一致。
    pub checked: bool,
    /// 若文档带 YAML 属性面板，替换第 0 块参与排版。
    pub properties: Option<plinth_markdown::Block>,
    /// 可选非侵入式装饰层（仅读取其中的块级虚拟挂件，在排版流中为其预留纵向槽位）。
    pub decorations: Option<&'a DecorationSet>,
    /// 当前文档各表格块自定义的列宽覆盖（按顶层块序号索引）。
    pub table_widths: Option<&'a std::collections::HashMap<usize, Vec<f32>>>,
    /// `table_widths` 的单调版本号，用于在复用排版缓存时检测列宽变更。
    pub table_widths_rev: u64,
    /// Optional resolver for embedded Obsidian Bases inside Markdown.
    pub base_embeds: Option<&'a dyn plinth_typeset::BaseEmbedResolver>,
    /// Revision for embedded Base data (`0` when absent).
    pub base_embeds_rev: u64,
    /// 当前打开的顶部源码抽屉；为空时无抽屉展开。
    pub source_drawer: Option<plinth_typeset::ActiveSourceDrawer>,
    /// 被标题折叠隐藏的顶层块掩码（全部可见时为空切片）。
    pub hidden_blocks: &'a [bool],
    /// 标题折叠状态版本号，用于在复用排版缓存时检测折叠变更。
    pub hidden_blocks_rev: u64,
}

impl LayoutInput<'_> {
    /// 宿主核对文档和版本后，再确认空行索引对应当前原文的字节范围。
    pub(super) fn has_current_source(&self, parsed: &plinth_markdown::Markdown) -> bool {
        self.editable && self.checked && self.rope.is_none_or(|r| r.len_bytes() == parsed.len)
    }
}

/// 基线为 `baseline`、字号为 `size` 的一行文字铺底色时的上边缘和高度（逻辑像素）。
///
/// 选中底色、光标和行框共用这一套数，避免各算各的。
pub fn line_box(baseline: f32, size: f32) -> (f32, f32) {
    (baseline - size * 1.05, size * 1.4)
}

/// 开关编号按原文中的同内容块计数。收起标题会隐藏正文，不能让下一块继承它的开合状态。
/// 分帧排版携带计数表，完成后仅保存重复项，滚回时无需重扫前文。
#[derive(Default)]
pub(super) struct ToggleOrder {
    seen: HashMap<u64, u32>,
    pub(super) repeats: ToggleRepeats,
}

impl ToggleOrder {
    #[inline]
    pub(super) fn visit(&mut self, parsed: &plinth_markdown::Markdown, i: usize) -> u32 {
        if parsed.render_index.toggles < 2 || !block_has_toggle(&parsed.blocks[i]) {
            return 0;
        }
        let n = self.seen.entry(parsed.hashes[i]).or_default();
        let repeat = *n;
        *n += 1;
        if repeat != 0 {
            self.repeats.0.push((i, repeat));
        }
        repeat
    }
}

#[derive(Default)]
pub(super) struct ToggleRepeats(Vec<(usize, u32)>);

impl ToggleRepeats {
    pub(super) fn at(&self, block: usize) -> u32 {
        self.0
            .binary_search_by_key(&block, |&(i, _)| i)
            .map_or(0, |i| self.0[i].1)
    }
}

pub(super) fn toggle_layout_hash(hash: u64, repeat: u32) -> u64 {
    if repeat == 0 {
        hash
    } else {
        plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(hash, repeat), h))
    }
}

/// 判断块或其子块中是否包含带展开/收起状态的块（`<details>` 折叠块或可能折叠的 Mermaid 图）。
pub(super) fn block_has_toggle(block: &plinth_markdown::Block) -> bool {
    use plinth_markdown::Block;
    match block {
        Block::Details { .. } => true,
        Block::Code { lang, .. } => lang == "mermaid",
        Block::Quote(_, inner) | Block::Footnote(_, inner) => inner.iter().any(block_has_toggle),
        Block::List(_, items) => items
            .iter()
            .any(|item| item.blocks.iter().any(block_has_toggle)),
        _ => false,
    }
}

/// `c` 是否可以出现在一行原文开头、正文之前的标记中。
pub(super) fn is_markup(c: char) -> bool {
    c.is_ascii_digit()
        || matches!(
            c,
            ' ' | '\t'
                | '#'
                | '>'
                | '-'
                | '*'
                | '_'
                | '~'
                | '^'
                | '='
                | '`'
                | '+'
                | '.'
                | ')'
                | '|'
                | '['
                | ']'
                | 'x'
                | 'X'
        )
}

/// 在递增的对应点 `(行, 位置)` 之间按比例换算：`inverse` 为假时由行算位置，为真时反过来。
pub fn interpolate(points: &[(f32, f32)], at: f32, inverse: bool) -> f32 {
    let key = |p: &(f32, f32)| if inverse { p.1 } else { p.0 };
    let value = |p: &(f32, f32)| if inverse { p.0 } else { p.1 };
    let i = points.partition_point(|p| key(p) <= at);
    match (i.checked_sub(1).map(|i| &points[i]), points.get(i)) {
        (Some(a), Some(b)) if key(b) > key(a) => {
            value(a) + (at - key(a)) / (key(b) - key(a)) * (value(b) - value(a))
        }
        (Some(a), _) => value(a),
        (None, _) => 0.0,
    }
}

/// 根据当前光标所在叶子块与文档原文构造即时原文排版输入。
pub(super) fn build_live_raw(
    rope: Option<&ropey::Rope>,
    preedit: &str,
    live: Option<&LiveLeaf>,
    parsed: &plinth_markdown::Markdown,
    hide_syntax: bool,
) -> Option<(usize, Raw)> {
    let live = live?;
    let rope = rope?;
    // 图片边缘没有要展开的语法。直接使用完整解析结果，避免只解析当前段落时
    // 把定义在其他段落的引用式图片变回源码。输入法组字仍需即时排版。
    if live.fresh
        && preedit.is_empty()
        && let Some(block) = parsed.blocks.get(live.block)
    {
        let at = live.at.saturating_sub(live.range.start);
        let end = live.leaf.end.saturating_sub(live.range.start);
        if matches!(rope.get_byte(live.at), Some(b'!' | b'<'))
            && block
                .image_source_window(at, end)
                .is_some_and(|r| r.start == at)
            || at > 0
                && matches!(rope.get_byte(live.at - 1), Some(b')' | b']' | b'>'))
                && block
                    .image_source_window(at - 1, end)
                    .is_some_and(|r| r.end == at)
        {
            return None;
        }
    }
    let snap = |b: usize| rope.char_to_byte(rope.byte_to_char(b.min(rope.len_bytes())));
    let (start, end) = (snap(live.range.start), snap(live.range.end));
    let text: Arc<str> = rope.byte_slice(start..end).to_string().into();
    let leaf =
        snap(live.leaf.start).saturating_sub(start)..snap(live.leaf.end).saturating_sub(start);
    let caret = snap(live.at).saturating_sub(start);
    let preedit =
        (live.kind.uses_text_position() && !preedit.is_empty()).then(|| Arc::from(preedit));
    let parsed_end = live.parsed_end.saturating_sub(start);
    Some((
        live.block,
        Raw::new(text, leaf, parsed_end, caret, live.kind.is_prose(), preedit)
            .with_preedit_end(live.preedit_end.map(|end| snap(end).saturating_sub(start)))
            .with_source_delta(rope.len_bytes() as isize - parsed.len as isize)
            .with_parse_options(parsed.parse_options)
            .with_typing_rule(live.typing_rule)
            .with_hide_syntax(hide_syntax),
    ))
}

/// 用相对顶层块的原文位置定位标题，保留列表、引用和其他同名标题。
fn nested_heading(
    block: &mut plinth_markdown::Block,
    row: std::ops::RangeInclusive<usize>,
) -> Option<&mut plinth_markdown::Block> {
    use plinth_markdown::Block;
    match block {
        Block::Heading(_, inline) if row.contains(&inline.source) => Some(block),
        Block::Quote(_, children) => children
            .iter_mut()
            .find_map(|child| nested_heading(child, row.clone())),
        Block::List(_, items) => items
            .iter_mut()
            .filter(|item| {
                item.meta
                    .as_ref()
                    .is_some_and(|m| m.range.contains(row.start()))
            })
            .flat_map(|item| &mut item.blocks)
            .find_map(|child| nested_heading(child, row.clone())),
        _ => None,
    }
}

/// 只覆盖排版，保持共享解析结果、导出及目录不变。
#[derive(Default)]
pub(super) struct DraftBlock {
    replacement: Option<(usize, plinth_markdown::Block, u64)>,
    active: bool,
}

impl DraftBlock {
    pub(super) fn new(
        key: Key,
        input: &LayoutInput<'_>,
        parsed: &plinth_markdown::Markdown,
        live: Option<&LiveLeaf>,
    ) -> Self {
        use plinth_markdown::Block;
        // 整条横线选中后进行组字。这里替换排版块而不只换字形，段前段后
        // 也要使用正文边距，否则上屏后下面的段落会再移动一次。
        if let Some(leaf) = live.filter(|l| l.replacing_rule())
            && !input.preedit.is_empty()
            && matches!(parsed.blocks.get(leaf.block), Some(Block::Rule(_)))
        {
            let block = plinth_markdown::reveal::reveal("", Some(0), Some(input.preedit), false);
            let hash = plinth_typeset::memo_key(|h| {
                std::hash::Hash::hash(&("rule_preedit", parsed.hashes[leaf.block], &block), h)
            });
            return Self {
                replacement: Some((leaf.block, block, hash)),
                active: true,
            };
        }
        // 重开文件、从「#字」删回「#」时没有手写草稿。此时活动行的原文
        // 已按正文显示，也要让外层块使用正文间距。既有「# 」仍是标题。
        let Some(start) = key.draft_heading.or_else(|| {
            let leaf = live?;
            (!key.hide_syntax
                && leaf.kind.is_prose()
                && !leaf.blank
                && leaf.leaf.len() <= "######\r\n".len())
            .then_some(leaf.leaf.start)
        }) else {
            return Self::default();
        };
        let Some(rope) = input.rope else {
            return Self::default();
        };
        if rope.get_byte(start) != Some(b'#') {
            return Self::default();
        }
        let line = rope.byte_to_line(start);
        let row_start = rope.line_to_byte(line);
        let Some(i) = parsed
            .ranges
            .partition_point(|r| r.start <= start)
            .checked_sub(1)
        else {
            return Self::default();
        };
        let origin = parsed.ranges[i].start;
        let nested = row_start < start;
        if nested {
            if !matches!(parsed.blocks[i], Block::Quote(..) | Block::List(..)) {
                return Self::default();
            }
        } else if origin != start
            || !matches!(parsed.blocks[i], Block::Heading(..) | Block::Paragraph(_))
        {
            return Self::default();
        }
        let row =
            std::borrow::Cow::<str>::from(rope.byte_slice(start..rope.line_to_byte(line + 1)));
        let text = row.trim_end_matches(['\r', '\n']);
        if key.draft_heading.is_none() && !plinth_markdown::reveal::bare_heading_marks(text) {
            return Self::default();
        }
        let leaf = live.filter(|l| l.block == i && (start..=start + text.len()).contains(&l.at));
        let caret = leaf.map(|l| l.at - start);
        let preedit = (!input.preedit.is_empty()).then_some(input.preedit);
        let Some(mut block) =
            plinth_markdown::reveal::draft_heading(text, caret, preedit, parsed.parse_options)
        else {
            return Self::default();
        };
        if let Some(l) = leaf
            && let Some(end) = l.preedit_end
            && let Some(selection) = text.get(l.at - start..end.saturating_sub(start))
            && let plinth_markdown::Block::Paragraph(inline) = &mut block
        {
            inline.hide_preedit_selection(l.at - start, selection);
        }
        if nested {
            let offset = start - origin;
            let mut container = parsed.blocks[i].clone();
            let Some(target) = nested_heading(&mut container, offset..=offset + text.len()) else {
                return Self::default();
            };
            if let Block::Paragraph(inline) = &mut block {
                inline.source = offset;
            }
            *target = block;
            block = container;
        }
        let hash = plinth_typeset::memo_key(|h| {
            // 草稿先用当前行覆盖旧标题。其余子段的 Inline 哈希不含段首位置，
            // 仍取自当时的容器。标题增删字符后，必须随容器原文一起换键。
            std::hash::Hash::hash(
                &("draft_heading", parsed.hashes[i], start - origin, &block),
                h,
            )
        });
        Self {
            replacement: Some((i, block, hash)),
            active: leaf.is_some(),
        }
    }

    // 容器内移到其他段时，仍需为当前段排版组字与行内标记。
    pub(super) fn at(&self, i: usize) -> bool {
        self.active
            && self
                .replacement
                .as_ref()
                .is_some_and(|(index, ..)| *index == i)
    }

    pub(super) fn block<'a>(
        &'a self,
        i: usize,
        original: &'a plinth_markdown::Block,
    ) -> &'a plinth_markdown::Block {
        match &self.replacement {
            Some((index, block, _)) if *index == i => block,
            _ => original,
        }
    }

    pub(super) fn hash(&self, i: usize, original: u64) -> u64 {
        match &self.replacement {
            Some((index, _, hash)) if *index == i => *hash,
            _ => original,
        }
    }
}

/// 用外部排版条件键刷新测字缓存环境。
pub(super) fn prepare_memo(memo: &mut Memo, key: Key) {
    memo.prepare(plinth_typeset::memo_key(|h| {
        use std::hash::Hash;
        for v in [
            key.width,
            key.base,
            key.line_height,
            key.paragraph_gap,
            key.letter_spacing,
            key.tall,
        ] {
            v.to_bits().hash(h);
        }
        for c in [key.text, key.background] {
            [c.r, c.g, c.b, c.a].map(f32::to_bits).hash(h);
        }
        key.fonts.hash(h);
        key.theme_rev.hash(h);
        key.images.hash(h);
        key.first_line_indent.hash(h);
        key.body_weight.hash(h);
        key.text_direction.hash(h);
        key.numbers.hash(h);
        key.code_tab_width.hash(h);
        key.code_toolbar.hash(h);
        key.code_word_wrap.hash(h);
        key.table_horizontal_scroll.hash(h);
        key.task_strikethrough.hash(h);
        key.mermaid_enabled.hash(h);
        key.math_left_align.hash(h);
        key.hide_syntax.hash(h);
        key.base_embeds_rev.hash(h);
    }));
}

/// 由外部输入上下文与绘制帧构造 `plinth_typeset::Cx`（就地借用 `input`，供局部刷新保留 `input`）。
pub(super) fn build_cx_mut<'a, 'b, 'f>(
    input: &'a mut LayoutInput<'b>,
    fonts: &'a mut FontMeasurer<'f>,
    key: Key,
) -> Cx<'a, 'f> {
    Cx {
        style: input.style,
        fonts,
        base: key.base,
        line_height: key.line_height,
        paragraph_gap: key.paragraph_gap,
        first_line_indent: f32::from(key.first_line_indent),
        text_direction: key.text_direction,
        letter_spacing: key.letter_spacing,
        body_weight: key.body_weight,
        token: input.token,
        token_style: input.token_style,
        surface: input.surface,
        accent: input.accent,
        colors: input.colors,
        dark: input.dark,
        images: input.images,
        image_path: input.image_path,
        missing_image: None,
        wanted: Vec::new(),
        memo: &mut *input.memo,
        toggled: input.toggled,
        text: String::new(),
        chars: 0,
        raw: None,
        drawer: None,
        in_property_panel: false,
        cell: None,
        preedit: false,
        line_numbers: key.numbers,
        code_tab_width: key.code_tab_width,
        tall: key.tall,
        horizontal_scroll: key.horizontal_scroll,
        repeat: 0,
        table_widths: None,
        base_embeds: input.base_embeds,
        toggles: HashMap::new(),
        mermaid_toggle_override: None,
    }
}

/// 由外部输入上下文与绘制帧构造 `plinth_typeset::Cx`。
pub(super) fn build_cx<'a, 'f>(
    mut input: LayoutInput<'a>,
    fonts: &'a mut FontMeasurer<'f>,
    key: Key,
) -> (Cx<'a, 'f>, Option<plinth_markdown::Block>) {
    let properties = input.properties.take();
    let style = input.style;
    let token = input.token;
    let token_style = input.token_style;
    let surface = input.surface;
    let accent = input.accent;
    let colors = input.colors;
    let dark = input.dark;
    let images = input.images;
    let image_path = input.image_path;
    let toggled = input.toggled;
    let base_embeds = input.base_embeds;
    let cx = Cx {
        style,
        fonts,
        base: key.base,
        line_height: key.line_height,
        paragraph_gap: key.paragraph_gap,
        first_line_indent: f32::from(key.first_line_indent),
        text_direction: key.text_direction,
        letter_spacing: key.letter_spacing,
        body_weight: key.body_weight,
        token,
        token_style,
        surface,
        accent,
        colors,
        dark,
        images,
        image_path,
        missing_image: None,
        wanted: Vec::new(),
        memo: input.memo,
        toggled,
        text: String::new(),
        chars: 0,
        raw: None,
        drawer: None,
        in_property_panel: false,
        cell: None,
        preedit: false,
        line_numbers: key.numbers,
        code_tab_width: key.code_tab_width,
        tall: key.tall,
        horizontal_scroll: key.horizontal_scroll,
        repeat: 0,
        table_widths: None,
        base_embeds,
        toggles: HashMap::new(),
        mermaid_toggle_override: None,
    };
    (cx, properties)
}
