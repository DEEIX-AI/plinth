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

/// 会话保留的项间段落。输入为后项的块内字节位置及所需间距，输出为该间距的块内顶边。
/// 用后项定位，避免折叠容器、嵌套列表或相同内容的缓存复用导致错配。
#[derive(Debug, Clone, Copy)]
pub struct ListGap {
    item: usize,
    height: f32,
    top: Option<f32>,
}

impl ListGap {
    /// `item` 相对顶层块起点。每块内按 `item` 递增传入。
    pub fn new(item: usize, height: f32) -> Self {
        Self {
            item,
            height,
            top: None,
        }
    }

    /// 缓存只取决于哪些项需要额外空间以及空间大小。绝对位置、光标和计算结果不参与。
    pub fn layout_key(hash: u64, gaps: &[Self]) -> u64 {
        if gaps.is_empty() {
            return hash;
        }
        memo::key(|h| {
            use std::hash::Hash;
            ("list-paragraphs", hash).hash(h);
            for gap in gaps {
                (gap.item, gap.height.to_bits()).hash(h);
            }
        })
    }

    /// 如果该项实际参与了排版，返回间距的块内顶边。
    pub fn top(self) -> Option<f32> {
        self.top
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
    /// 按下一项位置排序的空段。
    pub(crate) list_blanks: Vec<ListGap>,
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
            list_blanks: Vec::new(),
            preview: None,
            source_targets: Vec::new(),
            patch: None,
            options: BlockLayoutOptions::default(),
        }
    }
}

impl Out {
    pub(super) fn item_gap(&mut self, item: &ListItem, top: f32) -> Option<f32> {
        if self.list_blanks.is_empty() {
            return None;
        }
        let at = item.meta.as_ref()?.range.start;
        let index = self
            .list_blanks
            .binary_search_by_key(&at, |g| g.item)
            .ok()?;
        let slot = &mut self.list_blanks[index];
        slot.top = Some(top);
        Some(slot.height)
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

    /// 排版含会话空段的块。没有可见空段时，列表只保留原有项距。
    pub fn layout_block_with_gaps(
        &mut self,
        block: &Block,
        width: f32,
        env: Env,
        raw: Option<&Raw>,
        options: BlockLayoutOptions,
        list_blanks: Vec<ListGap>,
    ) -> LaidBlock {
        let mut out = Out {
            options,
            list_blanks,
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
                options,
                ..Out::default()
            };
            self.text.clear();
            self.chars = 0;
            flow = self.raw_with_preview(block, 0.0, 0.0, width, env, &mut out);
        }
        self.raw = None;
        self.drawer = None;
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
