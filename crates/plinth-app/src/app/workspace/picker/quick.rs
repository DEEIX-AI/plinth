//! 文件优先的快速搜索。每类结果独立处理打开、复制路径和行号跳转等操作。

mod articles;
mod body;
mod relevance;
pub(super) use body::{PendingBody, WaitingForIndex};
mod grouped;
mod names;
mod rank;
mod search;

use super::*;
use crate::app::input::palette::action_requires_confirm;
use crate::app::workspace::note_search::SearchNote;
use crate::keymap::Action;
use crate::layout::Setting;
use plinth_editor::QuickQuery;
use rank::RankedHits;
use search::Search;
use std::collections::HashSet;

const LIMIT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuickHit {
    File(usize),
    Open(DocumentId),
    Location(usize),
    Setting(Setting),
    Command(Action),
}

impl QuickHit {
    pub(super) fn file(self) -> Option<usize> {
        match self {
            Self::File(index) => Some(index),
            _ => None,
        }
    }
}

// Early and final rows share the same immutable excerpt.
type Passage = (usize, std::sync::Arc<SearchNote>);

// File name highlights use path coordinates. Title and excerpt highlights each
// use their own displayed text, even when all three matched the same file.
pub(super) struct QuickRow {
    hit: QuickHit,
    marks: Vec<usize>,
    preview: Option<articles::Preview>,
    window: Option<Passage>,
    // Rows are rebuilt on query or index changes. Only visited rows need a longer excerpt.
    detail: std::cell::OnceCell<articles::Detail>,
}

impl QuickRow {
    fn plain(hit: QuickHit) -> Self {
        Self::label(hit, Vec::new())
    }

    fn label(hit: QuickHit, marks: Vec<usize>) -> Self {
        Self {
            hit,
            marks,
            preview: None,
            window: None,
            detail: Default::default(),
        }
    }
}

impl Picker {
    pub(crate) fn quick_hit(&self, row: usize) -> Option<QuickHit> {
        self.quick.get(row).map(|r| r.hit)
    }

    pub(crate) fn quick_hits(&self) -> impl ExactSizeIterator<Item = QuickHit> + '_ {
        self.quick.iter().map(|r| r.hit)
    }

    pub(crate) fn quick_file(&self, row: usize) -> Option<usize> {
        self.quick_hit(row)?.file()
    }

    pub(crate) fn quick_snippet(&self, row: usize) -> Option<&dialog::BodySnippet> {
        self.notebook_cache.quick_index()?;
        Some(&self.quick.get(row)?.preview.as_ref()?.snippet)
    }

    fn indexed_note<'a>(&'a self, row: &'a QuickRow) -> Option<&'a SearchNote> {
        let i = row.hit.file()?;
        if !self.index.is_allowed(i) || !self.accepts_file(i) {
            return None;
        }
        let note = self
            .notebook_cache
            .quick_index()?
            .note(&self.index.absolute(i)?)?;
        Some(row.window.as_ref().map_or(note, |(_, body)| body.as_ref()))
    }

    // Recheck a short piece of visible text after loading, not the old line number.
    pub(super) fn selected_passage(&self) -> Option<plinth_preview::markdown::SearchPassage> {
        let row = self.quick.get(self.selected)?;
        let preview = row.preview.as_ref().filter(|p| p.jump)?;
        let note = self.indexed_note(row)?;
        let at = preview.at?;
        let start = row.window.as_ref().map_or(0, |(start, _)| *start);
        plinth_preview::markdown::SearchPassage::new(&note.body, start, at)
    }

    pub(crate) fn quick_detail(&self, row: usize) -> Option<&articles::Detail> {
        let row = self.quick.get(row)?;
        let note = self.indexed_note(row)?;
        Some(row.detail.get_or_init(|| {
            let query = relevance::normalize(self.search_query(self.input.text()).0);
            let at = row.preview.as_ref().and_then(|preview| preview.at);
            articles::detail(note, at, &query)
        }))
    }

    pub(crate) fn quick_heading(&self, row: usize) -> Option<&dialog::BodySnippet> {
        self.notebook_cache.quick_index()?;
        self.quick.get(row)?.preview.as_ref()?.heading.as_ref()
    }
}

fn searchable(action: Action) -> bool {
    use Action::*;
    // 只开放导航和新建入口。保存、导出、切换偏好等需要显式进入命令面板。
    !action_requires_confirm(action)
        && matches!(
            action,
            Find | FindInFiles
                | RecentFiles
                | GoToSymbol
                | GoToLine
                | GoBack
                | GoForward
                | NewFile
                | NewFromTemplate
                | InsertTemplate
                | InsertCurrentDate
                | InsertCurrentTime
                | SaveAsTemplate
                | OpenTemplatesFolder
                | NewWindow
                | OpenFile
                | OpenFolder
                | OpenRecent
                | LocalHistory
                | ReopenClosed
                | NextTab
                | PreviousTab
                | Settings
                | ReleaseNotes
                | MarkdownReference
                | KeyboardShortcuts
                | OpenImageSettings
                | OpenExportSettings
                | FocusSidebar
                | ShowFiles
                | ShowOutline
                | NextPane
                | PreviousPane
                | RevealActiveFile
        )
}

impl App {
    /// 高亮位置均为原文字符下标，文件相对于完整相对路径。
    pub(crate) fn picker_matched(&self, row: usize) -> &[usize] {
        self.overlays
            .picker
            .quick
            .get(row)
            .map_or(&[], |r| &r.marks)
    }

    /// 普通查询与空输入均可访问最近项目。只取历史快照，不扫描其他工作区。
    pub(super) fn quick_locations(&self) -> Vec<Recent<PathBuf>> {
        if self.config.remember_recent_files == Some(false) {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        self.recent_workspace_items(true, usize::MAX)
            .into_iter()
            .map(|item| Recent::Folder(item.path))
            .chain(
                self.recent_file_items_filtered()
                    .into_iter()
                    .filter(|path| {
                        !self
                            .editor
                            .workspace
                            .as_ref()
                            .is_some_and(|ws| ws.folder_of(path).is_some())
                    })
                    .map(|path| Recent::File(path.to_owned())),
            )
            .filter(|item| seen.insert(item.path().to_owned()))
            .collect()
    }

    pub(super) fn refresh_quick_open(&mut self, text: &str) {
        let text = text.trim();
        let recent_only = self.overlays.picker.filter == PickerFilter::Recent;
        let rows = if recent_only && (text.is_empty() || !self.overlays.picker.literal_body()) {
            self.quick_recent_files(text)
        } else if text.is_empty() {
            self.quick_defaults()
        } else if self.product_search_shows_filters() && self.overlays.picker.goto.is_none() {
            self.refresh_grouped(text);
            return;
        } else {
            self.quick_search(text)
        };
        self.install_quick_rows(rows, text);
    }

    fn install_quick_rows(&mut self, rows: Vec<QuickRow>, text: &str) {
        let picker = &mut self.overlays.picker;
        let recent_only = picker.filter == PickerFilter::Recent;
        if recent_only {
            picker.recent = rows.len();
        }
        if rows.is_empty() && !text.is_empty() {
            // 带文件名的跳转如果没找到文件，不能误跳当前文档。
            picker.goto = None;
        }
        picker.hits = (0..rows.len()).collect();
        picker.quick = rows;
        picker.selected = picker
            .quick_pin
            .and_then(|hit| picker.quick_hits().position(|row| row == hit))
            .unwrap_or(0);
    }

    fn quick_recent_files(&self, text: &str) -> Vec<QuickRow> {
        let p = &self.overlays.picker;
        let mut query = QuickQuery::new(text);
        let paths: Vec<&Path> = if self.config.remember_recent_files != Some(false) {
            self.recent_file_paths().collect()
        } else {
            self.history.files.iter().map(PathBuf::as_path).collect()
        };
        paths
            .into_iter()
            .filter_map(|path| {
                let i = p.index.position_of(path)?;
                if !p.accepts_file(i) {
                    return None;
                }
                if !text.is_empty() {
                    query.score_file(p.index.file(i)?, p.search_field == SearchField::Name)?;
                }
                Some(QuickRow::label(
                    QuickHit::File(i),
                    query.positions().to_vec(),
                ))
            })
            .collect()
    }

    fn quick_defaults(&mut self) -> Vec<QuickRow> {
        let p = &self.overlays.picker;
        let include_all_workspaces =
            self.editor.root().is_none() || p.search_scope == SearchScope::AllWorkspaces;
        let active = self.editor.active().and_then(|d| d.path.as_deref());
        let mut rows = Vec::new();
        let mut sections = Vec::new();
        let mut seen = HashSet::new();

        if self.editor.root().is_none() {
            // 无工作区起始页：先列最近文件，再列最近工作区（已过滤系统临时路径）。
            if self.config.remember_recent_files != Some(false) {
                for path in self
                    .recent_file_items_filtered()
                    .into_iter()
                    .filter(|path| Some(*path) != active)
                {
                    if let Some(i) = p
                        .locations
                        .iter()
                        .position(|r| matches!(r, Recent::File(f) if f == path))
                    {
                        rows.push(QuickRow::plain(QuickHit::Location(i)));
                    }
                }
            }
            rows.extend(
                p.locations
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches!(r, Recent::File(f) if Some(f.as_path()) == active))
                    .map(|(i, _)| QuickRow::plain(QuickHit::Location(i))),
            );
            let file_count = rows.len();
            let folders: Vec<_> = p
                .locations
                .iter()
                .enumerate()
                .filter(|(_, r)| matches!(r, Recent::Folder(_)))
                .take(LIMIT)
                .map(|(i, _)| QuickRow::plain(QuickHit::Location(i)))
                .collect();
            let folder_count = folders.len();
            if file_count > 0 && folder_count > 0 {
                sections.push(SearchSection {
                    row: 0,
                    group: SearchGroup::Recent,
                    more: false,
                });
                sections.push(SearchSection {
                    row: file_count,
                    group: SearchGroup::Workspaces,
                    more: false,
                });
            }
            rows.extend(folders);
            let p = &mut self.overlays.picker;
            p.recent = file_count;
            p.sections = sections;
            p.index.forget_query();
            return rows;
        }

        // 有工作区态：默认仅展示当前工作区（或选定子目录）内文件，严禁混入其他工作区条目；
        // 仅当用户显式切换作用域为「全部工作区」时才附带跨工作区最近文件与工作区。
        if self.config.remember_recent_files != Some(false) {
            for path in self
                .recent_file_items_filtered()
                .into_iter()
                .filter(|path| Some(*path) != active)
            {
                if let Some(i) = p.index.position_of(path)
                    && p.accepts_file(i)
                    && seen.insert(i)
                {
                    rows.push(QuickRow::plain(QuickHit::File(i)));
                }
            }
        }
        let recent = rows.len();
        let remaining = plinth_editor::PICKER_MAX_RESULTS.saturating_sub(rows.len());
        rows.extend(
            (0..p.index.len())
                .filter(|&i| !seen.contains(&i) && p.index.is_allowed(i) && p.accepts_file(i))
                .take(remaining)
                .map(|i| QuickRow::plain(QuickHit::File(i))),
        );
        if !rows.is_empty() && self.product_search_shows_filters() {
            sections.push(SearchSection {
                row: 0,
                group: if recent > 0 {
                    SearchGroup::Recent
                } else {
                    SearchGroup::Documents
                },
                more: false,
            });
        }
        if include_all_workspaces
            && p.search_field == SearchField::All
            && p.search_type.is_none()
            && p.modified_filter.is_none()
        {
            let ext_start = rows.len();
            let mut ext_rows = Vec::new();
            if self.config.remember_recent_files != Some(false) {
                for path in self
                    .recent_file_items_filtered()
                    .into_iter()
                    .filter(|path| Some(*path) != active)
                {
                    if p.index.position_of(path).is_none()
                        && let Some(i) = p
                            .locations
                            .iter()
                            .position(|r| matches!(r, Recent::File(f) if f == path))
                    {
                        ext_rows.push(QuickRow::plain(QuickHit::Location(i)));
                    }
                }
            }
            ext_rows.extend(
                p.locations
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches!(r, Recent::Folder(_)))
                    .take(6)
                    .map(|(i, _)| QuickRow::plain(QuickHit::Location(i))),
            );
            if !ext_rows.is_empty() {
                if self.product_search_shows_filters() {
                    sections.push(SearchSection {
                        row: ext_start,
                        group: SearchGroup::Workspaces,
                        more: false,
                    });
                }
                rows.extend(ext_rows);
            }
        }
        let p = &mut self.overlays.picker;
        p.recent = recent;
        p.sections = sections;
        p.index.forget_query();
        rows
    }

    fn quick_search(&mut self, text: &str) -> Vec<QuickRow> {
        let mut search = Search::new(text);
        let candidates = search.candidates(self);
        let ranked = RankedHits::select(candidates);
        let mut rows: Vec<_> = ranked
            .primary
            .into_iter()
            .chain(ranked.paths)
            .take(LIMIT)
            .map(|hit| search.row(self, hit))
            .collect();
        if rows.is_empty() {
            rows.extend(
                ranked
                    .extensions
                    .into_iter()
                    .take(LIMIT)
                    .map(|hit| search.row(self, hit)),
            );
        }
        rows
    }

    pub(super) fn accept_quick_hit(&mut self) {
        let p = &self.overlays.picker;
        if p.pin_missing() {
            return;
        }
        let hit = p.quick_hit(p.selected);
        let goto = self.overlays.picker.goto.take();
        match hit {
            Some(QuickHit::Location(i)) => {
                let entry = self.overlays.picker.locations.get(i).cloned();
                self.close_picker();
                match entry {
                    Some(Recent::Folder(path)) => self.open_recent_folder(&path),
                    Some(Recent::File(path)) => self.open_recent_file_at(&path, goto),
                    None => {}
                }
            }
            Some(QuickHit::File(i)) => {
                if let Some(path) = self.overlays.picker.index.absolute(i) {
                    let passage = self.overlays.picker.selected_passage();
                    self.close_picker();
                    self.open_search_result(&path, goto, passage);
                }
            }
            Some(QuickHit::Open(id)) => {
                self.close_picker();
                if let Some(i) = self.editor.index_of(id) {
                    self.activate_tab(i);
                    if let Some(goto) = goto {
                        self.when_loaded(move |app| app.goto_line(&goto));
                    }
                }
            }
            Some(QuickHit::Setting(setting)) => {
                self.close_picker();
                self.open_settings_target(crate::plinth::SettingsTarget::Item(setting));
            }
            Some(QuickHit::Command(action))
                if searchable(action) && self.action_available(action) =>
            {
                self.execute_palette_action(action)
            }
            None => {
                let Some(goto) = goto.filter(|_| self.editor.active.is_some()) else {
                    return;
                };
                self.close_picker();
                self.focus = Focus::Editor;
                self.goto_line(&goto);
            }
            _ => return,
        }
        self.request_redraw();
    }
}
