//! 文件优先的快速搜索。每类结果独立处理打开、复制路径和行号跳转等操作。

mod rank;
mod search;

use super::*;
use crate::app::input::palette::action_requires_confirm;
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
    fn file(self) -> Option<usize> {
        match self {
            Self::File(index) => Some(index),
            _ => None,
        }
    }
}

// 高亮下标跟随结果行。正文命中只标注摘要，不能把位置套用到文件名上。
pub(super) enum QuickRow {
    Label(QuickHit, Vec<usize>),
    Body(usize, dialog::BodySnippet),
}

impl QuickRow {
    fn plain(hit: QuickHit) -> Self {
        Self::Label(hit, Vec::new())
    }

    fn hit(&self) -> QuickHit {
        match self {
            Self::Label(hit, _) => *hit,
            Self::Body(index, _) => QuickHit::File(*index),
        }
    }
}

impl Picker {
    pub(crate) fn quick_hit(&self, row: usize) -> Option<QuickHit> {
        self.quick.get(row).map(QuickRow::hit)
    }

    pub(crate) fn quick_hits(&self) -> impl ExactSizeIterator<Item = QuickHit> + '_ {
        self.quick.iter().map(QuickRow::hit)
    }

    pub(crate) fn quick_file(&self, row: usize) -> Option<usize> {
        self.quick_hit(row)?.file()
    }

    pub(crate) fn quick_snippet(&self, row: usize) -> Option<&dialog::BodySnippet> {
        match self.quick.get(row)? {
            QuickRow::Body(_, snippet) => Some(snippet),
            QuickRow::Label(..) => None,
        }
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
        match self.overlays.picker.quick.get(row) {
            Some(QuickRow::Label(_, marks)) => marks,
            _ => &[],
        }
    }

    /// 普通查询与空输入均可访问最近项目。只取历史快照，不扫描其他工作区。
    pub(super) fn quick_locations(&self) -> Vec<Recent<PathBuf>> {
        if self.config.remember_recent_files == Some(false) {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        self.state
            .recent
            .iter()
            .filter(|p| self.editor.root() != Some(p.as_path()))
            .cloned()
            .map(Recent::Folder)
            .chain(
                self.recent_file_paths()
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
        let rows = if recent_only {
            self.quick_recent_files(text)
        } else if text.is_empty() {
            self.quick_defaults()
        } else {
            self.quick_search(text)
        };
        let picker = &mut self.overlays.picker;
        if recent_only {
            picker.recent = rows.len();
        }
        if rows.is_empty() && !text.is_empty() {
            // 带文件名的跳转如果没找到文件，不能误跳当前文档。
            picker.goto = None;
        }
        picker.hits = (0..rows.len()).collect();
        picker.quick = rows;
    }

    fn quick_recent_files(&self, text: &str) -> Vec<QuickRow> {
        let p = &self.overlays.picker;
        let mut query = QuickQuery::new(text);
        self.history
            .files
            .iter()
            .filter_map(|path| {
                let i = p.index.position_of(path)?;
                if !text.is_empty() {
                    query.score_file(p.index.file(i)?, p.title_only)?;
                }
                Some(QuickRow::Label(
                    QuickHit::File(i),
                    query.positions().to_vec(),
                ))
            })
            .collect()
    }

    fn quick_defaults(&mut self) -> Vec<QuickRow> {
        let p = &self.overlays.picker;
        let scoped = p.title_only || p.scope_folder.is_some();
        let active = self.editor.active().and_then(|d| d.path.as_deref());
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        if self.config.remember_recent_files != Some(false) {
            for path in self
                .recent_file_paths()
                .filter(|path| Some(*path) != active)
            {
                if self.editor.root().is_some()
                    && let Some(i) = p.index.position_of(path)
                    && p.index
                        .file(i)
                        .is_some_and(|f| self.file_in_picker_scope(f.path))
                    && seen.insert(i)
                {
                    rows.push(QuickRow::plain(QuickHit::File(i)));
                } else if !scoped
                    && let Some(i) = p
                        .locations
                        .iter()
                        .position(|r| matches!(r, Recent::File(f) if f == path))
                {
                    rows.push(QuickRow::plain(QuickHit::Location(i)));
                }
            }
        }
        if self.editor.root().is_none() {
            rows.extend(
                p.locations
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches!(r, Recent::File(f) if Some(f.as_path()) == active))
                    .map(|(i, _)| QuickRow::plain(QuickHit::Location(i))),
            );
        }
        let recent = rows.len();
        if !scoped {
            rows.extend(
                p.locations
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches!(r, Recent::Folder(_)))
                    .take(if self.editor.root().is_some() {
                        3
                    } else {
                        LIMIT
                    })
                    .map(|(i, _)| QuickRow::plain(QuickHit::Location(i))),
            );
        }
        if self.editor.root().is_none() {
            return rows;
        }
        let remaining = plinth_editor::PICKER_MAX_RESULTS.saturating_sub(rows.len());
        rows.extend(
            (0..p.index.len())
                .filter(|&i| {
                    !seen.contains(&i)
                        && p.index.is_allowed(i)
                        && p.index
                            .file(i)
                            .is_some_and(|f| self.file_in_picker_scope(f.path))
                })
                .take(remaining)
                .map(|i| QuickRow::plain(QuickHit::File(i))),
        );
        let p = &mut self.overlays.picker;
        p.recent = recent;
        p.index.forget_query();
        rows
    }

    fn quick_search(&mut self, text: &str) -> Vec<QuickRow> {
        let mut search = Search::new(text);
        let ranked = RankedHits::select(search.candidates(self));
        let mut rows: Vec<_> = ranked
            .primary
            .into_iter()
            .map(|hit| search.row(self, hit))
            .collect();

        // 正文排在路径之前。同一文件只有一行，正文摘要优先于目录命中。
        let mut files = HashSet::new();
        if rows.len() < LIMIT
            && self.overlays.picker.goto.is_none()
            && self.product_search_shows_filters()
            && !self.overlays.picker.title_only
        {
            files.extend(rows.iter().filter_map(|row| row.hit().file()));
            let body = self.collect_body_search_matches(text, &files, LIMIT - rows.len());
            for (i, snippet) in body {
                files.insert(i);
                rows.push(QuickRow::Body(i, snippet));
            }
        }
        let paths = ranked
            .paths
            .into_iter()
            .filter(|hit| hit.file().is_none_or(|i| !files.contains(&i)));
        rows.extend(
            paths
                .take(LIMIT - rows.len())
                .map(|hit| search.row(self, hit)),
        );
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
                    self.close_picker();
                    self.open_file_at(&path, goto);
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
