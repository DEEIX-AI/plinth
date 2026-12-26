//! 写作模式下的快速搜索对话框、目录筛选与选中项操作。

use std::collections::{BTreeMap, BTreeSet};

use super::{FolderOption, QuickHit};
use crate::app::*;

/// 识别系统临时截图/暂存目录等瞬态噪声路径（不影响测试使用的通用 `temp_dir`）。
pub(crate) fn is_ephemeral_temp_path(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        let lower = s.to_ascii_lowercase();
        lower == "temporaryitems"
            || lower == "apptranslocation"
            || lower.contains("nsird_screencaptureui")
    })
}

impl App {
    /// 写作工作区中按下 `⌘P` 时使用居中产品化搜索对话框，专用子面板与工程模式仍沿用各自样式。
    pub(crate) fn product_search_dialog(&self) -> bool {
        let p = &self.overlays.picker;
        p.open
            && self.writing_workspace()
            && p.property.is_none()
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

    /// 产品化搜索弹框支持右侧预览的模式：工作区文件搜索，或无工作区/单文件模式下的最近与已打开文档搜索。
    /// 命令（`>`）、符号（`@`）和标题（`#`）模式保持紧凑单栏，不显示预览面板。
    pub(crate) fn product_search_shows_preview(&self) -> bool {
        self.product_search_dialog()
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

    /// 收集当前工作区可见的非空相对文件夹列表。
    ///
    /// 无搜索词时按可折叠树形层级仅输出顶层和已展开节点的子目录；
    /// 输入搜索词时切换为扁平模糊检索并附带父路径面包屑。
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
        let mut options: Vec<FolderOption> = if text.is_empty() {
            let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for dir in &dirs {
                let parent = dir.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
                children.entry(parent).or_default().push(dir.clone());
            }
            for list in children.values_mut() {
                list.sort_by(|a, b| {
                    let na = a.rsplit_once('/').map_or(a.as_str(), |(_, n)| n);
                    let nb = b.rsplit_once('/').map_or(b.as_str(), |(_, n)| n);
                    plinth_editor::natural_cmp(na, nb)
                });
            }
            let expanded = &self.overlays.picker.folder_expanded;
            let mut out = Vec::new();
            fn emit(
                parent: &str,
                depth: usize,
                children: &BTreeMap<String, Vec<String>>,
                expanded: &std::collections::HashSet<String>,
                out: &mut Vec<FolderOption>,
            ) {
                let Some(kids) = children.get(parent) else {
                    return;
                };
                for path in kids {
                    let name = path.rsplit_once('/').map_or(path.as_str(), |(_, n)| n);
                    let has_children = children.get(path.as_str()).is_some_and(|v| !v.is_empty());
                    let is_expanded = has_children && expanded.contains(path.as_str());
                    out.push(FolderOption {
                        path: path.clone(),
                        name: name.to_owned(),
                        parent: parent.to_owned(),
                        depth,
                        has_children,
                        expanded: is_expanded,
                    });
                    if is_expanded {
                        emit(path, depth + 1, children, expanded, out);
                    }
                }
            }
            emit("", 0, &children, expanded, &mut out);
            out
        } else {
            let mut q = plinth_editor::QuickQuery::new(text);
            let mut scored: Vec<_> = dirs
                .into_iter()
                .filter_map(|dir| q.score(&dir).map(|score| (score, dir)))
                .collect();
            scored.sort();
            scored
                .into_iter()
                .map(|(_, path)| {
                    let (parent, name) = match path.rsplit_once('/') {
                        Some((p, n)) => (p.to_owned(), n.to_owned()),
                        None => (String::new(), path.clone()),
                    };
                    FolderOption {
                        path,
                        name,
                        parent,
                        depth: 0,
                        has_children: false,
                        expanded: false,
                    }
                })
                .collect()
        };
        let max_sel = options.len() + 1;
        self.overlays.picker.folder_options = std::mem::take(&mut options);
        self.overlays.picker.folder_selected = self.overlays.picker.folder_selected.min(max_sel);
        self.overlays.picker.folder_scroll = 0.0;
    }

    /// 切换文件夹下拉树中第 `opt_idx` 项的展开/收起状态。
    pub(in crate::app) fn toggle_folder_dropdown_node(&mut self, opt_idx: usize) {
        let Some(opt) = self.overlays.picker.folder_options.get(opt_idx) else {
            return;
        };
        if !opt.has_children {
            return;
        }
        let path = opt.path.clone();
        if !self.overlays.picker.folder_expanded.remove(&path) {
            self.overlays.picker.folder_expanded.insert(path.clone());
        }
        let prev_scroll = self.overlays.picker.folder_scroll;
        self.refresh_folder_dropdown_options();
        self.overlays.picker.folder_scroll = prev_scroll;
        if let Some(pos) = self
            .overlays
            .picker
            .folder_options
            .iter()
            .position(|o| o.path == path)
        {
            self.overlays.picker.folder_selected = pos + 2;
        }
        self.request_redraw();
    }

    /// 树形模式下用左右方向键展开/进入或收起/跳回父目录。
    pub(in crate::app) fn step_folder_dropdown_tree(&mut self, expand: bool) {
        use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H};
        if !self.overlays.picker.folder_query.text().trim().is_empty() {
            return;
        }
        let sel = self.overlays.picker.folder_selected;
        if sel < 2 {
            return;
        }
        let opt_idx = sel - 2;
        let Some(opt) = self.overlays.picker.folder_options.get(opt_idx).cloned() else {
            return;
        };
        if expand {
            if opt.has_children && !opt.expanded {
                self.toggle_folder_dropdown_node(opt_idx);
            } else if opt.has_children && opt.expanded {
                self.move_folder_dropdown(true);
            }
        } else if opt.has_children && opt.expanded {
            self.toggle_folder_dropdown_node(opt_idx);
        } else if !opt.parent.is_empty()
            && let Some(parent_idx) = self
                .overlays
                .picker
                .folder_options
                .iter()
                .position(|o| o.path == opt.parent)
        {
            let next = parent_idx + 2;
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
    }

    /// 仅解析普通文件检索的选中行，命令、符号和标题使用各自的索引。
    pub(crate) fn quick_open_selection(&self) -> Option<QuickHit> {
        let picker = &self.overlays.picker;
        if !self.quick_open_recents() && !self.product_search_shows_filters() {
            return None;
        }
        if picker.pin_missing()
            || picker.has_open_popover()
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
        let has_file_preview_header = match self.quick_open_selection() {
            Some(QuickHit::File(_)) => true,
            Some(QuickHit::Open(id)) => self
                .editor
                .document(id)
                .and_then(|d| d.path.as_ref())
                .is_some(),
            Some(QuickHit::Location(i)) => matches!(
                self.overlays.picker.locations.get(i),
                Some(Recent::File(p)) if self.may_exist(p)
            ),
            _ => false,
        };
        let preview_visible = self.state.quick_search_preview
            && self.product_search_shows_preview()
            && has_file_preview_header
            && self
                .search_preview_area(&crate::app::workspace::picker::picker_parts(
                    self,
                    self.picker_rect(),
                ))
                .is_some();
        if preview_visible {
            self.overlays.picker.preview_copied = Some((
                path_str,
                Instant::now() + std::time::Duration::from_millis(1600),
            ));
            if self.picker_backdrop_eligible() {
                self.request_overlay_redraw();
            } else {
                self.request_redraw();
            }
        } else {
            self.overlays.picker.preview_copied = None;
            self.notify(
                NoticeKind::Done,
                plinth_i18n::t!("workspace-search-dialog-copied-path", path = path_str),
            );
        }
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
        let width = 304.0_f32.min((card.w - 28.0).max(160.0));
        let x = anchor_x.clamp(
            card.x + 14.0,
            (card.right() - 14.0 - width).max(card.x + 14.0),
        );
        let y = (parts.actions.bottom() + 2.0).min(card.bottom() - 40.0);
        let rows = (2 + self.overlays.picker.folder_options.len()).max(2);
        let wanted_h = FOLDER_POPOVER_HEADER_H + rows.min(7) as f32 * FOLDER_POPOVER_ROW_H + 8.0;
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
            (2 + self.overlays.picker.folder_options.len()) as f32 * FOLDER_POPOVER_ROW_H;
        let max = (content_h - list_h).max(0.0);
        self.overlays.picker.folder_scroll =
            (self.overlays.picker.folder_scroll - dy).clamp(0.0, max);
    }

    /// 上下键移动文件夹下拉列表高亮项并保持在可视区域内。
    pub(in crate::app) fn move_folder_dropdown(&mut self, down: bool) {
        use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H};
        let total = 2 + self.overlays.picker.folder_options.len();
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
        self.overlays.picker.search_scope = match idx {
            0 => super::SearchScope::CurrentWorkspace,
            1 => super::SearchScope::AllWorkspaces,
            i => self
                .overlays
                .picker
                .folder_options
                .get(i - 2)
                .map(|opt| opt.path.clone())
                .map_or(
                    super::SearchScope::CurrentWorkspace,
                    super::SearchScope::Folder,
                ),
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
