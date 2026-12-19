//! Notion 风格产品化 `⌘P` 搜索对话框的状态筛选、范围限定与正文全文摘要检索。

use std::collections::BTreeSet;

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

    /// 未打开目录时，只在最近工作区与文件中查找。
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
        let q = crate::app::input::palette::needle(self.overlays.picker.folder_query.text().trim());
        let mut options: Vec<String> = if q.is_empty() {
            dirs.into_iter().collect()
        } else {
            let mut scored: Vec<(u32, String)> = dirs
                .into_iter()
                .filter_map(|dir| {
                    crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, &dir)
                        .map(|score| (score, dir))
                })
                .collect();
            scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, dir)| dir).collect()
        };
        let max_sel = options.len();
        self.overlays.picker.folder_options = std::mem::take(&mut options);
        self.overlays.picker.folder_selected = self.overlays.picker.folder_selected.min(max_sel);
        self.overlays.picker.folder_scroll = 0.0;
    }

    /// 仅匹配文件名部分（用于开启「仅搜索标题」开关时屏蔽目录名与正文干扰）。
    pub(in crate::app) fn title_only_matches_file(&self, query: &str, file_path: &str) -> bool {
        let name = file_path.rsplit('/').next().unwrap_or(file_path);
        let q = crate::app::input::palette::needle(query);
        if q.is_empty() {
            return true;
        }
        crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, name).is_some()
    }

    /// 利用后台笔记索引补充命中文档正文的文章，并提取可读的单行摘要片段。
    pub(in crate::app) fn collect_body_search_matches(
        &self,
        query: &str,
        already: &[usize],
        limit: usize,
    ) -> Vec<(usize, String)> {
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
        let mut out = Vec::new();
        for note in &note_idx.notes {
            let Some(file_idx) = self.overlays.picker.index.position_of(&note.path) else {
                continue;
            };
            if already.contains(&file_idx) {
                continue;
            }
            let Some(file) = self.overlays.picker.index.file(file_idx) else {
                continue;
            };
            if !self.file_in_picker_scope(file.path) {
                continue;
            }
            if !words
                .iter()
                .all(|w| note.body.contains(w) || note.title_key.contains(w))
            {
                continue;
            }
            let snippet = extract_body_snippet(&note.preview, words[0]);
            out.push((file_idx, snippet));
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    /// 仅解析普通文件检索的选中行，命令、符号和标题使用各自的索引。
    pub(crate) fn quick_open_selection(&self) -> Option<usize> {
        let picker = &self.overlays.picker;
        if !self.quick_open_recents() && !self.product_search_shows_filters() {
            return None;
        }
        if picker.folder_dropdown_open || picker.filter == PickerFilter::Folders {
            return None;
        }
        picker.hits.get(picker.selected).copied()
    }

    /// 复制当前选中文档的相对路径（无相对路径时取绝对路径）到系统剪贴板并轻提示。
    pub(in crate::app) fn picker_copy_selected_path(&mut self) -> bool {
        if !self.product_search_dialog() {
            return false;
        }
        let Some(index) = self.quick_open_selection() else {
            return false;
        };
        let picker = &self.overlays.picker;
        let path_str = if self.editor.root().is_none() {
            picker
                .locations
                .get(index)
                .map(|entry| entry.path().display().to_string())
        } else {
            picker
                .index
                .file(index)
                .map(|file| file.path.to_owned())
                .or_else(|| {
                    picker
                        .index
                        .absolute(index)
                        .map(|p| p.display().to_string())
                })
        };
        let Some(path_str) = path_str else {
            return false;
        };
        self.set_clipboard(path_str.clone(), false);
        self.flash(plinth_i18n::t!(
            "workspace-search-dialog-copied-path",
            path = path_str
        ));
        true
    }

    /// `⌘↵`：在新标签页中打开当前选中的文档，并自动展开多标签栏；其他条目沿用普通回车。
    pub(in crate::app) fn picker_accept_in_new_tab(&mut self) {
        if !self.product_search_dialog() {
            self.picker_accept();
            return;
        }
        let picker = &self.overlays.picker;
        let path = self.quick_open_selection().and_then(|index| {
            if self.editor.root().is_some() {
                return picker.index.absolute(index);
            }
            match picker.locations.get(index)? {
                Recent::File(path) if self.may_exist(path) => Some(path.clone()),
                _ => None,
            }
        });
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

    /// 复用最近项目的名称和路径匹配规则，同分时维持原有顺序。
    fn quick_open_locations(&self, query: &str) -> Vec<usize> {
        let needle = crate::app::input::palette::needle(query);
        let mut matches = Vec::new();
        for (hit, entry) in self.overlays.picker.locations.iter().enumerate() {
            let path = entry.path();
            if needle.is_empty() {
                matches.push((0, hit));
                continue;
            }
            let name = self.workspace_name(path);
            let own = plinth_editor::display_name(path);
            let parent = path
                .parent()
                .map(|p| self.workspace_path_label(p))
                .unwrap_or_default();
            if let Some(score) = super::super::recent::folder_rank(&needle, &name, &parent)
                .or_else(|| super::super::recent::folder_rank(&needle, &own, &parent))
            {
                matches.push((score, hit));
            }
        }
        matches.sort_by_key(|(score, _)| *score);
        matches
            .into_iter()
            .take(plinth_editor::PICKER_MAX_RESULTS)
            .map(|(_, hit)| hit)
            .collect()
    }

    /// 快速打开只列出工作区与文件。命令面板由独立的 `palette_refresh` 处理。
    pub(super) fn refresh_quick_open(&mut self, query: &str) {
        let trimmed = query.trim();
        if self.editor.root().is_none() {
            self.overlays.picker.hits = self.quick_open_locations(trimmed);
            return;
        }

        self.overlays.picker.hits = if trimmed.is_empty() {
            let mut file_hits: Vec<usize> = self
                .overlays
                .picker
                .index
                .search("")
                .into_iter()
                .filter(|&i| {
                    self.overlays
                        .picker
                        .index
                        .file(i)
                        .is_some_and(|f| self.file_in_picker_scope(f.path))
                })
                .collect();
            let active = self.editor.active().and_then(|d| d.path.as_deref());
            let recent: Vec<usize> = self
                .history
                .files
                .iter()
                .filter(|p| Some(p.as_path()) != active)
                .filter_map(|p| self.overlays.picker.index.position_of(p))
                .filter(|&i| {
                    self.overlays
                        .picker
                        .index
                        .file(i)
                        .is_some_and(|f| self.file_in_picker_scope(f.path))
                })
                .collect();
            file_hits.retain(|i| !recent.contains(i));
            self.overlays.picker.recent = recent.len();
            recent
                .into_iter()
                .chain(file_hits)
                .take(plinth_editor::PICKER_MAX_RESULTS)
                .collect()
        } else {
            let title_only = self.overlays.picker.title_only;
            let mut file_hits: Vec<usize> = self
                .overlays
                .picker
                .index
                .search(query)
                .into_iter()
                .filter(|&i| {
                    self.overlays.picker.index.file(i).is_some_and(|file| {
                        self.file_in_picker_scope(file.path)
                            && (!title_only || self.title_only_matches_file(trimmed, file.path))
                    })
                })
                .collect();
            let q = crate::app::input::palette::needle(trimmed);
            if !q.is_empty() && file_hits.len() < 16 {
                let mut extra: Vec<(u32, usize)> = (0..self.overlays.picker.index.len())
                    .filter(|i| !file_hits.contains(i))
                    .filter_map(|i| {
                        let file = self.overlays.picker.index.file(i)?;
                        if !self.file_in_picker_scope(file.path) {
                            return None;
                        }
                        let haystack = if title_only {
                            file.path.rsplit('/').next().unwrap_or(file.path)
                        } else {
                            file.path
                        };
                        let score =
                            crate::app::input::pinyin::fuzzy_score_with_pinyin(&q, haystack)?;
                        Some((score, i))
                    })
                    .collect();
                extra.sort_unstable();
                for (_, i) in extra {
                    file_hits.push(i);
                    if file_hits.len() >= 24 {
                        break;
                    }
                }
            }
            if !title_only
                && self.product_search_dialog()
                && self.overlays.picker.goto.is_none()
                && file_hits.len() < 24
            {
                let body_matches =
                    self.collect_body_search_matches(trimmed, &file_hits, 24 - file_hits.len());
                for (idx, snippet) in body_matches {
                    self.overlays.picker.body_snippets.insert(idx, snippet);
                    file_hits.push(idx);
                }
            }
            file_hits.truncate(24);
            file_hits
        };
    }
}

fn extract_body_snippet(preview: &str, keyword: &str) -> String {
    let lower = preview.to_lowercase();
    let best_line = preview
        .lines()
        .find(|line| line.to_lowercase().contains(keyword))
        .or_else(|| {
            lower
                .find(keyword)
                .map(|_| preview.lines().next().unwrap_or(preview))
        })
        .unwrap_or(preview);
    let cleaned = best_line
        .trim_start_matches(['#', '-', '*', '>', ' ', '\t'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = cleaned.chars();
    let head: String = chars.by_ref().take(68).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
