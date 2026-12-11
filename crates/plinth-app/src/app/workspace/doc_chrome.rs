//! 文档右上角浮动操作胶囊（`BIU` · `ⓘ` · `⋮`）、浮动信息弹出卡与底部格式工具栏状态。

use std::path::Path;

use plinth_i18n::t;
use web_time::Instant;

use super::*;
use crate::app::workspace::outline::OutlineTarget;
use crate::keymap::Action;

/// 右上角浮动操作胶囊的总宽度（逻辑像素）。
pub(crate) const DOC_ACTIONS_W: f32 = 100.0;
/// 右上角浮动操作胶囊的高度（逻辑像素）。
pub(crate) const DOC_ACTIONS_H: f32 = 28.0;

const DOC_ACTIONS_PAD_X: f32 = 5.0;
const DOC_ACTIONS_GAP: f32 = 2.0;
const DOC_BIU_W: f32 = 34.0;
const DOC_ICON_W: f32 = 26.0;

/// 浮动信息卡尺寸常量（逻辑像素）。
pub(crate) const POPOVER_W: f32 = 272.0;
pub(crate) const POPOVER_HEADER_H: f32 = 34.0;
pub(crate) const POPOVER_TAB_H: f32 = 34.0;
const POPOVER_STATS_H: f32 = 304.0;
const POPOVER_OUTLINE_H: f32 = 320.0;
const POPOVER_BACKLINKS_H: f32 = 196.0;

/// 底部浮动格式栏尺寸常量（逻辑像素）。
pub(crate) const FORMAT_BAR_H: f32 = 36.0;
const FORMAT_BAR_PAD_X: f32 = 6.0;
const FORMAT_TOOL_W: f32 = 26.0;
const FORMAT_TOOL_GAP: f32 = 2.0;

/// 右上角浮动操作胶囊中的三个按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocActionButton {
    /// 切换底部格式工具栏（`BIU`）。
    FormatBar,
    /// 打开或关闭浮动信息弹出卡（`ⓘ`）。
    Info,
    /// 打开更多操作菜单（`⋮`）。
    More,
}

/// 浮动信息弹出卡顶部的 3 个标签页。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocPopoverTab {
    /// 文档字数、字符数、段落、阅读时长与修改/创建时间（`Stats`）。
    #[default]
    Stats,
    /// 实时文档标题与符号大纲（`Outline`）。
    Outline,
    /// 反向链接（规划占位）。
    Backlinks,
}

impl DocPopoverTab {
    /// 全部标签页，按从左到右顺序排列。
    pub const ALL: [Self; 3] = [Self::Stats, Self::Outline, Self::Backlinks];

    /// 当前标签页在弹出卡顶部显示的标题。
    pub fn title(self) -> &'static str {
        match self {
            Self::Stats => t!("doc-popover-tab-stats"),
            Self::Outline => t!("doc-popover-tab-outline"),
            Self::Backlinks => t!("doc-popover-tab-backlinks"),
        }
    }
}

/// 底部浮动格式栏中的工具按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatTool {
    Heading,
    Task,
    BulletList,
    Bold,
    Italic,
    Highlight,
    Code,
    Quote,
    Link,
    Table,
    Image,
    CodeBlock,
}

impl FormatTool {
    /// 从左到右展示的全部工具项。
    pub const ALL: [Self; 12] = [
        Self::Heading,
        Self::Task,
        Self::BulletList,
        Self::Bold,
        Self::Italic,
        Self::Highlight,
        Self::Code,
        Self::Quote,
        Self::Link,
        Self::Table,
        Self::Image,
        Self::CodeBlock,
    ];

    /// 对应的快捷键命令。
    pub fn action(self) -> Action {
        match self {
            Self::Heading => Action::MarkdownHeading2,
            Self::Task => Action::MarkdownToggleTask,
            Self::BulletList => Action::MarkdownBulletList,
            Self::Bold => Action::MarkdownBold,
            Self::Italic => Action::MarkdownItalic,
            Self::Highlight => Action::MarkdownHighlight,
            Self::Code => Action::MarkdownCode,
            Self::Quote => Action::MarkdownQuote,
            Self::Link => Action::MarkdownLink,
            Self::Table => Action::MarkdownTable,
            Self::Image => Action::MarkdownImage,
            Self::CodeBlock => Action::MarkdownCodeBlock,
        }
    }

    /// 按钮上绘制的简短文本标识。
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Heading => "H",
            Self::Task => "☑",
            Self::BulletList => "•",
            Self::Bold => "B",
            Self::Italic => "I",
            Self::Highlight => "==",
            Self::Code => "`",
            Self::Quote => "❝",
            Self::Link => "↗",
            Self::Table => "⊞",
            Self::Image => "▣",
            Self::CodeBlock => "</>",
        }
    }
}

/// 文档右上角胶囊、浮动信息弹出卡及底部格式栏的状态。
#[derive(Default)]
pub struct DocChromeState {
    /// 浮动信息弹出卡是否展开。
    pub(crate) info_open: bool,
    /// 当前激活的弹出卡标签页。
    pub(crate) info_tab: DocPopoverTab,
    /// 底部格式工具栏是否展开。
    pub(crate) format_bar_open: bool,
    /// 弹出卡「大纲」标签页的竖直滚动位置（逻辑像素）。
    pub(crate) outline_scroll: f32,
    /// 绘制期间记录的大纲内容高度（逻辑像素）。
    pub(crate) outline_content_h: f32,
}

/// 浮动信息卡「统计」标签页展示的活动文档只读摘要。
pub(crate) struct DocumentStats {
    pub status: &'static str,
    pub words: usize,
    pub chars: usize,
    pub paragraphs: usize,
    pub read_minutes: usize,
    pub bytes: usize,
    pub modified: Option<String>,
}

/// 将 Unix 时间戳秒数格式化为 `YYYY-MM-DD HH:MM`（UTC）。
fn format_utc_minutes(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn file_modified(path: Option<&Path>) -> Option<String> {
    let path = path?;
    let meta = plinth_backend::fs::metadata(path).ok()?;
    meta.modified.map(|stamp| format_utc_minutes(stamp.secs))
}

fn count_paragraphs<'a>(chunks: impl Iterator<Item = &'a str>) -> usize {
    let mut paragraphs = 0usize;
    let mut in_block = false;
    let mut line_non_empty = false;
    for chunk in chunks {
        for ch in chunk.chars() {
            if ch == '\n' {
                if line_non_empty {
                    if !in_block {
                        paragraphs += 1;
                    }
                    in_block = true;
                } else {
                    in_block = false;
                }
                line_non_empty = false;
            } else if !ch.is_whitespace() {
                line_non_empty = true;
            }
        }
    }
    if line_non_empty && !in_block {
        paragraphs += 1;
    }
    paragraphs
}

impl App {
    /// 浮动信息弹出卡当前是否正在绘制「大纲」标签页。
    pub(crate) fn doc_popover_outline_shown(&self) -> bool {
        self.layout.doc_actions.w > 0.0
            && self.panels.doc_chrome.info_open
            && self.panels.doc_chrome.info_tab == DocPopoverTab::Outline
    }

    /// 切换右上角浮动信息弹出卡的展开/收起状态。
    pub(crate) fn toggle_doc_info(&mut self) {
        if self.layout.doc_actions.w <= 0.0 && !self.panels.doc_chrome.info_open {
            return;
        }
        self.panels.doc_chrome.info_open = !self.panels.doc_chrome.info_open;
        if self.panels.doc_chrome.info_open {
            self.overlays.context_menu = None;
            self.overlays.menu_button = None;
            if self.panels.doc_chrome.info_tab == DocPopoverTab::Outline {
                self.sync_outline(Instant::now());
            }
        }
        self.request_redraw();
    }

    /// 关闭浮动信息弹出卡。
    pub(crate) fn close_doc_info(&mut self) {
        if self.panels.doc_chrome.info_open {
            self.panels.doc_chrome.info_open = false;
            self.request_redraw();
        }
    }

    /// 切换浮动信息弹出卡的标签页。
    pub(crate) fn set_doc_popover_tab(&mut self, tab: DocPopoverTab) {
        if self.panels.doc_chrome.info_tab == tab {
            return;
        }
        self.panels.doc_chrome.info_tab = tab;
        self.panels.doc_chrome.outline_scroll = 0.0;
        if tab == DocPopoverTab::Outline {
            self.sync_outline(Instant::now());
        }
        self.request_redraw();
    }

    /// 切换底部浮动格式栏。
    pub(crate) fn toggle_format_bar(&mut self) {
        if self.layout.doc_actions.w <= 0.0 && !self.panels.doc_chrome.format_bar_open {
            return;
        }
        self.panels.doc_chrome.format_bar_open = !self.panels.doc_chrome.format_bar_open;
        self.request_redraw();
    }

    /// 关闭底部浮动格式栏。
    pub(crate) fn close_format_bar(&mut self) {
        if self.panels.doc_chrome.format_bar_open {
            self.panels.doc_chrome.format_bar_open = false;
            self.request_redraw();
        }
    }

    /// 点击弹出卡内的大纲行跳转到对应位置。
    pub(in crate::app) fn doc_popover_outline_click(&mut self, target: OutlineTarget) {
        if let OutlineTarget::Row(i) = target {
            self.jump_to_outline(i);
        }
    }

    /// 执行底部格式栏中的一个格式按钮。
    pub(in crate::app) fn run_format_tool(&mut self, tool: FormatTool) {
        let _ = self.run_action(tool.action());
        self.request_redraw();
    }

    /// 弹出卡「大纲」标签页的最大滚动量（逻辑像素）。
    pub(crate) fn doc_popover_outline_max_scroll(&self) -> f32 {
        if !self.panels.doc_chrome.info_open
            || self.panels.doc_chrome.info_tab != DocPopoverTab::Outline
        {
            return 0.0;
        }
        let body = self.doc_popover_body_rect();
        (self.panels.doc_chrome.outline_content_h - body.h).max(0.0)
    }

    /// 右上角胶囊内 3 个按钮（`BIU`、`ⓘ`、`⋮`）各自的命中矩形。
    pub(crate) fn doc_action_rects(&self) -> [(Rect, DocActionButton); 3] {
        let capsule = self.layout.doc_actions;
        if capsule.w <= 0.0 || capsule.h <= 0.0 {
            return [
                (Rect::default(), DocActionButton::FormatBar),
                (Rect::default(), DocActionButton::Info),
                (Rect::default(), DocActionButton::More),
            ];
        }
        let h = (capsule.h - 4.0).max(16.0);
        let y = capsule.y + (capsule.h - h) / 2.0;
        let x0 = capsule.x + DOC_ACTIONS_PAD_X;
        let x1 = x0 + DOC_BIU_W + DOC_ACTIONS_GAP;
        let x2 = x1 + DOC_ICON_W + DOC_ACTIONS_GAP;
        [
            (Rect::new(x0, y, DOC_BIU_W, h), DocActionButton::FormatBar),
            (Rect::new(x1, y, DOC_ICON_W, h), DocActionButton::Info),
            (Rect::new(x2, y, DOC_ICON_W, h), DocActionButton::More),
        ]
    }

    /// 右上角「ⓘ」点击后展开的浮动信息卡矩形。
    pub(crate) fn doc_popover_rect(&self) -> Rect {
        if !self.panels.doc_chrome.info_open || self.layout.doc_actions.w <= 0.0 {
            return Rect::default();
        }
        let win = self.layout.window;
        let w = POPOVER_W.min((win.w - 20.0).max(120.0));
        let target_h = match self.panels.doc_chrome.info_tab {
            DocPopoverTab::Stats => POPOVER_STATS_H,
            DocPopoverTab::Outline => POPOVER_OUTLINE_H,
            DocPopoverTab::Backlinks => POPOVER_BACKLINKS_H,
        };
        let top = (self.layout.doc_actions.bottom() + 8.0).max(win.y + 10.0);
        let max_h = (win.bottom() - top - 12.0).max(80.0);
        let h = target_h.min(max_h);
        let x = (self.layout.doc_actions.right() - w)
            .clamp(win.x + 10.0, (win.right() - w - 10.0).max(win.x + 10.0));
        Rect::new(x, top, w, h)
    }

    /// 浮动信息卡内容区（顶部标题与 3 段切换条以下）。
    pub(crate) fn doc_popover_body_rect(&self) -> Rect {
        let card = self.doc_popover_rect();
        if card.w <= 0.0 || card.h <= 0.0 {
            return Rect::default();
        }
        let top = card.y + POPOVER_HEADER_H + POPOVER_TAB_H;
        Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0))
    }

    /// 底部居中浮动格式工具栏的矩形。
    pub(crate) fn doc_format_bar_rect(&self) -> Rect {
        if !self.panels.doc_chrome.format_bar_open
            || self.layout.doc_actions.w <= 0.0
            || self.layout.editor.w <= 0.0
            || self.layout.editor.h < FORMAT_BAR_H + 24.0
        {
            return Rect::default();
        }
        let tools = FormatTool::ALL.len() as f32;
        let full_w =
            FORMAT_BAR_PAD_X * 2.0 + tools * FORMAT_TOOL_W + (tools - 1.0) * FORMAT_TOOL_GAP;
        let w = full_w.min((self.layout.editor.w - 24.0).max(0.0));
        if w <= 48.0 {
            return Rect::default();
        }
        let x = (self.layout.editor.x + (self.layout.editor.w - w) / 2.0).round();
        let y = (self.layout.editor.bottom() - FORMAT_BAR_H - 16.0).round();
        Rect::new(x, y, w, FORMAT_BAR_H)
    }

    /// 处理点击右上角胶囊 3 个按钮之一的动作。
    pub(in crate::app) fn click_doc_action(&mut self, button: DocActionButton) {
        match button {
            DocActionButton::FormatBar => self.toggle_format_bar(),
            DocActionButton::Info => self.toggle_doc_info(),
            DocActionButton::More => self.open_doc_more_menu(),
        }
    }

    /// 打开右上角「⋮」更多操作下拉菜单。
    pub(in crate::app) fn open_doc_more_menu(&mut self) {
        use crate::app::input::context_menu::{MenuButton, MenuTarget};
        self.close_doc_info();
        let more_rect = self.doc_action_rects()[2].0;
        if more_rect.w <= 0.0 {
            return;
        }
        self.overlays.menu_button = Some(MenuButton::DocMore);
        self.open_context_menu(
            MenuTarget::DocumentMore,
            (more_rect.right(), more_rect.bottom() + 4.0),
        );
    }

    /// 构造右上角「⋮」更多操作下拉菜单。
    pub(in crate::app) fn doc_more_menu_entries(
        &self,
    ) -> Vec<crate::app::input::context_menu::MenuEntry> {
        use crate::app::input::context_menu::{MenuCommand, MenuEntry};

        let doc = self.editor.active();
        let has_doc = doc.is_some();
        let has_path = doc.and_then(|d| d.path.as_deref()).is_some();
        let can_export = self.desktop_menu_state(Action::ExportPdf).enabled;
        let export = vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportMarkdown),
                can_export,
            ),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportHtml), can_export),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportPdf), can_export),
        ];
        vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::Find),
                self.desktop_menu_state(Action::Find).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleDocumentInfo),
                has_doc,
            ),
            MenuEntry::Item(MenuCommand::ToggleFormatBar, has_doc),
            MenuEntry::Separator,
            MenuEntry::Item(
                MenuCommand::OpenInStandaloneWindow,
                !self.window.standalone_doc && has_path,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::AlwaysOnTop),
                self.desktop_menu_state(Action::AlwaysOnTop).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownFocusMode),
                self.desktop_menu_state(Action::MarkdownFocusMode).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleReadOnly),
                self.desktop_menu_state(Action::ToggleReadOnly).enabled,
            ),
            MenuEntry::Separator,
            MenuEntry::Submenu(t!("menu-export-group").to_owned(), export),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownCopy),
                self.desktop_menu_state(Action::MarkdownCopy).enabled,
            ),
            MenuEntry::Item(MenuCommand::CopyPath, has_path),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::DesktopAction(Action::Settings), true),
        ]
    }

    /// 计算当前活动文档的「统计」卡片数据。
    pub(crate) fn document_stats(&self) -> Option<DocumentStats> {
        let doc = self.editor.active()?;
        let status = if doc.readonly {
            t!("doc-stats-status-readonly")
        } else if doc.is_dirty() {
            t!("doc-stats-status-modified")
        } else {
            t!("doc-stats-status-saved")
        };
        let rope = doc.text().rope()?;
        let words = self
            .word_count()
            .map(|(total, _)| total)
            .unwrap_or_else(|| plinth_preview::markdown::words::count(rope.chunks()));
        let chars = rope.len_chars();
        let paragraphs = count_paragraphs(rope.chunks());
        let bytes = rope.len_bytes();
        let read_minutes = (words / 220).max(1);
        let modified = file_modified(doc.path.as_deref());
        Some(DocumentStats {
            status,
            words,
            chars,
            paragraphs,
            read_minutes,
            bytes,
            modified,
        })
    }
}
