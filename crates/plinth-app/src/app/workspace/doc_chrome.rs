//! 文档右上角浮动操作胶囊（`ⓘ` · `⋮`）与浮动信息弹出卡状态。

use std::path::Path;

use plinth_i18n::t;
use web_time::Instant;

use super::*;
use crate::app::workspace::outline::OutlineTarget;
use crate::keymap::Action;

/// 右上角浮动操作胶囊的总宽度（逻辑像素）。
pub(crate) const DOC_ACTIONS_W: f32 = 62.0;
/// 右上角浮动操作胶囊的高度（逻辑像素）。
pub(crate) const DOC_ACTIONS_H: f32 = 28.0;
/// 写作工作区编辑区上方二级导航条高度（逻辑像素，`.view-header`）。
pub(crate) const VIEW_HEADER_H: f32 = 36.0;

const DOC_ACTIONS_PAD_X: f32 = 4.0;
const DOC_ACTIONS_GAP: f32 = 2.0;
const DOC_ICON_W: f32 = 26.0;

/// 浮动信息卡尺寸常量（逻辑像素）。
pub(crate) const POPOVER_W: f32 = 292.0;
pub(crate) const POPOVER_TOP_H: f32 = 44.0;
pub(crate) const POPOVER_OUTLINE_ROW: f32 = 30.0;
pub(crate) const POPOVER_OUTLINE_PAD_TOP: f32 = 8.0;
pub(crate) const POPOVER_OUTLINE_PAD_BOTTOM: f32 = 12.0;
const POPOVER_STATS_H: f32 = 296.0;
const POPOVER_OUTLINE_MIN_H: f32 = 156.0;
const POPOVER_OUTLINE_MAX_H: f32 = 384.0;
const POPOVER_BACKLINKS_H: f32 = 208.0;

/// 右上角浮动操作胶囊中的两个按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocActionButton {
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

/// 文档右上角胶囊与浮动信息弹出卡的状态。
#[derive(Default)]
pub struct DocChromeState {
    /// 浮动信息弹出卡是否展开。
    pub(crate) info_open: bool,
    /// 当前激活的弹出卡标签页。
    pub(crate) info_tab: DocPopoverTab,
    /// 弹出卡「大纲」标签页的竖直滚动位置（逻辑像素）。
    pub(crate) outline_scroll: f32,
    /// 绘制期间记录的大纲内容高度（逻辑像素）。
    pub(crate) outline_content_h: f32,
    /// 下次绘制弹出卡大纲时自动将当前标题滚动到可见范围内。
    pub(crate) outline_needs_reveal: bool,
}

/// 浮动信息卡「统计」标签页展示的活动文档只读摘要。
pub(crate) struct DocumentStats {
    pub status: &'static str,
    pub dirty: bool,
    pub readonly: bool,
    pub words: usize,
    pub chars: usize,
    pub paragraphs: usize,
    pub read_minutes: usize,
    pub modified: Option<String>,
    pub created: Option<String>,
}

/// 将时间戳格式化为本地时间的 `YYYY-MM-DD HH:MM`。
fn format_minutes(secs: i64) -> String {
    let (year, month, day, hour, minute, _) = crate::system::local_time_from_secs(secs);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn file_timestamps(path: Option<&Path>) -> (Option<String>, Option<String>) {
    let Some(path) = path else {
        return (None, None);
    };
    let Ok(meta) = plinth_backend::fs::metadata(path) else {
        return (None, None);
    };
    (
        meta.modified.map(|s| format_minutes(s.secs)),
        meta.created.map(|s| format_minutes(s.secs)),
    )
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
                self.panels.doc_chrome.outline_scroll = 0.0;
                self.panels.doc_chrome.outline_needs_reveal = true;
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

    /// 一键应用界面布局预设，重置单项覆盖并立即重新排布界面。
    pub(crate) fn apply_layout_preset(&mut self, preset: plinth_config::LayoutPreset) {
        use plinth_config::LayoutPreset;
        self.config.ui_layout_preset = Some(preset);
        self.config.ui_tab_bar_mode = None;
        self.config.status_bar = None;
        self.panels.doc_chrome.info_open = false;
        match preset {
            LayoutPreset::Minimal => self.set_sidebar(false),
            LayoutPreset::Document | LayoutPreset::Workbench => self.set_sidebar(true),
        }
        self.save_config();
        self.relayout();
        self.request_redraw();
    }

    /// 切换浮动信息弹出卡的标签页。
    pub(crate) fn set_doc_popover_tab(&mut self, tab: DocPopoverTab) {
        if self.panels.doc_chrome.info_tab == tab {
            return;
        }
        self.panels.doc_chrome.info_tab = tab;
        self.panels.doc_chrome.outline_scroll = 0.0;
        self.panels.doc_chrome.outline_needs_reveal = tab == DocPopoverTab::Outline;
        if tab == DocPopoverTab::Outline {
            self.sync_outline(Instant::now());
        }
        self.request_redraw();
    }

    /// 点击弹出卡内的大纲行跳转到对应位置。
    pub(in crate::app) fn doc_popover_outline_click(&mut self, target: OutlineTarget) {
        if let OutlineTarget::Row(i) = target {
            self.jump_to_outline(i);
        }
    }

    /// 弹出卡「大纲」标签页的内容总高度（逻辑像素）。
    pub(crate) fn doc_popover_outline_content_height(&self) -> f32 {
        let count = self.panels.outline.items.len();
        if count == 0 {
            0.0
        } else {
            POPOVER_OUTLINE_PAD_TOP
                + POPOVER_OUTLINE_PAD_BOTTOM
                + count as f32 * POPOVER_OUTLINE_ROW
        }
    }

    /// 弹出卡「大纲」标签页的最大滚动量（逻辑像素）。
    pub(crate) fn doc_popover_outline_max_scroll(&self) -> f32 {
        if !self.panels.doc_chrome.info_open
            || self.panels.doc_chrome.info_tab != DocPopoverTab::Outline
        {
            return 0.0;
        }
        let body = self.doc_popover_body_rect();
        let content = self
            .panels
            .doc_chrome
            .outline_content_h
            .max(self.doc_popover_outline_content_height());
        (content - body.h).max(0.0)
    }

    /// 右上角胶囊内 2 个按钮（`ⓘ`、`⋮`）各自的命中矩形。
    pub(crate) fn doc_action_rects(&self) -> [(Rect, DocActionButton); 2] {
        let capsule = self.layout.doc_actions;
        if capsule.w <= 0.0 || capsule.h <= 0.0 {
            return [
                (Rect::default(), DocActionButton::Info),
                (Rect::default(), DocActionButton::More),
            ];
        }
        let h = (capsule.h - 4.0).max(16.0);
        let y = capsule.y + (capsule.h - h) / 2.0;
        let x0 = capsule.x + DOC_ACTIONS_PAD_X;
        let x1 = x0 + DOC_ICON_W + DOC_ACTIONS_GAP;
        [
            (Rect::new(x0, y, DOC_ICON_W, h), DocActionButton::Info),
            (Rect::new(x1, y, DOC_ICON_W, h), DocActionButton::More),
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
            DocPopoverTab::Outline => {
                let content = self.doc_popover_outline_content_height();
                if content <= 0.0 {
                    POPOVER_OUTLINE_MIN_H
                } else {
                    (POPOVER_TOP_H + content).clamp(POPOVER_OUTLINE_MIN_H, POPOVER_OUTLINE_MAX_H)
                }
            }
            DocPopoverTab::Backlinks => POPOVER_BACKLINKS_H,
        };
        let top = (self.layout.doc_actions.bottom() + 4.0)
            .max(crate::theme::TOP_BAR_END + 6.0)
            .max(win.y + 10.0);
        let max_h = (win.bottom() - top - 12.0).max(80.0);
        let h = target_h.min(max_h);
        let x = (self.layout.doc_actions.right() - w)
            .clamp(win.x + 10.0, (win.right() - w - 10.0).max(win.x + 10.0));
        Rect::new(x, top, w, h)
    }

    /// 浮动信息卡内容区（从 3 段切换条以下开始）。
    pub(crate) fn doc_popover_body_rect(&self) -> Rect {
        let card = self.doc_popover_rect();
        if card.w <= 0.0 || card.h <= 0.0 {
            return Rect::default();
        }
        let top = card.y + POPOVER_TOP_H;
        Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0))
    }

    /// 处理点击右上角胶囊按钮之一的动作。
    pub(in crate::app) fn click_doc_action(&mut self, button: DocActionButton) {
        match button {
            DocActionButton::Info => self.toggle_doc_info(),
            DocActionButton::More => self.open_doc_more_menu(),
        }
    }

    /// 打开右上角「⋮」更多操作下拉菜单。
    pub(in crate::app) fn open_doc_more_menu(&mut self) {
        use crate::app::input::context_menu::{MenuButton, MenuTarget};
        self.close_doc_info();
        let more_rect = self.doc_action_rects()[1].0;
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
        use crate::app::input::context_menu::{MenuCommand, MenuEntry, content_width_preset_menu};
        use plinth_config::LayoutPreset;

        let doc = self.editor.active();
        let has_doc = doc.is_some();
        let has_path = doc.and_then(|d| d.path.as_deref()).is_some();
        let editable = doc.is_some_and(|d| d.readonly_reason().is_none());
        let can_export = self.desktop_menu_state(Action::ExportPdf).enabled;
        let presets = vec![
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Minimal), true),
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Document), true),
            MenuEntry::Item(MenuCommand::LayoutPreset(LayoutPreset::Workbench), true),
        ];
        let export = vec![
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ExportMarkdown),
                can_export,
            ),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportHtml), can_export),
            MenuEntry::Item(MenuCommand::DesktopAction(Action::ExportPdf), can_export),
        ];
        let mut items = vec![
            MenuEntry::Submenu(t!("menu-layout-preset-group").to_owned(), None, presets),
            MenuEntry::Separator,
            MenuEntry::Submenu(
                t!("menu-text-width").to_owned(),
                None,
                content_width_preset_menu(),
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownFocusMode),
                self.desktop_menu_state(Action::MarkdownFocusMode).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownTypewriterMode),
                self.desktop_menu_state(Action::MarkdownTypewriterMode)
                    .enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::AlwaysOnTop),
                self.desktop_menu_state(Action::AlwaysOnTop).enabled,
            ),
            MenuEntry::Separator,
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::Find),
                self.desktop_menu_state(Action::Find).enabled,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleDocumentInfo),
                has_doc,
            ),
        ];
        if self.note_properties_available() {
            let mut prop_entries = self.property_menu(None);
            prop_entries.push(MenuEntry::Separator);
            prop_entries.push(MenuEntry::Item(MenuCommand::PropertyImportYaml, editable));
            items.push(MenuEntry::Submenu(
                t!("properties-add").to_owned(),
                None,
                prop_entries,
            ));
        }
        items.extend([
            MenuEntry::Item(
                MenuCommand::OpenInStandaloneWindow,
                !self.window.standalone_doc && has_path,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::ToggleReadOnly),
                self.desktop_menu_state(Action::ToggleReadOnly).enabled,
            ),
            MenuEntry::Separator,
            MenuEntry::Submenu(
                t!("menu-export-group").to_owned(),
                Some(crate::app::desktop_menu::spec::MenuAnchorIcon::Export),
                export,
            ),
            MenuEntry::Item(
                MenuCommand::DesktopAction(Action::MarkdownCopy),
                self.desktop_menu_state(Action::MarkdownCopy).enabled,
            ),
            MenuEntry::Item(MenuCommand::CopyPath, has_path),
            MenuEntry::Separator,
            MenuEntry::Item(MenuCommand::DesktopAction(Action::Settings), true),
        ]);
        if self.window.standalone_doc {
            items.retain(|e| !matches!(e, MenuEntry::Item(MenuCommand::OpenInStandaloneWindow, _)));
        }
        items
    }

    /// 计算当前活动文档的「统计」卡片数据。
    pub(crate) fn document_stats(&self) -> Option<DocumentStats> {
        let doc = self.editor.active()?;
        let dirty = doc.is_dirty();
        let readonly = doc.readonly;
        let status = if readonly {
            t!("doc-stats-status-readonly")
        } else if dirty {
            t!("doc-stats-status-modified")
        } else {
            t!("doc-stats-status-saved")
        };
        let rope = doc.text().rope()?;
        let words = self
            .word_count()
            .map(|(total, _)| total)
            .unwrap_or_else(|| {
                plinth_preview::markdown::words::count_unit(
                    rope.chunks(),
                    self.markdown_word_unit(),
                )
            });
        let read_words = self
            .read_word_count()
            .unwrap_or_else(|| plinth_preview::markdown::words::count(rope.chunks()));
        let chars = rope.len_chars();
        let paragraphs = count_paragraphs(rope.chunks());
        let read_minutes = crate::app::status::words::reading_minutes(read_words);
        let (modified, created) = file_timestamps(doc.path.as_deref());
        Some(DocumentStats {
            status,
            dirty,
            readonly,
            words,
            chars,
            paragraphs,
            read_minutes,
            modified,
            created,
        })
    }
}
