//! Writing workspaces combine independent file and note indexes before imposing
//! display limits. Section headers are not selectable results.
use super::articles::{self, ContentMatch};
use super::rank::Candidate;
use super::*;
use crate::app::workspace::note_search::SearchNote;
use plinth_editor::{MatchKind, MatchRank};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;

impl SearchGroup {
    pub(super) fn file(name: &str) -> Self {
        let path = Path::new(name);
        if plinth_preview::markdown::is_markdown(path)
            || path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ["txt", "text", "mdx", "org", "rst", "asciidoc", "rtf"]
                        .iter()
                        .any(|s| ext.eq_ignore_ascii_case(s))
                })
        {
            Self::Documents
        } else {
            Self::Attachments
        }
    }
}

impl Picker {
    pub(crate) fn effective_type(&self) -> Option<SearchGroup> {
        if self.search_field == SearchField::Body {
            Some(SearchGroup::Documents)
        } else {
            self.search_type
        }
    }

    pub(super) fn accepts_file(&self, i: usize) -> bool {
        self.index.file(i).is_some_and(|f| {
            self.file_in_picker_scope(f.path)
                && self
                    .effective_type()
                    .is_none_or(|kind| kind == SearchGroup::file(f.name))
        })
    }
}

struct Item<'a> {
    hit: QuickHit,
    name: Option<MatchRank>,
    recent: usize,
    note: Option<&'a SearchNote>,
    content: Option<ContentMatch>,
}

impl Item<'_> {
    fn from_file(c: Candidate) -> Self {
        Self {
            hit: c.hit,
            name: Some(c.rank),
            recent: c.recency,
            note: None,
            content: None,
        }
    }

    fn name_hit(&self) -> bool {
        self.name.is_some_and(|r| r.kind < MatchKind::Path)
    }

    // A second independent match in the article can beat a short prefix.
    // A directory match alone never outranks a visible passage.
    fn order(&self) -> (Reverse<u8>, u32, usize, usize, Option<usize>) {
        use MatchKind::*;
        let name = self.name.map_or(0, |r| match r.kind {
            Exact => 125,
            Prefix => 80,
            Contains => 69,
            Pinyin => 65,
            Words => 62,
            Fuzzy => 48,
            Typo => 43,
            Path => 10,
            Extension => 1,
        });
        let content = self.content.map_or(0, |m| m.score);
        let score = name.max(content)
            + if self.name_hit() && content > 0 {
                18
            } else {
                0
            };
        (
            Reverse(score),
            self.name.map_or(0, |r| r.cost),
            self.content.map_or(usize::MAX, |m| m.at),
            self.recent,
            self.hit.file(),
        )
    }
}

fn merge_notes<'a>(p: &'a Picker, docs: &mut Vec<Item<'a>>, phrase: &str, words: &[&str]) {
    let Some(index) = p.notebook_cache.index.as_deref() else {
        return;
    };
    if p.search_field == SearchField::Name {
        for item in docs {
            item.note = item
                .hit
                .file()
                .and_then(|i| index.note(&p.index.absolute(i)?));
        }
        return;
    }
    let names: HashMap<_, _> = docs
        .iter()
        .enumerate()
        .filter_map(|(i, d)| Some((p.index.absolute(d.hit.file()?)?, i)))
        .collect();
    let mut frequency = 0;
    for note in &index.notes {
        let content = articles::find(note, p.search_field, phrase, words);
        frequency += usize::from(content.is_some_and(|hit| hit.frequency > 0));
        if let Some(&i) = names.get(&note.path) {
            docs[i].content = content;
            docs[i].note = Some(note);
        } else if content.is_some()
            && let Some(i) = p.index.position_of(&note.path)
            && p.accepts_file(i)
        {
            docs.push(Item {
                hit: QuickHit::File(i),
                name: None,
                recent: usize::MAX,
                note: Some(note),
                content,
            });
        }
    }
    articles::rank_phrases(
        docs.iter_mut()
            .filter_map(|item| Some((item.note?.chars, item.content.as_mut()?))),
        index.text_count,
        index.total_chars,
        frequency,
    );
}

impl App {
    pub(super) fn grouped_search(
        &mut self,
        text: &str,
        search: &mut Search,
        candidates: Vec<Candidate>,
    ) -> Vec<QuickRow> {
        use SearchGroup::*;
        let p = &self.overlays.picker;
        let mut docs = Vec::new();
        let mut attachments = Vec::new();
        let mut others = Vec::new();
        for candidate in candidates {
            let group = match candidate.hit {
                QuickHit::File(i) => p.index.file(i).map(|file| SearchGroup::file(file.name)),
                QuickHit::Open(id) => self
                    .editor
                    .document(id)
                    .map(|d| SearchGroup::file(&d.name())),
                QuickHit::Location(i) => match p.locations.get(i) {
                    Some(Recent::File(path)) => {
                        Some(SearchGroup::file(&plinth_editor::display_name(path)))
                    }
                    _ => None,
                },
                _ => None,
            };
            match group {
                Some(Documents) => docs.push(Item::from_file(candidate)),
                Some(Attachments) => attachments.push(Item::from_file(candidate)),
                _ => others.push(candidate),
            }
        }
        let lower = text.to_lowercase();
        let words: Vec<_> = lower.split_whitespace().collect();
        if p.effective_type() != Some(Attachments) {
            merge_notes(p, &mut docs, &lower, &words);
            if p.filter == PickerFilter::Recent {
                let recent: HashSet<_> = self
                    .history
                    .files
                    .iter()
                    .filter_map(|path| p.index.position_of(path))
                    .collect();
                docs.retain(|d| d.hit.file().is_some_and(|i| recent.contains(&i)));
            }
        }
        let other = RankedHits::select(others);
        let other: Vec<_> = other.primary.into_iter().chain(other.paths).collect();
        if docs
            .iter()
            .chain(&attachments)
            .any(|d| d.name.is_none_or(|r| r.kind != MatchKind::Extension))
            || !other.is_empty()
        {
            docs.retain(|d| {
                d.content.is_some() || d.name.is_none_or(|r| r.kind != MatchKind::Extension)
            });
            attachments.retain(|d| d.name.is_none_or(|r| r.kind != MatchKind::Extension));
        }
        let explicit = text.contains(['/', '\\'])
            || text
                .rsplit_once('.')
                .is_some_and(|(_, ext)| !ext.is_empty());
        let assets_first = explicit
            && attachments.iter().any(|item| {
                item.hit
                    .file()
                    .and_then(|i| p.index.file(i))
                    .is_some_and(|f| f.name.to_lowercase().ends_with(&lower))
            });
        let mixed = !docs.is_empty() && !attachments.is_empty();
        let mut sections = Vec::new();
        let mut rows = Vec::new();
        let mut groups = [(Documents, docs), (Attachments, attachments)];
        if assets_first {
            groups.swap(0, 1);
        }
        for (group, mut items) in groups {
            if items.is_empty() {
                continue;
            }
            let count = items.len();
            let limit = if mixed && !explicit {
                if group == Documents { 3 } else { 2 }
            } else if p.effective_type().is_some() {
                plinth_editor::PICKER_MAX_RESULTS
            } else {
                LIMIT
            };
            if group == Attachments && !explicit && p.effective_type().is_none() {
                items.sort_by_key(Item::order);
                let mut seen = HashSet::new();
                items.retain(|item| {
                    let Some(file) = item.hit.file().and_then(|i| p.index.file(i)) else {
                        return true;
                    };
                    let Some((dir, _)) = file.path.rsplit_once('/') else {
                        return true;
                    };
                    !dir.ends_with(".asset") || seen.insert(dir)
                });
            } else {
                if items.len() > limit {
                    items.select_nth_unstable_by_key(limit, Item::order);
                    items.truncate(limit);
                }
                items.sort_by_key(Item::order);
            }
            let more = count > items.len().min(limit) && p.effective_type().is_none();
            sections.push(SearchSection {
                row: rows.len(),
                group,
                more,
            });
            for item in items.into_iter().take(limit) {
                let mut row = if item.name.is_some() {
                    search.row(self, item.hit)
                } else {
                    QuickRow::plain(item.hit)
                };
                if let Some(note) = item.note
                    && (item.name_hit() || item.content.is_some())
                {
                    let highlights = if p.search_field == SearchField::Name {
                        &[][..]
                    } else {
                        &words[..]
                    };
                    row.preview =
                        articles::preview(note, item.content, highlights, item.name_hit());
                }
                rows.push(row);
            }
        }
        if !other.is_empty() {
            sections.push(SearchSection {
                row: rows.len(),
                group: Other,
                more: false,
            });
            rows.extend(other.into_iter().map(|h| search.row(self, h)));
        }
        self.overlays.picker.sections = sections;
        rows
    }
}
