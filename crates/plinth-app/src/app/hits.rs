//! 本帧绘制的输出：各区域在绘制时记录的可点击范围与位置，供点击、悬停和滚动的命中测试使用。
//!
//! 这些数据每帧重建，不属于持久状态；没有绘制的区域在该帧没有命中范围。

use super::*;

/// Quick action buttons drawn on hovered directory rows in the file tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeRowAction {
    /// Create a new note inside the hovered directory.
    NewNote,
    /// Open the directory context menu anchored under `…`.
    More,
}

/// 源码模式表格浮窗上的操作按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceTableAction {
    /// 格式化并对齐当前 GFM 表格。
    Align,
}

/// 源码模式围栏代码块右上角浮动操作条上的按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceFenceAction {
    /// 复制代码块正文（参数为起始围栏行号）。
    Copy(usize),
    /// 全屏预览 Mermaid 图表（参数为起始围栏行号）。
    PreviewMermaid(usize),
}

impl SourceFenceAction {
    pub(crate) fn open_line(self) -> usize {
        match self {
            Self::Copy(line) | Self::PreviewMermaid(line) => line,
        }
    }
}

/// 本帧绘制的可编辑表格几何信息，供边缘悬停控件与弹出菜单使用。
pub(crate) use plinth_richtext::table::TableHit;

/// 顶栏声明式控件的命中动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TopBarHit {
    History(HistoryStep),
}

/// 右上角提示条声明式命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeHit {
    /// 提示条卡片主体（拦截穿透点击）。
    Card,
    /// 提示条右侧操作按钮。
    Button,
}

/// 冲突卡片声明式命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConflictHit {
    /// 冲突卡片主体（拦截穿透点击）。
    Card,
    /// 冲突卡片操作按钮。
    Action(ConflictAction),
}

/// 磁盘已删除提示卡片声明式命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeletedHit {
    /// 已删除提示卡片主体（拦截穿透点击）。
    Card,
    /// 已删除提示卡片操作按钮。
    Action(DeletedAction),
}

/// 状态栏可交互项与悬浮胶囊底板的命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusHit {
    /// 悬浮胶囊背景（拦截穿透点击）。
    Capsule,
    /// 状态栏可点击项。
    Item(StatusItem),
}

/// 补全建议浮层卡片与各建议行的声明式命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SuggestHit {
    /// 补全卡片主体（拦截穿透点击与滚轮）。
    Card,
    /// 第 `usize` 条建议行。
    Row(usize),
}

/// 选区格式工具栏的声明式命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectionBarHit {
    /// 工具栏卡片主体（拦截穿透点击）。
    Card,
    /// 工具栏格式按钮。
    Tool(crate::app::preview::markdown::toolbar::Tool),
}

/// 侧栏标题行（项目切换按钮、文件树工具栏与折叠菜单按钮）的命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarHeaderHit {
    Project,
    Tool(crate::layout::TreeTool),
    More,
}

/// 右栏标题切换器与本帧可见的面板或模板。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelHit {
    More,
    Tool(workspace::right_sidebar::tools::Tool),
    Item(usize),
    Fold(usize),
    Back,
    LinksFilter(workspace::right_sidebar::tools::LinksFilter),
    Sort,
    Tree,
    Selector,
    Panel(usize),
    Action(usize),
}

#[derive(Default)]
pub(crate) struct PanelHits {
    pub(crate) rows: plinth_cpui::HitMap<PanelHit>,
    /// 仅记录实际省略了名称或详情的可见行。
    pub(crate) truncated: Vec<usize>,
    /// Only the fully visible, highlighted row of the last frame can be invoked by keyboard.
    pub(crate) keyboard: Option<PanelHit>,
    pub(crate) max_scroll: f32,
    pub(crate) scrollbar: Option<(Rect, f32)>,
    pub(crate) target: Option<workspace::templates::PluginTemplateTarget>,
}

impl PanelHits {
    pub(crate) fn at(&self, x: f32, y: f32) -> Option<PanelHit> {
        self.rows.at(x, y).copied()
    }

    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.truncated.clear();
        self.keyboard = None;
        self.max_scroll = 0.;
        self.scrollbar = None;
        self.target = None;
    }
}

/// 本帧绘制时记录的可点击范围与位置。
#[derive(Default)]
pub struct Hits {
    /// 开始页上可点击的区域，绘制时记录。
    ///
    /// 同一位置有两个区域时（最近列表的一行及其 ✕，设置行及其更新按钮），后追加者优先命中。
    pub(crate) start: plinth_cpui::HitMap<StartAction>,
    /// 无法打开的文件的占位页上，各按钮的位置。
    pub(crate) placeholder: plinth_cpui::HitMap<PlaceholderAction>,
    /// 已折叠行末尾 `⋯` 的可点击区域和行号，绘制时记录，点击后展开。
    pub(crate) folded: plinth_cpui::HitMap<usize>,
    /// 超长行截断说明中「显示整行」的可点击区域和行号，绘制时记录。
    pub(crate) long_lines: plinth_cpui::HitMap<usize>,
    /// 源码模式表格列名胶囊中的快捷操作按钮命中表。
    pub(crate) source_table_actions: plinth_cpui::HitMap<SourceTableAction>,
    /// 源码模式任务复选框 `[ ]` / `[x]` 的点击区域及内部状态字符偏移。
    pub(crate) source_tasks: plinth_cpui::HitMap<usize>,
    /// 源码模式围栏代码块浮动按钮命中表。
    pub(crate) source_fence_actions: plinth_cpui::HitMap<SourceFenceAction>,
    /// 源码模式可见围栏代码块色带命中表（映射到起始围栏行号）。
    pub(crate) source_fence_blocks: plinth_cpui::HitMap<usize>,
    /// 冲突卡片及其按钮的声明式命中表；当前文档没有冲突时为空。
    pub(crate) conflict_card: plinth_cpui::HitMap<ConflictHit>,
    /// 磁盘已删除提示卡片及其按钮的声明式命中表；未显示时为空。
    pub(crate) deleted_card: plinth_cpui::HitMap<DeletedHit>,
    /// 侧栏标题行（项目名按钮、文件树工具栏与折叠「⋯」按钮）的命中表。
    pub(crate) sidebar_header: plinth_cpui::HitMap<SidebarHeaderHit>,
    pub(crate) panel: PanelHits,
    /// 差异标签中的可点击区域（标题栏按钮、折叠的行），绘制时更新。
    pub(crate) diff: plinth_cpui::HitMap<DiffTarget>,
    /// 状态栏可点击项与悬浮胶囊底板的命中表。
    pub(crate) status: plinth_cpui::HitMap<StatusHit>,
    /// 状态栏路径中各段的可点击区域，以及段序号。
    pub(crate) crumbs: plinth_cpui::HitMap<usize>,
    /// 顶栏声明式控件的命中表。
    pub(crate) top_bar: plinth_cpui::HitMap<TopBarHit>,
    /// 表单对话框标题栏关闭按钮与底部按钮组的声明式命中表。
    pub(crate) dialog_parts: plinth_cpui::HitMap<crate::layout::DialogPart>,
    /// 合并显示的目录在屏幕上的横向范围，绘制时测量。
    ///
    /// 各项依次为所在行的下标、左右边界（逻辑像素）和目录路径。
    pub(crate) tree_segments: Vec<(usize, f32, f32, PathBuf)>,
    /// Quick action buttons (`+` / `…`) rendered on hovered directory rows.
    pub(crate) tree_row_actions: plinth_cpui::HitMap<(usize, TreeRowAction)>,
    pub(crate) cloud_badges: plinth_cpui::HitMap<workspace::cloud::CloudStatus>,
    /// 选择面板本帧绘制的按钮区域，点击和悬停据此判定目标。
    pub(crate) picker_parts: plinth_cpui::HitMap<PickerPart>,
    /// 各标签的位置，按绘制顺序排列。
    pub(crate) tabs: Vec<TabHit>,
    /// 标签栏上各个按钮的位置，绘制时记下。
    pub(crate) terminal: plinth_cpui::HitMap<crate::app::terminal::HeaderHit>,
    /// 右上角提示条卡片与按钮的声明式命中表。
    pub(crate) notice: plinth_cpui::HitMap<NoticeHit>,
    /// 生成本帧命中区的 Markdown 快照。后台解析可以先于下一帧完成。
    pub(crate) markdown_version: Option<preview::markdown::MarkdownVersion>,
    /// 上一帧绘制的可展开源码抽屉 / 悬停按钮目标。
    pub(crate) markdown_source_targets: Vec<SourceTargetHit>,
    /// 上一帧绘制的源码抽屉 / 悬停操作按钮命中区。
    pub(crate) markdown_source_buttons: Vec<SourceButtonHit>,
    /// 上一帧绘制的 YAML 属性行背景范围：仅用于滚动搬运前判定光标是否悬停在属性行上。
    pub(crate) markdown_property_rows: Vec<plinth_render::Rect>,
    /// 预览内的强类型链接与内置控件命中区。
    pub(crate) markdown_links: Vec<(plinth_render::Rect, MarkdownHit)>,
    /// Indices in [`Self::markdown_links`] generated from `[TOC]` that jump directly on plain click.
    pub(crate) markdown_direct_links: Vec<usize>,
    /// Visible network placeholders. Their actions are separate from document links.
    pub(crate) markdown_remote_images: Vec<(Rect, plinth_typeset::RemoteImage)>,
    /// 上一帧在可编辑的预览中绘制的、原文可以改写的图片。
    pub(crate) markdown_images: Vec<crate::app::preview::markdown::resize::ImageAt>,
    /// 上一帧绘制的本地图片及其文件。
    pub(crate) markdown_pictures: Vec<(plinth_render::Rect, std::path::PathBuf)>,
    /// 上一帧绘制的代码块（屏幕坐标）：鼠标移入、移出时重绘，以显示或隐藏复制按钮。
    pub(crate) markdown_codes: Vec<plinth_render::Rect>,
    /// 上一帧由 `plinth-cpui` 绘制的块级装饰挂件操作按钮命中区域：`(按钮矩形, (装饰标识, 动作标识))`。
    pub(crate) markdown_widget_actions: Vec<(
        plinth_render::Rect,
        (plinth_richtext::DecorationId, std::sync::Arc<str>),
    )>,
    /// 编辑区顶部钉住的各行，绘制时记录，点击和悬停时使用。
    pub(crate) sticky: Vec<StickyRow>,
    /// 上一帧绘制了全屏按钮的图的源码。
    ///
    /// `ExpandDiagram` 命中项点击时从这里取源码，绘制时不必复制源码。
    pub(crate) markdown_expand: Option<std::sync::Arc<str>>,
    /// 上一帧绘制了滚动条的可横向滚动的表格；没有时为 `None`。
    ///
    /// 同一时刻只显示一个表格的滚动条：鼠标所在的表格，或最近一次横向滚动的表格。
    pub(crate) markdown_table_bar: Option<crate::app::preview::markdown::TableBar>,
    /// 上一帧绘制的可编辑表格命中区。
    pub(crate) markdown_tables: Vec<TableHit>,
    /// 上一帧 Markdown 预览左侧标题指示条与展开目录卡片的命中表。
    pub(crate) markdown_toc: plinth_cpui::HitMap<crate::app::preview::markdown::TocTarget>,
    /// 上一帧绘制的格式工具栏卡片与各按钮的命中表；未显示时为空。
    pub(crate) selection_bar: plinth_cpui::HitMap<SelectionBarHit>,
    /// 上一帧绘制的链接地址补全列表的卡片；没有画出列表时为 `None`。
    pub(crate) suggest_token: Option<(
        plinth_richtext::overlay::OverlayEpoch,
        plinth_richtext::overlay::TriggerId,
    )>,
    /// 上一帧绘制的链接地址补全列表的卡片与各建议行。
    pub(crate) suggest: plinth_cpui::HitMap<SuggestHit>,
    /// PDF 预览缩略图栏中各页的位置，以及点击后正文滚动到的位置（逻辑像素）。
    pub(crate) pdf_thumbs: plinth_cpui::HitMap<f32>,
    /// PDF 预览右下角工具栏上各按钮的位置。
    pub(crate) pdf_tools: plinth_cpui::HitMap<crate::app::preview::pdf::PdfTool>,
    /// 当前帧「快捷键」页中绘制出的按钮、链接和键帽上的 ×；位置随文字宽度而定，悬停和点击用
    /// 这里的。
    pub(crate) keys_parts: plinth_cpui::HitMap<crate::layout::SettingsPart>,
    /// 当前帧「扩展 (Beta)」卡片页中绘制出的按钮与开关；悬停和点击用这里的。
    pub(crate) extensions_parts: plinth_cpui::HitMap<crate::layout::SettingsPart>,
    /// Current-frame interactive parts recorded by declarative settings views and widgets.
    pub(crate) settings_parts: plinth_cpui::HitMap<crate::layout::SettingsPart>,
    /// 当前帧拖放覆盖层悬浮选项条与胶囊的命中表。
    pub(crate) drop_options: plinth_cpui::HitMap<crate::app::workspace::drop_plan::DropOverlayHit>,
}

impl Hits {
    pub(crate) fn suggest_card(&self) -> Option<Rect> {
        self.suggest.rect_of(&SuggestHit::Card)
    }

    pub(crate) fn project_rect(&self) -> Rect {
        self.sidebar_header
            .rect_of(&SidebarHeaderHit::Project)
            .unwrap_or_default()
    }

    pub(crate) fn tree_tool_count(&self) -> usize {
        self.sidebar_header
            .entries()
            .filter(|(_, hit)| matches!(hit, SidebarHeaderHit::Tool(_)))
            .count()
    }

    pub(crate) fn push_control(
        &mut self,
        rect: Rect,
        handle: plinth_richtext::overlay::ControlHandle,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.markdown_links
            .push((rect, MarkdownHit::Control(handle)));
    }

    pub(crate) fn control(&self, index: usize) -> Option<&plinth_richtext::overlay::ControlHandle> {
        match self.markdown_links.get(index)?.1 {
            MarkdownHit::Control(ref handle) => Some(handle),
            _ => None,
        }
    }

    pub(crate) fn link_target(
        &self,
        index: usize,
    ) -> Option<&plinth_preview::note_links::LinkTarget> {
        match self.markdown_links.get(index)?.1 {
            MarkdownHit::Link(ref target) => Some(target),
            _ => None,
        }
    }

    pub(crate) fn property_control(
        &self,
        index: usize,
    ) -> Option<&plinth_richtext::overlay::PropertyControl> {
        use plinth_richtext::overlay::ControlHandle;
        match self.control(index)? {
            ControlHandle::Property(property) => Some(property),
            _ => None,
        }
    }

    /// 清空全部记录，保留各列表已分配的内存；每帧开始绘制前调用。
    ///
    /// 字段在此逐个列出：新增字段而未在此处理时无法通过编译。
    pub(crate) fn clear(&mut self) {
        let Hits {
            start,
            placeholder,
            folded,
            long_lines,
            source_table_actions,
            source_tasks,
            source_fence_actions,
            source_fence_blocks,
            conflict_card,
            deleted_card,
            sidebar_header,
            panel,
            diff,
            status,
            crumbs,
            top_bar,
            dialog_parts,
            tree_segments,
            tree_row_actions,
            cloud_badges,
            picker_parts,
            tabs,
            terminal,
            notice,
            markdown_version,
            markdown_links,
            markdown_direct_links,
            markdown_source_targets,
            markdown_source_buttons,
            markdown_property_rows,
            markdown_images,
            markdown_remote_images,
            markdown_pictures,
            markdown_codes,
            markdown_widget_actions,
            sticky,
            markdown_expand,
            markdown_table_bar,
            markdown_tables,
            markdown_toc,
            suggest_token,
            suggest,
            selection_bar,
            pdf_thumbs,
            pdf_tools,
            keys_parts,
            extensions_parts,
            settings_parts,
            drop_options,
        } = self;
        start.clear();
        *suggest_token = None;
        selection_bar.clear();
        suggest.clear();
        placeholder.clear();
        folded.clear();
        long_lines.clear();
        source_table_actions.clear();
        source_tasks.clear();
        source_fence_actions.clear();
        source_fence_blocks.clear();
        conflict_card.clear();
        deleted_card.clear();
        sidebar_header.clear();
        panel.clear();
        diff.clear();
        status.clear();
        crumbs.clear();
        top_bar.clear();
        dialog_parts.clear();
        tree_segments.clear();
        tree_row_actions.clear();
        cloud_badges.clear();
        picker_parts.clear();
        tabs.clear();
        terminal.clear();
        notice.clear();
        *markdown_version = None;
        markdown_links.clear();
        markdown_direct_links.clear();
        markdown_source_targets.clear();
        markdown_source_buttons.clear();
        markdown_property_rows.clear();
        markdown_images.clear();
        markdown_remote_images.clear();
        markdown_pictures.clear();
        markdown_codes.clear();
        markdown_widget_actions.clear();
        sticky.clear();
        *markdown_expand = None;
        *markdown_table_bar = None;
        markdown_tables.clear();
        markdown_toc.clear();
        pdf_thumbs.clear();
        pdf_tools.clear();
        keys_parts.clear();
        extensions_parts.clear();
        settings_parts.clear();
        drop_options.clear();
    }
}

/// 可展开源码抽屉 / 悬停按钮的命中目标。
#[derive(Debug, Clone)]
pub(crate) struct SourceTargetHit {
    pub(crate) version: Option<preview::markdown::MarkdownVersion>,
    pub(crate) block: usize,
    pub(crate) rect: Rect,
    pub(crate) preview_rect: Option<Rect>,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) kind: plinth_typeset::SourceBlockKind,
    pub(crate) drawer_open: bool,
    pub(crate) text: std::sync::Arc<str>,
    pub(crate) image: Option<crate::app::preview::markdown::resize::ImageAt>,
    pub(crate) toggle_id: Option<u64>,
}

/// 悬停按钮或展开态抽屉右上角按钮种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceButtonKind {
    Zoom,
    ToggleSource,
    ToggleSplit,
    Copy,
    Close,
}

/// 上一帧绘制的源码按钮命中区。
#[derive(Debug, Clone)]
pub(crate) struct SourceButtonHit {
    pub(crate) rect: Rect,
    pub(crate) button: SourceButtonKind,
    pub(crate) target: SourceTargetHit,
}

/// Strongly typed hit entry for Markdown preview links and inline/block controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MarkdownHit {
    Link(plinth_preview::note_links::LinkTarget),
    Control(plinth_richtext::overlay::ControlHandle),
    Action(plinth_typeset::PreviewAction),
    Task(usize),
    CopyCode {
        source: usize,
        code: std::sync::Arc<str>,
    },
}
