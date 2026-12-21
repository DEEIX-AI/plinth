//! 查询条件只解析一次。对所有候选打分，只为最终展示的行生成高亮。

use super::rank::{Candidate, Source};
use super::{App, QuickHit, QuickRow, Recent, Setting, searchable};
use super::{SearchField, SearchGroup, names};
use crate::app::input::palette::{action_rank, palette};
use plinth_editor::{MatchKind, MatchRank, QuickQuery};
use std::collections::HashSet;
use std::path::Path;

pub(super) struct Search {
    query: QuickQuery,
    names: Option<names::Names>,
    pub evidence: Vec<names::Evidence>,
    with_path: bool,
    path: Option<String>,
    include_actions: bool,
}

impl Search {
    pub fn new(text: &str) -> Self {
        let path = text.contains(['/', '\\']).then(|| normalized_path(text));
        Self {
            with_path: path.is_some() || text.contains(char::is_whitespace),
            include_actions: path.is_none() && text.chars().nth(1).is_some(),
            query: QuickQuery::new(text),
            names: names::Names::new(text),
            evidence: Vec::new(),
            path,
        }
    }

    pub fn candidates(&mut self, app: &mut App) -> Vec<Candidate> {
        let mut ranked = Vec::new();
        if app.editor.root().is_some() && app.overlays.picker.search_field != SearchField::Body {
            self.workspace_files(app, &mut ranked);
        }
        let p = &app.overlays.picker;
        if p.unrestricted() {
            self.other_locations(app, &mut ranked);
            if p.goto.is_none() && self.include_actions {
                self.actions(app, &mut ranked);
            }
        }
        ranked
    }

    pub(super) fn recent_indices(app: &App) -> Vec<usize> {
        let p = &app.overlays.picker;
        if p.filter == super::PickerFilter::Recent {
            return app
                .history
                .files
                .iter()
                .filter_map(|path| p.index.position_of(path))
                .collect();
        }
        if app.config.remember_recent_files == Some(false) {
            Vec::new()
        } else {
            app.recent_file_paths()
                .filter_map(|path| p.index.position_of(path))
                .collect()
        }
    }

    fn workspace_files(&mut self, app: &mut App, ranked: &mut Vec<Candidate>) {
        let recent = Self::recent_indices(app);
        let grouped = app.product_search_shows_filters();
        let p = &mut app.overlays.picker;
        let (mut hits, attachments) = p.index.ranked_partitions(
            &self.query,
            p.search_field == SearchField::Name,
            p.scope_folder.as_deref(),
            &recent,
            |file| grouped && SearchGroup::file(file.name) == SearchGroup::Attachments,
        );
        if p.search_type == Some(SearchGroup::Attachments) {
            hits.clear();
        }
        if p.search_type != Some(SearchGroup::Documents) {
            hits.extend(attachments);
        }
        ranked.extend(hits.into_iter().map(|(rank, i)| Candidate {
            hit: QuickHit::File(i),
            rank,
            source: Source::File,
            recency: recent.iter().position(|&id| id == i).unwrap_or(usize::MAX),
        }));
        if grouped
            && p.goto.is_none()
            && p.search_field == SearchField::All
            && p.effective_type() != Some(SearchGroup::Attachments)
            && !p.notebook_cache.dirty
            && p.notebook_cache.response.is_none()
            && let Some(index) = p.notebook_cache.index.as_ref()
            && let Some(names) = &mut self.names
        {
            let files: std::collections::HashMap<_, _> = ranked
                .iter()
                .enumerate()
                .filter_map(|(i, c)| Some((c.hit.file()?, i)))
                .collect();
            self.evidence.reserve(index.notes.len());
            for note in &index.notes {
                let evidence = names.score(&mut self.query, note);
                self.evidence.push(evidence);
                let (Some(rank), Some(label)) = (evidence.rank, evidence.label) else {
                    continue;
                };
                let Some(id) = p
                    .index
                    .position_of(&note.path)
                    .filter(|&id| p.accepts_file(id))
                else {
                    continue;
                };
                let candidate = Candidate {
                    hit: QuickHit::File(id),
                    rank,
                    source: Source::Metadata(label),
                    recency: recent.iter().position(|&i| i == id).unwrap_or(usize::MAX),
                };
                match files.get(&id) {
                    Some(&i) if rank < ranked[i].rank => ranked[i] = candidate,
                    Some(_) => {}
                    None => ranked.push(candidate),
                }
            }
        }
    }

    pub fn label(&mut self, text: &str) -> super::dialog::BodySnippet {
        let marks = self
            .names
            .as_mut()
            .map_or_else(Vec::new, |n| n.marks(&mut self.query, text));
        super::dialog::BodySnippet {
            text: text.to_owned(),
            marks,
        }
    }

    fn other_locations(&mut self, app: &App, ranked: &mut Vec<Candidate>) {
        let p = &app.overlays.picker;
        let mut opened = HashSet::new();
        for doc in &app.editor.documents {
            if let Some(path) = doc.path.as_deref()
                && (app
                    .editor
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| ws.folder_of(path).is_some())
                    || !opened.insert(path))
            {
                continue;
            }
            if let Some((rank, _)) = self.external_file(&doc.name(), doc.path.as_deref()) {
                ranked.push(Candidate {
                    hit: QuickHit::Open(doc.id),
                    rank,
                    source: Source::File,
                    recency: 0,
                });
            }
        }
        for (i, entry) in p.locations.iter().enumerate() {
            let path = entry.path();
            let (source, rank) = match entry {
                Recent::Folder(_) if p.goto.is_none() => (
                    Source::Workspace,
                    self.query
                        .score(&app.workspace_name(path))
                        .or_else(|| self.query.score(&plinth_editor::display_name(path))),
                ),
                Recent::File(_) if !opened.contains(path) => (
                    Source::Recent,
                    self.external_file(&plinth_editor::display_name(path), Some(path))
                        .map(|(rank, _)| rank),
                ),
                _ => continue,
            };
            if let Some(rank) = rank.or_else(|| self.location_path(path)) {
                ranked.push(Candidate {
                    hit: QuickHit::Location(i),
                    rank,
                    source,
                    recency: i,
                });
            }
        }
    }

    fn location_path(&self, path: &Path) -> Option<MatchRank> {
        let query = self.path.as_ref()?;
        normalized_path(&path.to_string_lossy())
            .contains(query)
            .then_some(MatchRank {
                kind: MatchKind::Path,
                cost: 0,
            })
    }

    fn actions(&mut self, app: &App, ranked: &mut Vec<Candidate>) {
        for setting in Setting::all(app.settings_modules()) {
            if setting.page().is_none()
                || setting.is_sync_form_input()
                || !setting.visible_in_status_mode(app.status_bar_mode())
            {
                continue;
            }
            if let Some(rank) = std::iter::once(setting.label())
                .chain(setting.search_aliases().iter().copied())
                .filter_map(|name| self.query.score(name))
                .min()
                && rank.kind != MatchKind::Fuzzy
            {
                ranked.push(Candidate {
                    hit: QuickHit::Setting(setting),
                    rank,
                    source: Source::Setting,
                    recency: 0,
                });
            }
        }
        for &action in palette() {
            if !searchable(action) || !app.action_available(action) {
                continue;
            }
            if let Some(rank) = action_rank(&mut self.query, action)
                && rank.kind <= MatchKind::Words
            {
                ranked.push(Candidate {
                    hit: QuickHit::Command(action),
                    rank,
                    source: Source::Command,
                    recency: 0,
                });
            }
        }
    }

    // 已打开的外部文件和最近文件使用与工作区文件相同的路径分段规则。
    // 单词只搜索文件名，避免搜到它们共有的系统路径。
    fn external_file(&mut self, name: &str, path: Option<&Path>) -> Option<(MatchRank, usize)> {
        let normalized;
        let path = if self.with_path
            && let Some(path) = path
        {
            normalized = path.to_string_lossy().replace('\\', "/");
            normalized.as_str()
        } else {
            name
        };
        let path = if path.ends_with(name) { path } else { name };
        let rank = self
            .query
            .score_file(plinth_editor::IndexedFile { path, name }, false)?;
        Some((rank, path[..path.len() - name.len()].chars().count()))
    }

    pub fn row(&mut self, app: &App, hit: QuickHit) -> QuickRow {
        let p = &app.overlays.picker;
        let direct = |rank| (rank, 0);
        let matched = match hit {
            QuickHit::File(i) => p
                .index
                .file(i)
                .and_then(|file| {
                    self.query
                        .score_file(file, p.search_field == SearchField::Name)
                })
                .map(direct),
            QuickHit::Location(i) => p.locations.get(i).and_then(|entry| match entry {
                Recent::File(path) => {
                    self.external_file(&plinth_editor::display_name(path), Some(path))
                }
                Recent::Folder(path) => self.query.score(&app.workspace_name(path)).map(direct),
            }),
            QuickHit::Open(id) => app
                .editor
                .document(id)
                .and_then(|doc| self.external_file(&doc.name(), doc.path.as_deref())),
            QuickHit::Command(action) => self.query.score(action.title()).map(direct),
            QuickHit::Setting(item) => self.query.score(item.label()).map(direct),
        };
        // 别名和英文名只用于召回，不能把它们的下标套到当前语言的标签上。
        let marks = matched.map_or_else(Vec::new, |(_, offset)| {
            self.query
                .positions()
                .iter()
                .filter_map(|i| i.checked_sub(offset))
                .collect()
        });
        QuickRow::label(hit, marks)
    }
}

fn normalized_path(text: &str) -> String {
    text.to_lowercase().replace('\\', "/")
}
