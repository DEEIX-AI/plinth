//! 右侧检查器面板状态：标签切换、宽度调整、大纲复用与当前文档摘要计算。

use web_time::Instant;

use plinth_i18n::t;

use super::*;
use crate::app::workspace::outline::OutlineTarget;

/// 右侧检查器默认宽度（逻辑像素）。
pub(crate) const DEFAULT_INSPECTOR_WIDTH: f32 = 260.0;
/// 右侧检查器最小宽度（逻辑像素）。
pub(crate) const MIN_INSPECTOR_WIDTH: f32 = 220.0;
/// 右侧检查器标签切换条高度（逻辑像素）。
pub(crate) const INSPECTOR_TAB_BAR_H: f32 = 34.0;
/// 编辑区保留的最小宽度（逻辑像素）。
const MIN_EDITOR_WIDTH: f32 = 320.0;

/// 右侧检查器顶部标签页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    /// 文档大纲与标题树（P0 实装）。
    #[default]
    Outline,
    /// 当前文档路径、保存状态与字数统计（P0 实装）。
    Info,
    /// 反向链接与出链（规划占位）。
    Backlinks,
    /// YAML Front Matter 属性检查器（规划占位）。
    Properties,
    /// 当前文档引用的图片与附件清单（规划占位）。
    Attachments,
    /// 人类与外部 Agent 编辑归属汇总（规划占位）。
    Attribution,
}

impl InspectorTab {
    /// 全部标签，按从左到右顺序排列。
    pub const ALL: [InspectorTab; 6] = [
        InspectorTab::Outline,
        InspectorTab::Info,
        InspectorTab::Backlinks,
        InspectorTab::Properties,
        InspectorTab::Attachments,
        InspectorTab::Attribution,
    ];

    /// 标签的本地化标题，用于顶部标题栏。
    pub fn title(self) -> &'static str {
        self.short_label()
    }

    /// 标签条按钮文字。
    pub fn short_label(self) -> &'static str {
        match self {
            InspectorTab::Outline => t!("inspector-tab-outline"),
            InspectorTab::Info => t!("inspector-tab-info"),
            InspectorTab::Backlinks => t!("inspector-tab-backlinks"),
            InspectorTab::Properties => t!("inspector-tab-properties"),
            InspectorTab::Attachments => t!("inspector-tab-attachments"),
            InspectorTab::Attribution => t!("inspector-tab-attribution"),
        }
    }

    /// 规划占位标签页的说明文案。
    pub fn planned_description(self) -> Option<&'static str> {
        match self {
            InspectorTab::Backlinks => Some(t!("inspector-planned-backlinks")),
            InspectorTab::Properties => Some(t!("inspector-planned-properties")),
            InspectorTab::Attachments => Some(t!("inspector-planned-attachments")),
            InspectorTab::Attribution => Some(t!("inspector-planned-attribution")),
            InspectorTab::Outline | InspectorTab::Info => None,
        }
    }
}

/// 右侧检查器的界面状态。
pub struct InspectorState {
    /// 检查器是否展开显示（默认收起）。
    pub(crate) visible: bool,
    /// 检查器面板宽度（逻辑像素）。
    pub(in crate::app) width: f32,
    /// 当前激活的标签页。
    pub(crate) tab: InspectorTab,
    /// 大纲标签页的竖直滚动位置（逻辑像素）。
    pub(crate) outline_scroll: f32,
    /// 绘制期间记录的检查器大纲内容高度（逻辑像素）。
    pub(crate) outline_content_h: f32,
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            visible: false,
            width: DEFAULT_INSPECTOR_WIDTH,
            tab: InspectorTab::Outline,
            outline_scroll: 0.0,
            outline_content_h: 0.0,
        }
    }
}

/// 检查器「信息」标签页展示的活动文档只读摘要。
pub(crate) struct DocumentInfo {
    /// 文档名称（文件名或默认标题）。
    pub title: String,
    /// 相对工作区路径，或未保存草稿提示。
    pub path: String,
    /// 保存或只读状态文本。
    pub status: &'static str,
    /// 统计单词/字数。
    pub words: usize,
    /// 总字符数。
    pub chars: usize,
    /// 总行数。
    pub lines: usize,
    /// 标题或符号数量。
    pub headings: usize,
    /// 预计阅读分钟数（至少 1 分钟）。
    pub read_minutes: usize,
    /// 文本字节数（按 `rope.len_bytes()` 统计）。
    pub bytes: usize,
}

impl App {
    /// 右侧检查器当前是否正在绘制「大纲」标签页。
    pub(crate) fn inspector_outline_shown(&self) -> bool {
        self.layout.inspector.w > 0.0 && self.panels.inspector.tab == InspectorTab::Outline
    }

    /// 检查器分隔条是否正被悬停或拖动。
    pub(crate) fn inspector_splitter_active(&self) -> bool {
        self.pointer.hover == Hover::InspectorSplitter
            || matches!(self.pointer.drag, Drag::InspectorSplitter)
    }

    /// 展开或收起右侧检查器面板。
    pub(crate) fn toggle_inspector(&mut self) {
        self.panels.inspector.visible = !self.panels.inspector.visible;
        if self.panels.inspector.visible {
            self.relayout();
            if self.panels.inspector.tab == InspectorTab::Outline {
                self.sync_outline(Instant::now());
            }
        } else {
            self.relayout();
        }
        self.request_redraw();
    }

    /// 切换右侧检查器顶部标签页。
    pub(crate) fn set_inspector_tab(&mut self, tab: InspectorTab) {
        if self.panels.inspector.tab == tab {
            return;
        }
        self.panels.inspector.tab = tab;
        self.panels.inspector.outline_scroll = 0.0;
        if tab == InspectorTab::Outline {
            self.sync_outline(Instant::now());
        }
        self.request_redraw();
    }

    /// 拖动分隔条调整右侧检查器宽度并重新布局。
    pub(crate) fn set_inspector_width(&mut self, width: f32) {
        let max = (self.layout.window.w - MIN_EDITOR_WIDTH).max(MIN_INSPECTOR_WIDTH);
        self.panels.inspector.width = width.clamp(MIN_INSPECTOR_WIDTH, max);
        self.relayout();
        self.request_redraw();
    }

    /// 检查器内大纲行被点击时跳转至对应位置。
    pub(in crate::app) fn inspector_outline_click(&mut self, target: OutlineTarget) {
        if let OutlineTarget::Row(i) = target {
            self.jump_to_outline(i);
        }
    }

    /// 右侧检查器大纲内容区域（标签条以下）。
    pub(crate) fn inspector_body_rect(&self) -> Rect {
        let panel = self.layout.inspector;
        if panel.w <= 0.0 || panel.h <= 0.0 {
            return Rect::default();
        }
        let body_top = TOP_BAR_END + INSPECTOR_TAB_BAR_H;
        Rect::new(
            panel.x,
            body_top,
            panel.w,
            (panel.bottom() - body_top).max(0.0),
        )
    }

    /// 右侧检查器「大纲」标签页的最大滚动量（逻辑像素）。
    pub(crate) fn inspector_outline_max_scroll(&self) -> f32 {
        if self.panels.inspector.tab != InspectorTab::Outline {
            return 0.0;
        }
        let body = self.inspector_body_rect();
        (self.panels.inspector.outline_content_h - body.h).max(0.0)
    }

    /// 生成当前活动文档的「信息」标签页统计摘要；无文本或非编辑文档时返回 `None`。
    pub(crate) fn inspector_document_info(&self) -> Option<DocumentInfo> {
        let doc = self.editor.active()?;
        let title = doc
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .map_or_else(|| t!("inspector-info-unsaved").to_owned(), str::to_owned);
        let path = match doc.path.as_deref() {
            Some(p) => {
                if let Some(root) = self.editor.root()
                    && let Ok(rel) = p.strip_prefix(root)
                {
                    rel.to_string_lossy().into_owned()
                } else {
                    p.to_string_lossy().into_owned()
                }
            }
            None => t!("inspector-info-unsaved").to_owned(),
        };
        let status = if doc.readonly {
            t!("inspector-info-status-readonly")
        } else if doc.is_dirty() {
            t!("inspector-info-status-modified")
        } else {
            t!("inspector-info-status-saved")
        };
        let rope = doc.text().rope()?;
        let words = self
            .word_count()
            .map(|(total, _)| total)
            .unwrap_or_else(|| plinth_preview::markdown::words::count(rope.chunks()));
        let chars = rope.len_chars();
        let lines = rope.len_lines().max(1);
        let bytes = rope.len_bytes();
        let headings = plinth_editor::symbols::symbols(rope, doc.highlighter.language()).len();
        let read_minutes = (words / 220).max(1);
        Some(DocumentInfo {
            title,
            path,
            status,
            words,
            chars,
            lines,
            headings,
            read_minutes,
            bytes,
        })
    }
}
