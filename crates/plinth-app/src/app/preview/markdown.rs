//! Markdown 预览（分栏的右半边，或只看预览时的整个编辑区）：后台解析、滚动、链接和图片。
//!
//! 同一时刻只在后台解析一个版本，输入快于解析时跳过中间的版本；可编辑的预览在解析足够快时
//! 改为绘制之前直接解析（见 `INLINE_PARSE`）。排版在绘制时进行（需要测量字宽），
//! 按块缓存，见 `view::preview::markdown`。图片读取本地文件（相对文档所在目录）；网址的图片
//! （README 中的徽章、截图）仅在用户开启后下载到缓存，关闭时显示设置入口，失败时可单独重试。

use crate::app::ScrollTarget;
use crate::app::scroll::set_scroll_line;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use plinth_core::Lines;
use plinth_editor::{DocumentId, PreviewKind, PreviewMode};
use plinth_i18n::t;
use plinth_preview::epub::TocEntry;
use plinth_preview::image::{self, Picture, Pixels};
use plinth_preview::markdown::{self, Markdown};
use plinth_richtext::VisualOffset;

use super::system_glyphs;
use winit::keyboard::{Key, NamedKey};

use crate::app::{App, Focus, UserEvent};
use crate::system;

pub(crate) mod block_drag_fx;
pub(crate) mod block_ops;
mod book;
mod decorations;
mod heading_draft;
pub(crate) mod heading_folds;
mod images;
mod lifecycle;
pub(crate) mod table_drag_fx;
mod task_draft;
mod template;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(in crate::app) use images::{CACHE_AGE, clean_cache};
pub(crate) use images::{ImageTarget, image_path};
mod interaction;
pub(crate) mod laid;
pub(crate) mod links;
mod source_heading;
use links::local_target;
pub(crate) use links::percent_decode;
mod live;
mod live_caret;
mod live_edit;
mod live_prose;
mod live_selection;
mod live_structure;
mod live_table;
mod paste;
mod pipeline;
mod presented;
mod rule_revisit;
pub(crate) mod trace;
use pipeline::Done;
pub(crate) mod properties;
pub(crate) mod resize;
mod scroll;
pub(crate) mod seamless;
pub(crate) mod slash;
pub(crate) mod source_drawer;
pub(crate) mod spell;
pub(crate) mod suggest;
pub(crate) mod table;
pub(crate) use table::{TableBar, TableHover, TableSelection};
pub(crate) mod toc;
pub use toc::TocTarget;
pub(crate) mod toolbar;
mod viewer;
mod writing;
pub(crate) use laid::{Fading, LiveLeaf, Moves};
use plinth_richtext::DocumentSession;
pub(crate) use plinth_richtext::paragraph_lines;
pub(crate) use viewer::{
    DiagramLaid, DiagramTool, DiagramView, FOOTER_H, ImageLightbox, MAX_ZOOM, MIN_ZOOM, THUMB_GAP,
    THUMB_PAD_X, THUMB_PAD_Y, THUMB_RADIUS, THUMB_SIZE, THUMB_STRIP_H, ThumbState, VIEWER_INSET,
    VIEWER_MARGIN, ViewerContent, build_thumbnail_from_picture, build_thumbnail_from_pixels,
    image_stage, reveal_thumb_scroll, thumb_max_scroll,
};

/// 一张图片最多保留的已绘制尺寸数（种）；超出时移除最早绘制的尺寸。
const SIZES: usize = 4;
/// 按路径保留的滚动位置记录上限（写作模式关闭旧文档后再次打开同一篇笔记时恢复）。
const RECENT_DOC_STATES: usize = 64;
/// 切换文档后保留最近几篇笔记的排版缓存（Mermaid、公式、代码块等），切回时首帧复用。
const RECENT_MEMOS: usize = 3;

#[cfg(test)]
pub(crate) use images::ImageSlot;

/// 预览操作依赖的文档与解析结果。切换解析选项时文本版本可能不变。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MarkdownVersion {
    doc: DocumentId,
    revision: u64,
    parse_serial: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FollowFrom {
    /// 原选区为空的行内输入。连续输入可以合并跟随。
    Typing,
    /// 跨行、选取、替换、历史等需保留键盘边距的操作。
    Command,
    Other,
}

impl FollowFrom {
    fn input(keyed: bool) -> Self {
        if keyed { Self::Command } else { Self::Other }
    }
}

/// 最近一次尚未完成的光标跟随。提交时记下输入方式，不能用下一键推断
/// 上一笔输入该留的边距。只有已显示估算帧才带有临时位置。
struct PreviewFollow {
    document: DocumentId,
    revision: u64,
    head: plinth_richtext::CharOffset,
    from: FollowFrom,
    provisional: Option<f32>,
}

impl PreviewFollow {
    fn matches(&self, doc: &plinth_editor::Document) -> bool {
        self.document == doc.id
            && self.revision == doc.revision
            && self.head.0 == doc.selection.head
    }
}

/// 当前标签的 Markdown 预览。
pub(crate) struct MarkdownPreview {
    /// 上一帧的绘制区域（分栏的右半边或整个编辑区）；不显示时为空矩形。
    pub area: plinth_render::Rect,
    /// 上次绘制正文时的视口。命中测试跟随已显示的内容，不能混入下一帧的位置。
    pub(crate) drawn: crate::ui::ScrollViewport,
    /// 上次绘制实际使用的原文版本，实时行有时已领先于语法树。
    presented: Option<presented::FrameSource>,
    /// 当前预览文档对应的路径（用于写作模式切回同一笔记时恢复滚动、属性折叠与排版缓存）。
    doc_path: Option<PathBuf>,
    /// 无窗口的解析、排版及交互状态。
    pub(crate) session: DocumentSession<DocumentId>,
    /// 仅用户操作和实际文档切换能推进的编辑状态。保留在界面侧，独立于排版缓存。
    pub(in crate::app) editing: lifecycle::Editing,
    /// 正在后台解析的版本号（`revision`）。
    pub(crate) pending: Option<u64>,
    /// 大文档预检和解析的有效期。切换标签、视图或解析选项时丢弃。
    large_parse: Option<Arc<()>>,
    /// 当前已解析修订的计数，后台任务完成前不变。
    large_budget: Option<plinth_editor::markdown_budget::Budget>,
    /// 分帧排版未完成时不向命中测试和编辑命令暴露半份布局。
    pub(crate) building: Option<plinth_richtext::layout::Building>,
    /// 时序回放用真实后台队列，直到测试主动轮询才接收结果。
    #[cfg(test)]
    pub(crate) background_only: bool,
    /// 首次为当前文档发起后台解析的时刻：在该文档拿到第一份解析结果前，用于配合
    /// [`App::holding_frame`] 保留上一帧，避免大文档切换时闪出一帧空白。
    pub(crate) first_parse_since: Option<(DocumentId, web_time::Instant)>,
    /// 已判断过是否自动聚焦的文档及当时是否为可编辑预览：每次切入文档（或切换为可编辑预览）
    /// 只判断一次，之后焦点移到侧栏、搜索框等处时不再被抢回编辑区。
    pub(crate) auto_focus_seen: Option<(DocumentId, bool)>,
    /// 最近一次解析当前文档所用的时间（含拼接整段文字）；尚未解析过时为 `None`。
    ///
    /// 决定可编辑的预览是否在界面线程上解析，见 [`INLINE_PARSE`]。
    pub(crate) cost: Option<std::time::Duration>,
    /// 各文档预览的滚动位置（逻辑像素），切换到其他标签再切回时保持不变。
    scrolls: HashMap<DocumentId, f32>,
    /// 等待解析时不要把估高写入阅读位置。主动滚动显式取消，切换文档时清空。
    preview_follow: Option<PreviewFollow>,
    /// 按路径保留的滚动位置，供写作模式关闭并重新打开同一笔记时恢复。
    path_scrolls: HashMap<PathBuf, f32>,
    pub(crate) property_layout_dirty: bool,
    pub(crate) property_focus: Option<DocumentId>,
    pub(crate) property_expanded: HashSet<DocumentId>,
    pub(crate) path_property_expanded: HashSet<PathBuf>,
    pub(crate) property_source: HashSet<DocumentId>,
    pub(crate) imported_property_types: properties::ImportedTypes,
    /// 排版缓存，见 `plinth_typeset::Memo`。
    pub memo: crate::app::preview::markdown::laid::Memo,
    /// 最近离开的文档的排版缓存，来回切换带图表/公式的笔记时直接复用。
    recent_memos: VecDeque<(PathBuf, crate::app::preview::markdown::laid::Memo)>,
    /// 图片缓存池（槽位、原始地址、内嵌媒体、待刷新队列和版本号）。
    pub(crate) images: images::ImagePool,
    /// 当前文档首次进入排版预览绘制阶段，允许为首屏可见本地图片同步解码避免首帧空白。
    pub(crate) first_paint_pending: bool,
    /// 已预探测的文档、解析代数、图片版本及所属工作区。
    pub(crate) preprobed_key: Option<(Option<DocumentId>, usize, u64, Option<PathBuf>)>,
    /// docx、EPUB 读取或转换失败的原因；没有失败时为 `None`。
    pub failed: Option<String>,
    /// EPUB 的目录，在侧栏的大纲中列出；不是 EPUB 或尚未转换完时为 `None`。
    pub contents: Option<Arc<[TocEntry]>>,
    /// 各本书的阅读位置。
    book: book::BookPlaces,
    /// 被点击后开合状态与原文相反的折叠块（`<details>`），见 `PreviewAction::ToggleDetails`。
    pub toggled: HashSet<u64>,
    /// 刚点击的折叠块标识：只重排其所在的块。
    pub toggled_now: Option<u64>,
    /// 点击 `其他.md#标题` 打开的文档与目标标题：该文档排版完成后滚动到该标题。
    pub pending_anchor: Option<(DocumentId, String)>,
    /// 关闭图片灯箱时若窗口宽度刚发生变化，待下一帧排版后恢复相对位置。
    pub(crate) pending_image_return: Option<(DocumentId, viewer::ImageOpenAnchor)>,
    source_heading: Option<source_heading::SourceHeading>,
    /// 大纲、符号面板或外部链接跳转到全文预览文档时的待定位目标（文档 ID、原文字符节偏移、原文行号、是否脉冲高亮）：
    /// 退出实时语法编辑展开或首次排版完成后执行平滑滚动。
    pub(crate) pending_source_jump: Option<(DocumentId, Option<usize>, usize, bool)>,
    pub(crate) link_sources: HashMap<DocumentId, DocumentId>,
    pub(crate) standalone_diagram: Option<(DocumentId, u64, viewer::DiagramView)>,
    /// 最近一次横向滚动的表格：（顶层块序号，块中表格的序号），见 `view::markdown` 的
    /// `Laid::hscroll`。
    pub last_table: Option<(usize, usize)>,
    /// 左侧标题指示条与展开目录的状态机。
    pub(crate) toc: toc::TocPanel,
    /// 分帧排版的状态。
    catch_up: scroll::CatchUp,
    /// 跳转到的脚注或脚注引用在正文中的底色：范围（上边缘和高度，相对内容顶部，逻辑像素）与
    /// 淡出的时钟。
    pub anchor_flash: Option<((f32, f32), crate::app::animation::Clock)>,
    /// 全屏查看中的图；未打开全屏查看时为 `None`。
    pub diagram: Option<DiagramView>,
    /// 鼠标所在代码块在 `codes` 中的序号。
    pub code_hover: Option<usize>,
    /// 当前文档中刚复制的代码块的源码起点与反馈到期时间。
    pub(crate) copied_code: Option<(usize, web_time::Instant)>,
    /// 鼠标所在图片的范围（窗口坐标）。
    pub(crate) image_hover: Option<plinth_render::Rect>,
    /// 鼠标所在源码抽屉 / 悬停目标的字节范围（变化时触发重绘）。
    pub(crate) source_hover: Option<std::ops::Range<usize>>,
    /// 开关源码抽屉后跳过一帧旧光标锚定，下方源码只在插入点出界时滚动。
    pub(crate) suppress_caret_scroll_once: bool,
    /// 鼠标在可编辑表格边缘或角落控件上的悬停状态。
    pub(crate) table_hover: Option<TableHover>,
    /// 正在拖动重排表格行/列的状态。
    pub(crate) table_drag: Option<table::TableHandleDrag>,
    /// 表格行/列拖拽让位、灰槽与松手归位弹簧状态。
    pub(crate) table_drag_fx: table_drag_fx::TableDragFx,
    /// 可编辑表格中的矩形单元格选区。
    pub(crate) table_selection: Option<TableSelection>,
    /// 左侧块级手柄、块级选区、块拖拽重排及边缘框选状态。
    pub(crate) blocks: block_ops::BlockUiState,
    /// Hit-test regions for collapsible heading chevrons and collapsed `⋯` pills.
    pub(crate) heading_fold_hits: Vec<heading_folds::HeadingFoldHit>,
    /// Currently hovered heading fold hit index.
    pub(crate) hover_heading_fold: Option<usize>,
    /// Currently hovered heading row index (reveals trailing fold chevron).
    pub(crate) hover_heading_row: Option<usize>,
    /// 上一帧排版的总高度（逻辑像素），滚动时据此限制范围。
    pub height: f32,
    /// 选中的文字：起点和终点（整份文字里的字符偏移，见 `laid::Laid::text`）。
    pub selection: Option<(VisualOffset, VisualOffset)>,
    /// 最近一次点击是否在预览上：为真时分栏中的 ⌘C、⌘A、⌘F 作用于预览；点击左侧文字后
    /// 恢复为作用于文字。
    pub focused: bool,

    /// 查找用的文字：预览的整段文字装入一个不显示的文档，查找条按普通文档的方式查找。
    ///
    /// 重新排版时作废，需要查找时重新装入。
    pub find_doc: Option<plinth_editor::Document>,
    /// `find_doc` 的装入次数：每次装入使用新的文档标识，原有的查找结果随之作废。
    find_serial: u64,
    /// 分栏时上一次两侧对齐的状态：文档、左侧文字的滚动行、预览的总高度。
    ///
    /// 左侧滚动（滚轮、光标移出屏幕、输入）或预览重排后，下一帧按左侧重新对齐右侧；
    /// 在右侧滚动时直接对齐左侧，并记录该状态。
    pub synced: Option<(DocumentId, f64, f32)>,
    /// 可编辑预览中拖动选择文字的状态。
    pub(crate) live_drag: Option<live_selection::LiveDrag>,
    /// 可编辑预览的交互与导航状态（空段收回、目标列、折行归属、编辑态和光标跟随）。
    /// 下一次重排时各块滑动到新位置（见 [`BlockMotion`]）：表格工具增删行列后置位。
    ///
    /// 输入文字引起的重排不滑动，内容直接到位。
    pub slide: bool,
    /// 刚切换为只看预览的文档：排版完成后预览滚动到文字原来的滚动位置，见
    /// [`App::align_markdown_once`]。
    align: Option<DocumentId>,
    /// 重排后的过渡动画：各块从原位置滑动到新位置，新显示的标记淡入，见 [`BlockMotion`]。
    pub motion: Option<BlockMotion>,
    /// 测试中固定的 [`BlockMotion`] 已用时间，用于截取动画中间帧。
    #[cfg(test)]
    pub frozen: Option<std::time::Duration>,
    sender: mpsc::Sender<Done>,
    receiver: mpsc::Receiver<Done>,
    /// 补全链接地址的列表。
    pub(crate) suggest: suggest::Suggest,
    /// 鼠标选中文字后的选区，选区不变时显示格式工具栏。
    pub(crate) toolbar: Option<(DocumentId, plinth_core::Selection)>,
    pub(crate) toolbar_left: Option<f32>,
    /// 纯净写作模式下光标停留处的待应用行内格式状态。
    pub(crate) seamless: plinth_richtext::seamless::SeamlessState<DocumentId>,
    /// 纯净写作模式下鼠标悬停链接时弹出的轻量操作条。
    pub(crate) link_hover: Option<seamless::LinkHoverCard>,
    /// 纯净写作模式下打开的链接编辑浮层。
    pub(crate) link_popover: Option<seamless::LinkPopover>,
    /// 纯净写作模式下打开的公式编辑浮层。
    pub(crate) math_popover: Option<seamless::MathPopover>,
    /// 正文链接的检查结果。
    pub(crate) links: links::LinkChecks,
    /// 右键点击的本地图片文件，供菜单「在新标签中打开图片」使用。
    pub(crate) menu_picture: Option<PathBuf>,
    pub(crate) menu_link: Option<(plinth_preview::note_links::LinkTarget, String)>,
    /// 右键点击的图片，供菜单「图片大小」使用。
    pub(crate) menu_image: Option<resize::ImageAt>,
    /// 右键点击拼写波浪线单词时的纠错上下文。
    pub(crate) menu_spell: Option<spell::SpellContextMenu>,
    /// 当前会话内各文档、各表格块自定义的列宽（按顶层块序号索引，仅保存在内存中）。
    pub(crate) table_col_widths: HashMap<DocumentId, HashMap<usize, Vec<f32>>>,
    /// `table_col_widths` 的单调版本号，用于在重排与缓存复用时识别列宽变化。
    pub(crate) table_widths_rev: u64,
    /// 正在进行的表格列宽拖拽状态。
    pub(crate) table_col_resize: Option<table::TableColResize>,
    /// 非侵入式视图装饰层（搜索高亮、断链诊断、批注、AI 原位预览等），随编辑自动同步锚点。
    /// `decorations` 最近一次同步对应的文档版本号。
    decorations_revision: Option<u64>,
    /// `DecorationLayer::Search` 最近一次同步时的缓存键（文档、版本、匹配摘要、主题）。
    search_deco_key: Option<(DocumentId, u64, u64)>,
    /// `DecorationLayer::Diagnostic` 最近一次同步时的缓存键（文档、解析指针、校验代数、主题颜色）。
    diag_deco_key: Option<(DocumentId, usize, u64, [u32; 4])>,
    /// `DecorationLayer::SpellCheck` 最近一次同步时的缓存键（文档、版本号、词典摘要、颜色）。
    pub(crate) spell_deco_key: Option<(DocumentId, u64, u64, [u32; 4])>,
    /// 当前文档是否包含 Base 嵌入块的按 `(doc, parse_serial)` 缓存，避免每帧递归遍历整棵 AST。
    base_embeds_cache: Option<(Option<DocumentId>, usize, bool)>,
}

/// 可编辑的预览重排后的过渡动画。
///
/// 显示原文的块改变外观或表格删除一行后，各顶层块从原绘制位置滑动到新位置，高度变化的块按
/// 过渡中的高度裁剪；仅移动光标（未修改文字）时，新显示的标记和围栏淡入。输入文字时不淡入，
/// 否则每输入一个字符，标记都会闪烁一次。
pub(crate) struct BlockMotion {
    /// 过渡动画的时钟。
    pub clock: crate::app::Clock,
    /// 各顶层块（按新排版的序号）起始时相对新位置向下的偏移（逻辑像素，向上时为负）。
    pub from: Vec<f32>,
    /// 淡入的项。
    pub fading: Fading,
    /// 刚显示原文的块中渲染结果的偏移，见 [`Moves::inner`]。
    pub inner: Vec<(usize, u32, f32)>,
    /// 刚恢复排版的块原来的原文，在原处淡出。
    pub leaving: Vec<laid::Leaving>,
}

impl BlockMotion {
    /// 返回第 `block` 块恢复排版前的原文。
    pub fn leaving(&self, block: usize) -> Option<&laid::Leaving> {
        self.leaving.iter().find(|l| l.block == block)
    }

    /// 返回第 `block` 块中渲染结果的第一项和当前偏移（逻辑像素）。
    pub fn inner(&self, block: usize) -> Option<(usize, f32)> {
        let i = self.inner.binary_search_by_key(&block, |(b, ..)| *b).ok()?;
        let (_, first, d) = self.inner[i];
        Some((first as usize, d * (1.0 - self.clock.progress())))
    }

    /// 返回第 `block` 块当前相对新位置向下的偏移（逻辑像素）。
    pub fn offset(&self, block: usize) -> f32 {
        self.from
            .get(block)
            .map_or(0.0, |d| d * (1.0 - self.clock.progress()))
    }

    /// 是否仍有块未到达新位置。
    pub fn moving(&self) -> bool {
        self.from.iter().any(|d| d.abs() >= 0.5) || !self.inner.is_empty()
    }

    /// 返回第 `block` 块中淡入的项。
    pub fn fading(&self, block: usize) -> &[usize] {
        self.fading
            .binary_search_by_key(&block, |(b, _)| *b)
            .map_or(&[], |i| &self.fading[i].1)
    }
}

impl Default for MarkdownPreview {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            session: DocumentSession::default(),
            editing: lifecycle::Editing::default(),
            doc_path: None,
            pending: None,
            large_parse: None,
            large_budget: None,
            building: None,
            #[cfg(test)]
            background_only: false,
            first_parse_since: None,
            auto_focus_seen: None,
            cost: None,
            scrolls: HashMap::new(),
            preview_follow: None,
            path_scrolls: HashMap::new(),
            property_layout_dirty: false,
            property_focus: None,
            property_expanded: HashSet::new(),
            path_property_expanded: HashSet::new(),
            property_source: HashSet::new(),
            imported_property_types: properties::ImportedTypes::default(),
            last_table: None,
            memo: Default::default(),
            recent_memos: VecDeque::new(),
            images: images::ImagePool::default(),
            first_paint_pending: true,
            preprobed_key: None,
            failed: None,
            contents: None,
            book: book::BookPlaces::default(),
            toggled: HashSet::new(),
            toggled_now: None,
            pending_anchor: None,
            pending_image_return: None,
            source_heading: None,
            pending_source_jump: None,
            link_sources: HashMap::new(),
            standalone_diagram: None,
            toc: toc::TocPanel::default(),
            catch_up: scroll::CatchUp::default(),
            anchor_flash: None,
            diagram: None,
            code_hover: None,
            copied_code: None,
            image_hover: None,
            source_hover: None,
            suppress_caret_scroll_once: false,
            table_hover: None,
            table_drag: None,
            table_drag_fx: table_drag_fx::TableDragFx::default(),
            table_selection: None,
            blocks: block_ops::BlockUiState::default(),
            area: plinth_render::Rect::default(),
            drawn: Default::default(),
            presented: None,
            height: 0.0,
            selection: None,
            focused: false,
            find_doc: None,
            find_serial: 0,
            synced: None,
            live_drag: None,
            slide: false,
            align: None,
            motion: None,
            #[cfg(test)]
            frozen: None,
            sender,
            receiver,
            suggest: Default::default(),
            links: Default::default(),
            toolbar: None,
            toolbar_left: None,
            seamless: Default::default(),
            link_hover: None,
            link_popover: None,
            math_popover: None,
            menu_picture: None,
            menu_link: None,
            menu_image: None,
            menu_spell: None,
            table_col_widths: HashMap::new(),
            table_widths_rev: 0,
            table_col_resize: None,
            heading_fold_hits: Vec::new(),
            hover_heading_fold: None,
            hover_heading_row: None,
            decorations_revision: None,
            search_deco_key: None,
            diag_deco_key: None,
            spell_deco_key: None,
            base_embeds_cache: None,
        }
    }
}

impl MarkdownPreview {
    /// 复制、查找与绘制都按可见文字的顺序读取，保留原选区的拖拽方向。
    pub(crate) fn selected_offsets(&self) -> Option<(usize, usize)> {
        self.selection.map(|(a, b)| (a.min(b).0, a.max(b).0))
    }

    pub(crate) fn parsed_version(&self) -> Option<MarkdownVersion> {
        Some(MarkdownVersion {
            doc: self.session.doc_id?,
            revision: self.session.checked_revision?,
            parse_serial: self.session.parse_serial,
        })
    }

    /// 标签 `id` 关闭后释放其按 ID 索引的滚动与属性面板状态（按路径记忆的仍保留）。
    pub(crate) fn forget(&mut self, id: DocumentId) {
        self.pending_anchor.take_if(|(doc, _)| *doc == id);
        self.pending_image_return.take_if(|(doc, _)| *doc == id);
        self.session.live.forget_doc(id);
        self.editing.revisit.forget(id);
        self.pending_source_jump
            .take_if(|(doc, _, _, _)| *doc == id);
        self.link_sources
            .retain(|target, source| *target != id && *source != id);
        self.scrolls.remove(&id);
        self.property_expanded.remove(&id);
        self.property_source.remove(&id);
        self.session.folds.remove_doc(id);
        if self.table_col_widths.remove(&id).is_some() {
            self.table_widths_rev = self.table_widths_rev.wrapping_add(1);
        }
    }

    /// 文件或目录重命名/移动后，同步迁移按路径记忆的预览滚动位置、属性展开态和排版缓存。
    pub(crate) fn relocate_paths(&mut self, from: &Path, to: &Path) {
        let to_canon = plinth_editor::canonical_path(to);
        let from_canon = plinth_editor::canonical_source(from, &to_canon);
        let rebase_one = |path: &Path| -> Option<PathBuf> {
            for (src, dst) in [(from, to), (&from_canon, &to_canon)] {
                if let Ok(rest) = path.strip_prefix(src) {
                    return Some(if rest.as_os_str().is_empty() {
                        dst.to_path_buf()
                    } else {
                        dst.join(rest)
                    });
                }
            }
            None
        };

        if let Some(current) = self.doc_path.as_deref()
            && let Some(next) = rebase_one(current)
        {
            self.doc_path = Some(next);
        }
        let scroll_keys: Vec<PathBuf> = self.path_scrolls.keys().cloned().collect();
        for old in scroll_keys {
            if let Some(new) = rebase_one(&old)
                && new != old
                && let Some(y) = self.path_scrolls.remove(&old)
            {
                self.path_scrolls.insert(new, y);
            }
        }
        let expanded_keys: Vec<PathBuf> = self.path_property_expanded.iter().cloned().collect();
        for old in expanded_keys {
            if let Some(new) = rebase_one(&old)
                && new != old
                && self.path_property_expanded.remove(&old)
            {
                self.path_property_expanded.insert(new);
            }
        }
        for (path, _) in &mut self.recent_memos {
            if let Some(new) = rebase_one(path) {
                *path = new;
            }
        }
        self.links.clear();
        self.images
            .evict_paths(false, &[from.to_path_buf(), to.to_path_buf()]);
    }

    /// 整篇替换或重新载入磁盘版本后，重置文档 `id` 的块级排版缓存与瞬时交互状态。
    pub(crate) fn reset_doc_transients(&mut self, id: DocumentId) {
        self.session.live.forget_doc(id);
        self.editing.revisit.forget(id);
        if self.session.doc_id == Some(id) {
            self.editing.leave();
        }
        if self.table_col_widths.remove(&id).is_some() {
            self.table_widths_rev = self.table_widths_rev.wrapping_add(1);
        }
        if self.session.doc_id == Some(id) {
            self.first_paint_pending = true;
            self.preprobed_key = None;
            self.table_hover = None;
            self.table_selection = None;
            self.table_drag = None;
            self.table_drag_fx.clear();
            self.table_col_resize = None;
            self.blocks.clear();
            self.heading_fold_hits.clear();
            self.hover_heading_fold = None;
            self.hover_heading_row = None;
            self.last_table = None;
            self.toggled.clear();
            self.toggled_now = None;
            self.memo = Default::default();
            if let Some(path) = self.doc_path.as_ref() {
                self.recent_memos.retain(|(p, _)| p != path);
            }
            self.selection = None;
            self.toolbar = None;
            self.toolbar_left = None;
            self.seamless.clear();
            self.link_hover = None;
            self.link_popover = None;
            self.math_popover = None;
            self.find_doc = None;
            self.motion = None;
            self.decorations_revision = None;
            self.search_deco_key = None;
            self.diag_deco_key = None;
        }
    }

    /// 和 `other` 交换各本书的阅读位置。
    pub(super) fn trade_places(&mut self, other: &mut MarkdownPreview) {
        std::mem::swap(&mut self.book, &mut other.book);
    }

    /// Only persist the committed position, never the estimate while layout is pending.
    pub(in crate::app) fn session_view(&self, id: DocumentId) -> Option<(f32, bool)> {
        let y = self.scrolls.get(&id).copied().unwrap_or_default().max(0.);
        let expanded = self.property_expanded.contains(&id);
        (y > 0. || expanded).then_some((y, expanded))
    }

    pub(in crate::app) fn restore_view(&mut self, id: DocumentId, (y, expanded): (f32, bool)) {
        self.scrolls.insert(id, y);
        if expanded {
            self.property_expanded.insert(id);
        }
    }

    /// 返回当前文档预览的滚动位置（逻辑像素）。
    pub fn scroll(&self) -> f32 {
        if let Some(offset) = self.preview_follow.as_ref().and_then(|p| p.provisional) {
            return offset;
        }
        self.session
            .doc_id
            .and_then(|id| self.scrolls.get(&id))
            .copied()
            .unwrap_or(0.0)
    }

    /// 返回最大滚动位置（逻辑像素）：内容高于预览区域的部分，不小于 0。
    pub fn max_scroll(&self) -> f32 {
        (self.height - self.area.h).max(0.0)
    }

    /// 滚动到 `y`（逻辑像素），限制在内容范围内。
    pub fn scroll_to(&mut self, y: f32) {
        self.set_scroll(y.clamp(0.0, self.max_scroll()));
    }

    /// 把当前文档预览的滚动位置设为 `y`（逻辑像素），不限制范围。
    ///
    /// 供绘制前后换入、恢复过渡中的位置使用；其他情况用 [`Self::scroll_to`]。
    pub(crate) fn set_scroll(&mut self, y: f32) {
        self.preview_follow = None;
        if let Some(id) = self.session.doc_id {
            self.scrolls.insert(id, y);
        }
        if let Some(path) = self.doc_path.as_ref() {
            if y > 0.0 {
                if self.path_scrolls.len() >= RECENT_DOC_STATES
                    && !self.path_scrolls.contains_key(path)
                {
                    self.path_scrolls.clear();
                }
                self.path_scrolls.insert(path.clone(), y);
            } else {
                self.path_scrolls.remove(path);
            }
        }
    }

    /// 丢弃已读取的图片（联网设置改变时调用）：下次绘制时重新排版并重新读取。
    pub fn forget_images(&mut self) {
        self.images.forget();
    }

    /// 失效公式解析与排版缓存（测试更改全局数学宏表后调用）。
    #[cfg(test)]
    pub(crate) fn invalidate_math_caches(&mut self) {
        self.memo = Default::default();
        self.recent_memos.clear();
        self.session.invalidate_parsed();
        self.cancel_parse();
        self.base_embeds_cache = None;
    }

    /// 按 `(doc, parse_serial)` 缓存当前已解析文档是否包含 Base 嵌入块，避免每帧遍历整棵 AST。
    pub(crate) fn has_base_embeds_cached(&mut self, parsed: &Markdown) -> bool {
        let doc = self.session.doc_id;
        let serial = self.session.parse_serial;
        if let Some((cached_doc, cached_serial, has)) = self.base_embeds_cache
            && cached_doc == doc
            && cached_serial == serial
        {
            return has;
        }
        let has = crate::app::preview::base::markdown_has_base_embeds(parsed);
        self.base_embeds_cache = Some((doc, serial, has));
        has
    }

    fn cancel_parse(&mut self) {
        self.pending = None;
        self.large_parse = None;
        self.first_parse_since = None;
    }

    /// 统一提交解析结果并同步版本、代数与耗时。
    pub(super) fn commit_parsed(
        &mut self,
        revision: u64,
        parsed: Option<markdown::Markdown>,
        cost: Option<std::time::Duration>,
    ) {
        if let Some(cost) = cost {
            self.cost = Some(cost);
        }
        self.cancel_parse();
        self.large_budget = None;
        self.session.commit_parsed(revision, parsed);
    }

    /// 统一提交原位增量重解析结果并同步版本与代数。
    pub(super) fn commit_reparse(&mut self, revision: u64) {
        self.cancel_parse();
        self.session.commit_reparse(revision);
    }

    /// 同一文档较早的解析仍可用于映射，其他文档的修订号则不可比较。
    fn checked_revision_for(&self, id: DocumentId) -> Option<u64> {
        self.session
            .checked_revision
            .filter(|_| self.session.doc_id == Some(id))
    }

    pub(crate) fn is_checked(&self, doc: &plinth_editor::Document) -> bool {
        self.checked_revision_for(doc.id) == Some(doc.revision)
    }

    /// 只供允许解析落后于原文的调用方使用。
    pub(crate) fn parsed_for(&self, id: DocumentId) -> Option<&Markdown> {
        self.session
            .parsed
            .as_deref()
            .filter(|_| self.session.doc_id == Some(id))
    }

    /// 将预览切换为文档 `doc`（不再显示预览时为 `None`）。
    ///
    /// 释放上一个文档的解析结果与排版，但保留按路径记忆的滚动位置、属性折叠态、最近几篇的排版缓存
    /// （Mermaid/公式/代码高亮）以及有界数量的本地渲染图片，切回同一笔记时可首帧直接复用。
    pub(super) fn reset(&mut self, doc: Option<DocumentId>, path: Option<PathBuf>) {
        self.property_focus = None;
        self.anchor_flash = None;
        self.leave_book();
        if let Some(old_path) = self.doc_path.take() {
            if let Some(old_id) = self.session.doc_id
                && let Some(&y) = self.scrolls.get(&old_id)
            {
                if y > 0.0 {
                    if self.path_scrolls.len() >= RECENT_DOC_STATES
                        && !self.path_scrolls.contains_key(&old_path)
                    {
                        self.path_scrolls.clear();
                    }
                    self.path_scrolls.insert(old_path.clone(), y);
                } else {
                    self.path_scrolls.remove(&old_path);
                }
            }
            let old_memo = std::mem::take(&mut self.memo);
            self.recent_memos.retain(|(p, _)| p != &old_path);
            self.recent_memos.push_front((old_path, old_memo));
            self.recent_memos.truncate(RECENT_MEMOS);
        } else {
            self.memo = Default::default();
        }
        self.preview_follow = None;
        self.drawn = Default::default();
        self.presented = None;
        if self
            .pending_source_jump
            .is_some_and(|(id, _, _, _)| Some(id) != doc)
        {
            self.pending_source_jump = None;
        }
        self.doc_path = path.clone();
        if let (Some(id), Some(new_path)) = (doc, path.as_ref()) {
            if !self.scrolls.contains_key(&id)
                && let Some(&saved) = self.path_scrolls.get(new_path)
            {
                self.scrolls.insert(id, saved);
            }
            if self.path_property_expanded.contains(new_path) {
                self.property_expanded.insert(id);
            } else if self.property_expanded.contains(&id) {
                self.path_property_expanded.insert(new_path.clone());
            }
            if let Some(pos) = self.recent_memos.iter().position(|(p, _)| p == new_path)
                && let Some((_, memo)) = self.recent_memos.remove(pos)
            {
                self.memo = memo;
            }
        }
        self.take_source_drawer();
        self.editing.leave();
        self.session.reset(doc);
        self.large_budget = None;
        self.building = None;
        self.base_embeds_cache = None;
        self.cancel_parse();
        self.cost = None;
        self.code_hover = None;
        self.copied_code = None;
        self.image_hover = None;
        self.source_hover = None;
        self.table_hover = None;
        self.table_selection = None;
        self.table_drag = None;
        self.table_drag_fx.clear();
        self.table_col_resize = None;
        self.blocks.clear();
        self.heading_fold_hits.clear();
        self.hover_heading_fold = None;
        self.hover_heading_row = None;
        self.live_drag = None;
        self.suggest.reset_for_doc_change();
        self.toolbar = None;
        self.toolbar_left = None;
        self.seamless.clear();
        self.link_hover = None;
        self.link_popover = None;
        self.math_popover = None;
        self.selection = None;
        self.find_doc = None;
        self.motion = None;
        self.images.reset(doc.is_some());
        self.first_paint_pending = doc.is_some();
        self.preprobed_key = None;
        self.failed = None;
        self.contents = None;
        self.decorations_revision = None;
        self.search_deco_key = None;
        self.diag_deco_key = None;
    }
}

impl App {
    /// 校验动作创建时的版本，不能只比较当前解析和编辑器，二者可能已经一起领先了命中区。
    pub(in crate::app) fn markdown_version_matches(
        &self,
        version: Option<MarkdownVersion>,
    ) -> bool {
        let Some(version) = version else {
            return false;
        };
        self.preview.markdown.parsed_version() == Some(version)
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.id == version.doc && doc.revision == version.revision)
    }

    pub(in crate::app) fn markdown_hits_current(&self) -> bool {
        self.markdown_version_matches(self.hits.markdown_version)
    }

    /// 返回当前标签显示 Markdown 预览的区域（分栏的右半边或整个编辑区）；不显示时返回 `None`。
    pub(crate) fn markdown_shown_area(&self) -> Option<plinth_render::Rect> {
        let doc = self.editor.active()?;
        // docx、EPUB 和内容已取回的阅读标签没有源代码可切换，总是以整个编辑区显示阅读视图。
        let reading = matches!(doc.reading, Some(plinth_editor::Reading::Ready(_)));
        let converted =
            (doc.unsupported.as_ref()).is_some_and(plinth_editor::Unsupported::reads_as_markdown);
        if converted || reading {
            return Some(self.layout.editor);
        }
        if !matches!(
            doc.preview_kind(),
            Some(PreviewKind::Markdown | PreviewKind::Html)
        ) {
            return None;
        }
        match doc.preview_mode() {
            PreviewMode::Split if self.layout.split.w > 0.0 => Some(self.layout.split),
            PreviewMode::Preview => Some(self.layout.editor),
            _ => None,
        }
    }

    /// Markdown 排版视图默认不显示行号；不影响源码编辑区的设置。
    pub(crate) fn markdown_line_numbers_on(&self) -> bool {
        self.config.markdown_line_numbers == Some(true)
    }

    /// Markdown 预览左侧是否显示页内标题大纲指示条，默认开启。
    pub(crate) fn markdown_outline_on(&self) -> bool {
        self.config.markdown_outline != Some(false)
    }

    /// 代码块行号独立于预览左侧的原文行号，默认关闭。
    pub(crate) fn markdown_code_line_numbers_on(&self) -> bool {
        self.config.markdown_code_line_numbers == Some(true)
    }

    /// 富文本写作时是否隐藏 Markdown 原始语法符号（`*`、`#`、链接地址等）。
    pub(crate) fn markdown_hide_syntax(&self) -> bool {
        self.config.markdown_hide_syntax == Some(true)
    }

    /// 当前标签是否为可直接编辑的 Markdown 预览（只看预览）。
    pub(crate) fn markdown_live(&self) -> bool {
        self.markdown_shown_area()
            .is_some_and(|a| a == self.layout.editor)
            && self
                .editor
                .active()
                .is_some_and(|d| d.edits_text() && d.readonly_reason().is_none())
    }

    /// 重排后开始过渡动画（见 [`BlockMotion`]）。
    ///
    /// 各块从偏移 `from` 处滑动到新位置，`fading` 中的项淡入。
    ///
    /// 没有需要移动或淡入的内容、或动态效果关闭时不开始动画，直接绘制新的排版。
    pub(crate) fn start_markdown_motion(&mut self, moves: Moves) {
        let Moves {
            from,
            fading,
            inner,
            leaving,
        } = moves;
        let still = from.iter().all(|d| d.abs() < 0.5);
        if still && fading.is_empty() && inner.is_empty() && leaving.is_empty() {
            self.preview.markdown.motion = None;
            return;
        }
        let motion = |clock| BlockMotion {
            clock,
            from,
            fading,
            inner,
            leaving,
        };
        #[cfg(test)]
        if let Some(at) = self.preview.markdown.frozen {
            let clock = crate::app::Clock::frozen(at, crate::app::animation::MARKDOWN_MOTION);
            self.preview.markdown.motion = Some(motion(clock));
            return;
        }
        self.preview.markdown.motion = self
            .clock(crate::app::animation::MARKDOWN_MOTION)
            .map(motion);
    }
}

#[cfg(test)]
pub(in crate::app) mod test_evidence;
#[cfg(test)]
mod tests;
