//! 文件优先的快速搜索。每类结果独立处理打开、复制路径和行号跳转等操作。

use super::*;
use crate::app::input::palette::{action_requires_confirm, palette};
use crate::keymap::Action;
use crate::layout::Setting;
use plinth_editor::{MatchKind, MatchRank, QuickQuery};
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

impl Picker {
    pub(crate) fn quick_hit(&self, row: usize) -> Option<QuickHit> {
        let &index = self.hits.get(row)?;
        if self.recent_only || self.filter == PickerFilter::Recent {
            return Some(QuickHit::File(index));
        }
        self.quick.get(index).copied()
    }

    pub(crate) fn quick_file(&self, row: usize) -> Option<usize> {
        match self.quick_hit(row)? {
            QuickHit::File(i) => Some(i),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    File,
    Recent,
    Workspace,
    Setting,
    Command,
}

// 文件名同等匹配时才考虑其他来源和最近使用时间。稳定排序保留索引或历史顺序。
type Candidate = ((MatchKind, Source, u32, usize), QuickHit);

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

// 已打开的外部文件和最近文件使用与工作区文件相同的路径分段规则。
// 单词只搜索文件名，避免搜到它们共有的系统路径。
fn external_file_rank(
    q: &mut QuickQuery,
    name: &str,
    path: Option<&Path>,
    with_path: bool,
) -> Option<(MatchRank, usize)> {
    let normalized;
    let path = if with_path && let Some(path) = path {
        normalized = path.to_string_lossy().replace('\\', "/");
        normalized.as_str()
    } else {
        name
    };
    let path = if path.ends_with(name) { path } else { name };
    let rank = q.score_file(plinth_editor::IndexedFile { path, name }, false)?;
    Some((rank, path[..path.len() - name.len()].chars().count()))
}

impl App {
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
        let rows = if text.trim().is_empty() {
            self.quick_defaults()
        } else {
            self.quick_search(text.trim())
        };
        let picker = &mut self.overlays.picker;
        picker.hits = (0..rows.len()).collect();
        if rows.is_empty() && !text.trim().is_empty() {
            // 带文件名的跳转如果没找到文件，不能误跳当前文档。
            picker.goto = None;
        }
        picker.quick = rows;
    }

    fn quick_defaults(&mut self) -> Vec<QuickHit> {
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
                    rows.push(QuickHit::File(i));
                } else if !scoped
                    && let Some(i) = p
                        .locations
                        .iter()
                        .position(|r| matches!(r, Recent::File(f) if f == path))
                {
                    rows.push(QuickHit::Location(i));
                }
            }
        }
        if self.editor.root().is_none() {
            rows.extend(
                p.locations
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches!(r, Recent::File(f) if Some(f.as_path()) == active))
                    .map(|(i, _)| QuickHit::Location(i)),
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
                    .map(|(i, _)| QuickHit::Location(i)),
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
                .map(QuickHit::File),
        );
        let p = &mut self.overlays.picker;
        p.recent = recent;
        p.index.forget_query();
        rows
    }

    fn quick_search(&mut self, text: &str) -> Vec<QuickHit> {
        let mut query = QuickQuery::new(text);
        let mut ranked = Vec::new();
        let p = &self.overlays.picker;
        let goto = p.goto.is_some();
        let scoped = p.scope_folder.is_some() || p.title_only;
        if self.editor.root().is_some() {
            let recent: Vec<_> = if self.config.remember_recent_files == Some(false) {
                Vec::new()
            } else {
                self.recent_file_paths()
                    .filter_map(|path| p.index.position_of(path))
                    .collect()
            };
            let p = &mut self.overlays.picker;
            let hits = p.index.ranked_with_recent(
                &query,
                p.title_only,
                p.scope_folder.as_deref(),
                &recent,
            );
            for (rank, i) in hits {
                let recency = recent.iter().position(|&id| id == i).unwrap_or(usize::MAX);
                ranked.push((
                    (rank.kind, Source::File, rank.cost, recency),
                    QuickHit::File(i),
                ));
            }
        }
        let with_path = text.contains(['/', '\\']) || text.contains(char::is_whitespace);
        if !scoped {
            self.quick_navigation(text, &mut query, &mut ranked, goto, with_path);
        }

        // 普通回车先打开命中的文件。即使命令完全同名，也不能抢在文件名前缀或缩写前面。
        ranked.sort_by_key(|&(key, _)| (key.1 == Source::Command, key));
        let mut hits = Vec::new();
        let mut paths = Vec::new();
        let mut extensions = Vec::new();
        let mut settings = 0;
        let mut commands = 0;
        let mut workspaces = 0;
        for ((kind, source, _, _), hit) in ranked {
            let cap = match source {
                Source::Command => Some((&mut commands, 2)),
                Source::Setting => Some((&mut settings, 3)),
                Source::Workspace => Some((&mut workspaces, 3)),
                _ => None,
            };
            if let Some((count, limit)) = cap {
                if *count >= limit {
                    continue;
                }
                *count += 1;
            }
            match kind {
                MatchKind::Path => paths.push(hit),
                MatchKind::Extension => extensions.push(hit),
                _ => hits.push(hit),
            }
            if hits.len() == LIMIT {
                break;
            }
        }

        // 正文只按原词匹配。放在路径之前，避免目录里每个文件都盖过真实的正文命中。
        if !goto
            && self.product_search_shows_filters()
            && !self.overlays.picker.title_only
            && hits.len() < LIMIT
        {
            let files = hits
                .iter()
                .filter_map(|&hit| match hit {
                    QuickHit::File(i) => Some(i),
                    _ => None,
                })
                .collect();
            for (idx, snippet) in self.collect_body_search_matches(text, &files, LIMIT - hits.len())
            {
                self.overlays.picker.body_snippets.insert(idx, snippet);
                hits.push(QuickHit::File(idx));
            }
        }
        hits.extend(paths.into_iter().filter(|hit| {
            !matches!(hit, QuickHit::File(i) if self.overlays.picker.body_snippets.contains_key(i))
        }).take(LIMIT - hits.len()));
        if hits.is_empty() {
            hits.extend(extensions.into_iter().take(LIMIT));
        }
        self.overlays.picker.quick_marks = hits
            .iter()
            .map(|&hit| self.quick_highlight(&mut query, hit, with_path))
            .collect();
        hits
    }

    fn quick_highlight(&self, q: &mut QuickQuery, hit: QuickHit, with_path: bool) -> Vec<usize> {
        let p = &self.overlays.picker;
        let direct = |rank| (rank, 0);
        let matched = match hit {
            QuickHit::File(i) if p.body_snippets.contains_key(&i) => None,
            QuickHit::File(i) => p
                .index
                .file(i)
                .and_then(|file| q.score_file(file, p.title_only))
                .map(direct),
            QuickHit::Location(i) => p.locations.get(i).and_then(|entry| match entry {
                Recent::File(path) => {
                    external_file_rank(q, &plinth_editor::display_name(path), Some(path), with_path)
                }
                Recent::Folder(path) => q.score(&self.workspace_name(path)).map(direct),
            }),
            QuickHit::Open(id) => self
                .editor
                .document(id)
                .and_then(|doc| external_file_rank(q, &doc.name(), doc.path.as_deref(), with_path)),
            QuickHit::Command(action) => q.score(action.title()).map(direct),
            QuickHit::Setting(item) => q.score(item.label()).map(direct),
        };
        matched.map_or_else(Vec::new, |(_, offset)| {
            q.positions()
                .iter()
                .filter_map(|i| i.checked_sub(offset))
                .collect()
        })
    }

    fn quick_navigation(
        &self,
        text: &str,
        q: &mut QuickQuery,
        ranked: &mut Vec<Candidate>,
        goto: bool,
        with_path: bool,
    ) {
        let mut opened = HashSet::new();
        for doc in &self.editor.documents {
            if let Some(path) = doc.path.as_deref()
                && (self
                    .editor
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| ws.folder_of(path).is_some())
                    || !opened.insert(path))
            {
                continue;
            }
            if let Some((rank, _)) =
                external_file_rank(q, &doc.name(), doc.path.as_deref(), with_path)
            {
                ranked.push((
                    (rank.kind, Source::File, rank.cost, 0),
                    QuickHit::Open(doc.id),
                ));
            }
        }
        for (i, entry) in self.overlays.picker.locations.iter().enumerate() {
            let path = entry.path();
            let (source, rank) = match entry {
                Recent::Folder(_) if !goto => {
                    let name = self.workspace_name(path);
                    (
                        Source::Workspace,
                        q.score(&name)
                            .or_else(|| q.score(&plinth_editor::display_name(path))),
                    )
                }
                Recent::File(_) if !opened.contains(path) => (
                    Source::Recent,
                    external_file_rank(
                        q,
                        &plinth_editor::display_name(path),
                        Some(path),
                        with_path,
                    )
                    .map(|(r, _)| r),
                ),
                _ => continue,
            };
            if let Some(rank) = rank.or_else(|| {
                let path = path.to_string_lossy();
                (text.contains(['/', '\\'])
                    && path
                        .to_lowercase()
                        .replace('\\', "/")
                        .contains(&text.to_lowercase().replace('\\', "/")))
                .then_some(MatchRank {
                    kind: MatchKind::Path,
                    cost: 0,
                })
            }) {
                ranked.push(((rank.kind, source, rank.cost, i), QuickHit::Location(i)));
            }
        }
        if goto || text.contains(['/', '\\']) || text.chars().count() < 2 {
            return;
        }

        for setting in Setting::all(self.settings_modules()) {
            if setting.page().is_none()
                || setting.is_sync_form_input()
                || !setting.visible_in_status_mode(self.status_bar_mode())
            {
                continue;
            }
            if let Some(rank) = std::iter::once(setting.label())
                .chain(setting.search_aliases().iter().copied())
                .filter_map(|name| q.score(name))
                .min()
                && rank.kind != MatchKind::Fuzzy
            {
                ranked.push((
                    (rank.kind, Source::Setting, rank.cost, 0),
                    QuickHit::Setting(setting),
                ));
            }
        }
        for &action in palette() {
            if !searchable(action) || !self.action_available(action) {
                continue;
            }
            if let Some(rank) = [action.title(), action.english()]
                .into_iter()
                .filter_map(|s| q.score(s))
                .min()
                && rank.kind <= MatchKind::Words
            {
                ranked.push((
                    (rank.kind, Source::Command, rank.cost, 0),
                    QuickHit::Command(action),
                ));
            }
        }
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
