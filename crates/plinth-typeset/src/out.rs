//! 顶层块级排版参数（[`BlockLayoutOptions`]）与每块输出的渲染/交互容器（[`Out`]）。

use super::*;

/// 由设置与文档上下文共同决定的单个顶层块排版开关（无需扩大 [`Cx`] 字段集合）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockLayoutOptions {
    /// 是否给语言选择和复制按钮留出独立空间。导出时关闭。
    pub code_toolbar: bool,
    /// 代码块是否自动软折行；为 `false` 时长行保留单行并可横向滚动。
    pub code_word_wrap: bool,
    /// 超宽表格是否保留可读列宽并启用横向滚动。
    pub table_horizontal_scroll: bool,
    /// 已勾选任务列表项 `- [x]` 是否绘制删除线及淡化文字。
    pub task_strikethrough: bool,
    /// 是否将 ```` ```mermaid ```` 代码块渲染为流程图/时序图等矢量图表。
    pub mermaid_enabled: bool,
    /// 块级数学公式是否左对齐；为 `false` 时居中对齐。
    pub math_left_align: bool,
}

impl Default for BlockLayoutOptions {
    fn default() -> Self {
        Self {
            code_toolbar: false,
            code_word_wrap: true,
            table_horizontal_scroll: true,
            task_strikethrough: true,
            mermaid_enabled: true,
            math_left_align: false,
        }
    }
}

/// 可写行附着于真实块。项间空段替换项距，续行由原段落给出正文起点和底边。
#[derive(Debug, Clone, Copy)]
pub struct BlockGap {
    at: usize,
    kind: GapKind,
    height: f32,
    origin: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Copy, Hash)]
enum GapKind {
    BeforeItem,
    AfterText {
        end: usize,
        next_end: usize,
        join: bool,
    },
}

impl BlockGap {
    /// 后项相对顶层块的源码起点。
    pub fn before_item(at: usize, height: f32) -> Self {
        Self {
            at,
            kind: GapKind::BeforeItem,
            height,
            origin: None,
        }
    }

    /// 以原段落的源码范围定位。紧邻的下一段可能是暂时被空行断开的同一段正文。
    pub fn after_text(
        range: std::ops::Range<usize>,
        next_end: usize,
        join: bool,
        height: f32,
    ) -> Self {
        Self {
            at: range.start,
            kind: GapKind::AfterText {
                end: range.end,
                next_end,
                join,
            },
            height,
            origin: None,
        }
    }

    /// 缓存只取决于相对位置、归属和尺寸，不能混入排版结果。
    pub fn layout_key(hash: u64, gaps: &[Self]) -> u64 {
        if gaps.is_empty() {
            return hash;
        }
        memo::key(|h| {
            use std::hash::Hash;
            ("writable-rows", hash).hash(h);
            for gap in gaps {
                (gap.at, gap.kind, gap.height.to_bits()).hash(h);
            }
        })
    }

    /// 按块内原文顺序排列。
    pub fn source(self) -> usize {
        self.at
    }

    /// 若所在段落或列表项实际参与排版，返回块内正文左上角。
    pub fn origin(self) -> Option<(f32, f32)> {
        self.origin
    }
}

/// 收集一个块里要画的项和标题锚点。
pub struct Out {
    /// Height added for the live editing caret's blank rows.
    pub editing_blank_height: f32,
    /// 要画的项，按绘制先后排列。
    pub items: Vec<Item>,
    /// 锚点（标题、脚注和 HTML 写的锚点）和所在高度（逻辑像素，相对块的左上角）。
    pub anchors: Vec<(String, f32)>,
    /// 比正文宽、可以横向滚动的表格与代码块。
    pub scrolls: Vec<Scroller>,
    /// 按块内源码起点排序的可写行。
    pub(crate) blank_slots: Vec<BlockGap>,
    /// Extra space before top-level list items, sorted by item index.
    pub(crate) list_gaps: Vec<(usize, f32)>,
    /// Resolved tops of those slots in the same order.
    pub(crate) list_tops: Vec<f32>,
    /// 显示原文的块中渲染结果的第一项和上边缘（相对块的左上角）。
    pub preview: Option<(u32, f32)>,
    /// 块级悬停源码按钮与顶部源码抽屉目标（坐标相对顶层块左上角）。
    pub source_targets: Vec<SourceTarget>,
    /// 超大单块的原位修补索引（小块为 `None`）。
    pub(crate) patch: Option<Box<block::PatchIndex>>,
    /// 当前顶层块生效的排版行为开关。
    pub options: BlockLayoutOptions,
}

impl Default for Out {
    fn default() -> Self {
        Self {
            editing_blank_height: 0.0,
            items: Vec::new(),
            anchors: Vec::new(),
            scrolls: Vec::new(),
            blank_slots: Vec::new(),
            list_gaps: Vec::new(),
            list_tops: Vec::new(),
            preview: None,
            source_targets: Vec::new(),
            patch: None,
            options: BlockLayoutOptions::default(),
        }
    }
}

impl Out {
    pub(super) fn item_gap(&mut self, item: &ListItem, top: f32) -> Option<f32> {
        if self.blank_slots.is_empty() {
            return None;
        }
        let at = item.meta.as_ref()?.range.start;
        let index = self.blank_slots.binary_search_by_key(&at, |g| g.at).ok()?;
        let slot = &mut self.blank_slots[index];
        if !matches!(slot.kind, GapKind::BeforeItem) {
            return None;
        }
        slot.origin = Some((0., top));
        Some(slot.height)
    }

    /// 返回段末续行占高和与下一段的连接关系。仅同一容器内相邻的正文可以共享行框。
    pub(super) fn continuation(
        &mut self,
        block: &Block,
        next: Option<&Block>,
        x: f32,
        top: f32,
        line: f32,
    ) -> (f32, bool) {
        let Block::Paragraph(text) = block else {
            return (0., false);
        };
        let i = self
            .blank_slots
            .partition_point(|gap| gap.at <= text.source);
        let Some(slot) = i.checked_sub(1).map(|i| &mut self.blank_slots[i]) else {
            return (0., false);
        };
        let GapKind::AfterText {
            end,
            next_end,
            join,
        } = slot.kind
        else {
            return (0., false);
        };
        if text.source >= end {
            return (0., false);
        }
        slot.origin = Some((x, top));
        let adjacent = matches!(next, Some(Block::Paragraph(after)) if after.source < next_end);
        let shared = adjacent && join;
        (slot.height - if shared { line } else { 0. }, adjacent)
    }
}

impl Cx<'_, '_> {
    /// 返回折叠块、高图的开合标识：由内容哈希 `base`、顶层块的重复序号和块中的出现次数得出。
    pub(crate) fn toggle_id(&mut self, base: u64) -> u64 {
        let repeat = self.repeat;
        let n = self.toggles.entry(base).or_default();
        let id = memo::key(|h| (base, repeat, *n).hash(h));
        *n += 1;
        id
    }

    /// 排一个顶层块并返回完整的 [`LaidBlock`]；`raw` 为 `Some` 时对光标所在叶子块显示原文，
    /// 若叶子块未命中常规路径则退回整块原文加渲染预览。
    pub fn layout_block(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
    ) -> LaidBlock {
        self.layout_block_with_options(block, width, env, raw, BlockLayoutOptions::default())
    }

    /// 排一个顶层块并指定代码块是否自动折行。
    pub fn layout_block_with(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
        code_word_wrap: bool,
    ) -> LaidBlock {
        self.layout_block_with_options(
            block,
            width,
            env,
            raw,
            BlockLayoutOptions {
                code_word_wrap,
                ..BlockLayoutOptions::default()
            },
        )
    }

    /// 排一个顶层块并传入完整的块级排版行为选项 [`BlockLayoutOptions`]。
    pub fn layout_block_with_options(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
        options: BlockLayoutOptions,
    ) -> LaidBlock {
        self.layout_block_with_gaps(block, width, env, raw, options, Vec::new())
    }

    /// 排版含会话空段和续行的块。
    pub fn layout_block_with_gaps(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
        options: BlockLayoutOptions,
        blank_slots: Vec<BlockGap>,
    ) -> LaidBlock {
        self.layout_block_with_list_gaps(block, width, env, raw, options, (blank_slots, Vec::new()))
    }

    /// Lay out a block with writable blank slots and additional space before
    /// specific list items. Each list gap pair is a zero-based item index and
    /// a height, in item order.
    pub fn layout_block_with_list_gaps(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
        options: BlockLayoutOptions,
        (blank_slots, list_gaps): (Vec<BlockGap>, Vec<(usize, f32)>),
    ) -> LaidBlock {
        let mut out = Out {
            list_gaps,
            options,
            blank_slots,
            ..Out::default()
        };
        self.text.clear();
        self.chars = 0;
        self.memo.take_touched();
        self.raw = raw.cloned();
        self.preedit = false;
        self.cell = None;
        let had_drawer = self.drawer.is_some();
        let mut flow = if had_drawer {
            self.layout_with_source_drawer(block, width, env, &mut out)
        } else {
            self.block(block, 0.0, 0.0, width, env, &mut out)
        };
        // 光标所在的叶子块在块里没有找到（写在列表里的公式这类没有原文对照的块）：
        // 若不是交由顶部源码抽屉接管的块，才退回整块原文加渲染预览。
        if !had_drawer
            && !matches!(block, Block::Details { .. } | Block::Math(..))
            && let Some(raw) = self.raw.as_mut().filter(|r| !r.done)
            && !source_drawer::raw_is_drawer_managed(raw, options)
        {
            raw.leaf = 0..raw.block.len();
            raw.parsed_end = raw.block.len();
            raw.kind = raw.guess();
            out = Out {
                list_gaps: out.list_gaps,
                options,
                ..Out::default()
            };
            self.text.clear();
            self.chars = 0;
            flow = self.raw_with_preview(block, 0.0, 0.0, width, env, &mut out);
        }
        self.raw = None;
        self.drawer = None;
        if !out.blank_slots.is_empty() {
            flow.height += out
                .continuation(block, None, 0., flow.height, self.body_line().height())
                .0;
        }
        LaidBlock::from_layout(
            flow.height,
            out,
            self.text.as_str().into(),
            self.chars,
            self.memo.take_touched(),
            self.preedit,
        )
    }

    /// 排一个仅包含原文的可编辑块（如全空白文档的占位行），返回完整的 [`LaidBlock`]。
    pub fn layout_raw(&mut self, raw: Raw, width: f32, options: BlockLayoutOptions) -> LaidBlock {
        self.raw = Some(raw);
        let mut out = Out {
            options,
            ..Default::default()
        };
        self.memo.take_touched();
        let flow = self.raw_into(0.0, 0.0, width, false, &mut out);
        self.raw = None;
        LaidBlock::from_layout(
            flow.height,
            out,
            "".into(),
            0,
            self.memo.take_touched(),
            false,
        )
    }
}
