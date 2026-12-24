//! 写作模式下的快速搜索对话框、目录筛选与选中项操作。

use std::collections::BTreeSet;

use super::QuickHit;
use crate::app::*;

impl App {
    /// 写作工作区中按下 `⌘P` 时使用居中产品化搜索对话框，专用子面板与工程模式仍沿用各自样式。
    pub(crate) fn product_search_dialog(&self) -> bool {
        let p = &self.overlays.picker;
        p.open
            && self.writing_workspace()
            && p.property.is_none()
            && p.notebook.is_none()
            && p.places.is_none()
            && p.is_search()
    }

    /// 没有当前工作区时，使用不带文件范围筛选器的搜索布局。
    pub(crate) fn quick_open_recents(&self) -> bool {
        self.editor.root().is_none()
            && self.product_search_dialog()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
    }

    /// 命令、符号和标题模式隐藏搜索范围筛选。
    pub(crate) fn product_search_shows_filters(&self) -> bool {
        self.product_search_dialog()
            && self.editor.root().is_some()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && !self.picker_lists_headings()
    }

    pub(crate) fn quick_uses_notes(&self) -> bool {
        let p = &self.overlays.picker;
        let (query, goto) = p.search_query(p.input.text());
        self.product_search_shows_filters()
            && !query.trim().is_empty()
            && goto.is_none()
            && p.search_field != super::SearchField::Name
            && p.effective_type() != Some(super::SearchGroup::Attachments)
            && (p.filter == super::PickerFilter::All
                || (p.filter == super::PickerFilter::Recent && p.literal_body()))
    }

    /// 返回当前打开工作区的可读名称，供搜索框占位符与范围按钮展示。
    pub(crate) fn workspace_display_name(&self) -> Option<String> {
        let root = self.editor.root()?;
        Some(
            self.registries
                .workspaces
                .find_by_path(root)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| plinth_editor::display_name(root).into_owned()),
        )
    }

    /// 收集当前工作区非空的相对文件夹列表，按 `folder_query` 筛选后更新下拉菜单选项。
    pub(in crate::app) fn refresh_folder_dropdown_options(&mut self) {
        let mut dirs = BTreeSet::new();
        for i in 0..self.overlays.picker.index.len() {
            if !self.overlays.picker.index.is_allowed(i) {
                continue;
            }
            let Some(file) = self.overlays.picker.index.file(i) else {
                continue;
            };
            let normalized = if file.path.contains('\\') {
                file.path.replace('\\', "/")
            } else {
                file.path.to_owned()
            };
            if let Some((dir, _)) = normalized.rsplit_once('/')
                && !dir.is_empty()
            {
                // 包含中间各级父目录，便于按一级或深层目录过滤。
                let mut cur = dir;
                while !cur.is_empty() {
                    if !dirs.insert(cur.to_owned()) {
                        break;
                    }
                    cur = match cur.rsplit_once('/') {
                        Some((parent, _)) => parent,
                        None => "",
                    };
                }
            }
        }
        let text = self.overlays.picker.folder_query.text().trim();
        let mut options: Vec<String> = if text.is_empty() {
            dirs.into_iter().collect()
        } else {
            let mut q = plinth_editor::QuickQuery::new(text);
            let mut scored: Vec<_> = dirs
                .into_iter()
                .filter_map(|dir| q.score(&dir).map(|score| (score, dir)))
                .collect();
            scored.sort();
            scored.into_iter().map(|(_, dir)| dir).collect()
        };
        let max_sel = options.len();
        self.overlays.picker.folder_options = std::mem::take(&mut options);
        self.overlays.picker.folder_selected = self.overlays.picker.folder_selected.min(max_sel);
        self.overlays.picker.folder_scroll = 0.0;
    }

    /// 仅解析普通文件检索的选中行，命令、符号和标题使用各自的索引。
    pub(crate) fn quick_open_selection(&self) -> Option<QuickHit> {
        let picker = &self.overlays.picker;
        if !self.quick_open_recents() && !self.product_search_shows_filters() {
            return None;
        }
        if picker.pin_missing()
            || picker.folder_dropdown_open
            || picker.type_menu.is_some()
            || picker.filter == PickerFilter::Folders
        {
            return None;
        }
        picker.quick_hit(picker.selected)
    }

    /// 复制当前选中文档的相对路径（无相对路径时取绝对路径）到系统剪贴板并轻提示。
    pub(in crate::app) fn picker_copy_selected_path(&mut self) -> bool {
        if !self.product_search_dialog() {
            return false;
        }
        let p = &self.overlays.picker;
        let path = match self.quick_open_selection() {
            Some(QuickHit::File(i)) => p.index.file(i).map(|f| f.path.to_owned()),
            Some(QuickHit::Location(i)) => {
                p.locations.get(i).map(|e| e.path().display().to_string())
            }
            Some(QuickHit::Open(id)) => self
                .editor
                .document(id)
                .and_then(|d| d.path.as_ref())
                .map(|p| p.display().to_string()),
            _ => None,
        };
        let Some(path_str) = path else { return false };
        self.set_clipboard(path_str.clone(), false);
        self.flash(plinth_i18n::t!(
            "workspace-search-dialog-copied-path",
            path = path_str
        ));
        true
    }

    /// `⌘↵` 只对文档生效，不能借此执行混排的命令或切换工作区。
    pub(in crate::app) fn picker_accept_in_new_tab(&mut self) {
        if !self.product_search_dialog() {
            self.picker_accept();
            return;
        }
        let picker = &self.overlays.picker;
        let path = match self.quick_open_selection() {
            Some(QuickHit::File(i)) => picker.index.absolute(i),
            Some(QuickHit::Location(i)) => match picker.locations.get(i) {
                Some(Recent::File(path)) if self.may_exist(path) => Some(path.clone()),
                Some(Recent::Folder(_)) => return,
                _ => None,
            },
            Some(QuickHit::Command(_) | QuickHit::Setting(_)) => return,
            Some(QuickHit::Open(_)) | None => None,
        };
        if let Some(path) = path {
            let passage = picker.selected_passage();
            let goto = self.overlays.picker.goto.take();
            self.close_picker();
            let already_open = self
                .editor
                .documents
                .iter()
                .any(|d| d.path.as_deref() == Some(path.as_path()));
            if !already_open && !self.editor.documents.is_empty() {
                self.new_tab();
            }
            self.open_search_result(&path, goto, passage);
            return;
        }
        self.picker_accept();
    }

    /// 返回文件夹选择下拉气泡在当前弹框上的几何区域。
    pub(crate) fn search_dialog_folder_popover_rect(&self, card: Rect, anchor_x: f32) -> Rect {
        use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H};
        let parts = super::picker_parts(self, card);
        let width = 276.0_f32.min((card.w - 28.0).max(160.0));
        let x = anchor_x.clamp(
            card.x + 14.0,
            (card.right() - 14.0 - width).max(card.x + 14.0),
        );
        let y = (parts.actions.bottom() + 2.0).min(card.bottom() - 40.0);
        let rows = (1 + self.overlays.picker.folder_options.len()).max(2);
        let wanted_h = FOLDER_POPOVER_HEADER_H + rows.min(6) as f32 * FOLDER_POPOVER_ROW_H + 8.0;
        let max_h = (card.bottom() - y - 10.0).max(FOLDER_POPOVER_HEADER_H + 36.0);
        Rect::new(x, y, width, wanted_h.min(max_h))
    }

    /// 滚轮滚动文件夹选择下拉列表。
    pub(in crate::app) fn scroll_folder_dropdown(&mut self, dy: f32) {
        use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H};
        let card = self.picker_rect();
        let pop = self.search_dialog_folder_popover_rect(card, card.x + 120.0);
        let list_h = (pop.h - FOLDER_POPOVER_HEADER_H - 8.0).max(0.0);
        let content_h =
            (1 + self.overlays.picker.folder_options.len()) as f32 * FOLDER_POPOVER_ROW_H;
        let max = (content_h - list_h).max(0.0);
        self.overlays.picker.folder_scroll =
            (self.overlays.picker.folder_scroll - dy).clamp(0.0, max);
    }

    /// 上下键移动文件夹下拉列表高亮项并保持在可视区域内。
    pub(in crate::app) fn move_folder_dropdown(&mut self, down: bool) {
        use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H};
        let total = 1 + self.overlays.picker.folder_options.len();
        if total == 0 {
            return;
        }
        let next = if down {
            (self.overlays.picker.folder_selected + 1).min(total - 1)
        } else {
            self.overlays.picker.folder_selected.saturating_sub(1)
        };
        self.overlays.picker.folder_selected = next;
        let card = self.picker_rect();
        let pop = self.search_dialog_folder_popover_rect(card, card.x + 120.0);
        let list_h = (pop.h - FOLDER_POPOVER_HEADER_H - 8.0).max(0.0);
        if list_h > 0.0 {
            let top = next as f32 * FOLDER_POPOVER_ROW_H;
            self.overlays.picker.folder_scroll = scroll_to_show(
                self.overlays.picker.folder_scroll,
                top,
                top + FOLDER_POPOVER_ROW_H,
                list_h,
            );
        }
        self.request_redraw();
    }

    /// 确认并应用当前高亮的文件夹筛选范围，关闭下拉气泡并刷新搜索结果。
    pub(in crate::app) fn accept_folder_dropdown_selection(&mut self, idx: usize) {
        self.overlays.picker.scope_folder = if idx == 0 {
            None
        } else {
            self.overlays.picker.folder_options.get(idx - 1).cloned()
        };
        self.overlays.picker.folder_dropdown_open = false;
        self.picker_refresh();
        self.request_redraw();
    }
}

pub(crate) struct BodySnippet {
    pub(crate) text: String,
    pub(crate) marks: Vec<usize>,
}

impl super::Picker {
    /// 工作区相对路径 `rel_path` 是否落入当前选定的子文件夹范围内。
    pub(super) fn file_in_picker_scope(rel_path: &str, scope: Option<&str>) -> bool {
        let Some(scope) = scope else {
            return true;
        };
        let norm_storage;
        let rel = if rel_path.contains('\\') {
            norm_storage = rel_path.replace('\\', "/");
            norm_storage.as_str()
        } else {
            rel_path
        };
        rel.starts_with(scope) && rel.as_bytes().get(scope.len()) == Some(&b'/')
    }
}
