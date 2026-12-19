//! Notion 风格产品化 `⌘P` 搜索对话框的状态筛选、范围限定与正文全文摘要检索。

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

    /// 搜索框下方是否显示「仅搜索标题 / 范围目录」两枚筛选胶囊（在 `>` / `@` / `#` 模式下自动隐藏）。
    pub(crate) fn product_search_shows_filters(&self) -> bool {
        self.product_search_dialog()
            && self.editor.root().is_some()
            && !self.picker_lists_commands()
            && !self.picker_lists_symbols()
            && !self.picker_lists_headings()
    }

    /// 返回当前打开工作区的可读名称，供搜索框占位符与范围按钮展示。
    pub(crate) fn workspace_display_name(&self) -> Option<String> {
        let root = self.editor.root()?;
        Some(
            self.workspaces
                .find_by_path(root)
                .map(|w| w.name.clone())
                .unwrap_or_else(|| plinth_editor::display_name(root).into_owned()),
        )
    }

    /// 工作区相对路径 `rel_path` 是否落入当前选定的子文件夹范围内。
    pub(in crate::app) fn file_in_picker_scope(&self, rel_path: &str) -> bool {
        let Some(scope) = self.overlays.picker.scope_folder.as_deref() else {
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

    /// 利用后台笔记索引补充命中文档正文的文章，并提取可读的单行摘要片段。
    pub(in crate::app) fn collect_body_search_matches(
        &self,
        query: &str,
        already: &std::collections::HashSet<usize>,
        limit: usize,
    ) -> Vec<(usize, BodySnippet)> {
        if self.overlays.picker.title_only || limit == 0 {
            return Vec::new();
        }
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let Some(note_idx) = self.overlays.picker.notebook_cache.index.as_ref() else {
            return Vec::new();
        };
        let lower = trimmed.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let picker = &self.overlays.picker;
        let mut hits = Vec::new();
        for note in &note_idx.notes {
            // 完整短语优先。分词时，标题可以满足部分词，但至少有一个词需要出现在正文。
            let Some((split, at)) = body_match(&note.body, &note.title_key, &lower, &words) else {
                continue;
            };
            let Some(idx) = picker.index.position_of(&note.path) else {
                continue;
            };
            if already.contains(&idx)
                || !picker
                    .index
                    .file(idx)
                    .is_some_and(|f| self.file_in_picker_scope(f.path))
            {
                continue;
            }
            hits.push(((split, at, idx), note));
        }
        if hits.len() > limit {
            hits.select_nth_unstable_by_key(limit, |(key, _)| *key);
            hits.truncate(limit);
        }
        hits.sort_unstable_by_key(|(key, _)| *key);
        hits.into_iter()
            .map(|((_, at, idx), note)| {
                (
                    idx,
                    extract_body_snippet(&note.body, &note.preview, at, &words),
                )
            })
            .collect()
    }

    /// 仅解析普通文件检索的选中行，命令、符号和标题使用各自的索引。
    pub(crate) fn quick_open_selection(&self) -> Option<QuickHit> {
        let picker = &self.overlays.picker;
        if !self.quick_open_recents() && !self.product_search_shows_filters() {
            return None;
        }
        if picker.folder_dropdown_open || picker.filter == PickerFilter::Folders {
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
            self.open_file_at(&path, goto);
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

fn body_match(body: &str, title: &str, phrase: &str, words: &[&str]) -> Option<(bool, usize)> {
    if let Some(at) = body.find(phrase) {
        return Some((false, at));
    }
    if words.len() < 2 {
        return None;
    }
    let mut first = usize::MAX;
    for word in words {
        if let Some(at) = body.find(word) {
            first = first.min(at);
        } else if !title.contains(word) {
            return None;
        }
    }
    (first != usize::MAX).then_some((true, first))
}

/// 以真实命中位置截取摘要。预览只保留前 3000 个字，之后仍可从小写索引截取。
fn extract_body_snippet(body: &str, preview: &str, at: usize, words: &[&str]) -> BodySnippet {
    let start = body[..at]
        .char_indices()
        .rev()
        .take(16)
        .take_while(|(_, c)| !matches!(c, '\n' | '\r'))
        .last()
        .map_or(at, |(i, _)| i);
    let end = body[start..]
        .char_indices()
        .enumerate()
        .find(|&(n, (i, c))| n == 68 || (i + start >= at && matches!(c, '\n' | '\r')))
        .map_or(body.len(), |(_, (i, _))| start + i);
    let part = &body[start..end];
    let original = preview
        .get(start..end)
        .filter(|s| s.to_lowercase() == part && s.chars().count() == part.chars().count())
        .unwrap_or(part);
    let mut text = String::new();
    if start > 0 && !body[..start].ends_with(['\n', '\r']) {
        text.push('…');
    }
    let offset = text.chars().count();
    text.push_str(original);
    if end < body.len() && !body[end..].starts_with(['\n', '\r']) {
        text.push('…');
    }

    let mut marks = Vec::new();
    for word in words {
        for (pos, hit) in part.match_indices(word) {
            let i = offset + part[..pos].chars().count();
            marks.extend(i..i + hit.chars().count());
        }
    }
    marks.sort_unstable();
    marks.dedup();
    BodySnippet { text, marks }
}
