//! Writing workspaces combine independent file and note indexes before imposing
//! display limits. Section headers are not selectable results.
use super::articles::{self, ContentMatch};
use super::rank::Candidate;
use super::*;
use plinth_editor::{MatchKind, MatchRank};
use std::cmp::Reverse;
use std::path::Path;

pub(super) fn explicit_file(text: &str) -> bool {
    text.contains(['/', '\\'])
        || text
            .rsplit_once('.')
            .is_some_and(|(_, ext)| !ext.is_empty())
}

const MIXED_DOCUMENTS: usize = 4;

pub(super) struct LimitContext {
    pub(super) explicit: bool,
    pub(super) mixed: bool,
    pub(super) exact_action: bool,
    pub(super) filtered: bool,
}

impl SearchGroup {
    pub(super) fn limit(self, ctx: LimitContext) -> usize {
        let LimitContext {
            explicit,
            mixed,
            exact_action,
            filtered,
        } = ctx;
        // An exact action or workspace reserves a slot on the first screen.
        match self {
            Self::Documents if mixed && !explicit => {
                if exact_action {
                    2
                } else {
                    MIXED_DOCUMENTS
                }
            }
            Self::Attachments if mixed && !explicit => {
                if exact_action {
                    1
                } else {
                    2
                }
            }
            _ if exact_action && !explicit => 3,
            _ if filtered => plinth_editor::PICKER_MAX_RESULTS,
            _ => LIMIT,
        }
    }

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
            Self::file_in_picker_scope(f.path, self.scope_folder())
                && self
                    .effective_type()
                    .is_none_or(|kind| kind == SearchGroup::file(f.name))
                && self.file_matches_modified(i)
        })
    }

    pub(super) fn file_matches_modified(&self, i: usize) -> bool {
        let Some(filter) = self.modified_filter else {
            return true;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cutoff = now.saturating_sub(filter.seconds());
        let mut cache = self.mtime_cache.borrow_mut();
        let mtime = *cache.entry(i).or_insert_with(|| {
            let abs = self.index.absolute(i)?;
            plinth_backend::fs::metadata(&abs)
                .ok()
                .and_then(|m| m.modified)
                .and_then(|stamp| u64::try_from(stamp.secs).ok())
        });
        mtime.is_some_and(|secs| secs >= cutoff)
    }
}

#[derive(Clone)]
pub(super) struct Item {
    pub(super) hit: QuickHit,
    name: Option<MatchRank>,
    label: Option<names::Label>,
    recent: usize,
    content: Option<ContentMatch>,
    window: Option<Passage>,
}

impl Item {
    fn from_file(c: Candidate) -> Self {
        Self {
            hit: c.hit,
            name: Some(c.rank),
            label: if let rank::Source::Metadata(label) = c.source {
                Some(label)
            } else {
                None
            },
            recent: c.recency,
            content: None,
            window: None,
        }
    }

    pub(super) fn article(
        file: usize,
        name: (Option<MatchRank>, Option<names::Label>),
        recent: usize,
        content: ContentMatch,
        window: Option<Passage>,
    ) -> Self {
        Self {
            hit: QuickHit::File(file),
            name: name.0,
            label: name.1,
            recent,
            content: Some(content),
            window,
        }
    }

    pub(super) fn fill_window(
        &mut self,
        files: &plinth_editor::FileIndex,
        notes: &crate::app::workspace::note_search::NoteIndex,
        reader: &mut crate::app::workspace::note_search::Reader<'_>,
    ) -> bool {
        if self.window.is_some() {
            return true;
        }
        let Some(path) = self.hit.file().and_then(|id| files.absolute(id)) else {
            return false;
        };
        let Some(note) = notes.note(&path) else {
            return false;
        };
        if !note.cold {
            return true;
        }
        let Some(hit) = self.content else {
            return false;
        };
        let Some(loaded) = reader.expand(note) else {
            return false;
        };
        if !loaded.body.is_char_boundary(hit.at) {
            return false;
        }
        self.window = Some(loaded.window(hit.at));
        true
    }

    pub(super) fn keep_best(items: &mut Vec<Self>, limit: usize, pin: Option<QuickHit>) {
        if items.len() > limit {
            items.select_nth_unstable_by_key(limit, |item| (Some(item.hit) != pin, item.order()));
            items.truncate(limit);
        }
    }

    fn name_hit(&self) -> bool {
        self.name.is_some_and(|r| r.kind < MatchKind::Path)
    }

    // A second independent match in the article can beat a short prefix.
    // A directory match alone never outranks a visible passage.
    fn order(&self) -> (Reverse<u16>, (usize, u32), usize, Option<usize>) {
        use MatchKind::*;
        let name = self.name.map_or(0, |r| match r.kind {
            Exact if self.label.is_some() => 1400,
            Exact => 2000,
            Prefix => 800,
            WordPrefix => 746,
            Contains => 745,
            Pinyin => 710,
            Words => 680,
            Fuzzy => 450,
            Typo => 400,
            Path => 10,
            Extension => 1,
        });
        let content = self.content.map_or(0, |m| m.score);
        // Count a heading once whether it came from the filename, H1, or
        // both. Award a second match only for an independent passage.
        let score = name.max(content)
            + if self.name_hit() && self.content.is_some_and(|m| !m.infix && !m.heading) {
                name.min(content) / 2
            } else {
                0
            };
        (
            Reverse(score),
            self.name
                .map_or((self.recent, 0), |r| r.tie_break(self.recent)),
            self.content.map_or(usize::MAX, |m| m.at),
            self.hit.file(),
        )
    }
}

impl App {
    pub(super) fn grouped_search(
        &mut self,
        text: &str,
        search: &mut Search,
        candidates: &[Candidate],
        mut docs: Vec<Item>,
    ) -> Vec<QuickRow> {
        use SearchGroup::*;
        let p = &self.overlays.picker;
        let merged: HashSet<_> = docs.iter().filter_map(|item| item.hit.file()).collect();
        let mut attachments = Vec::new();
        let mut others = Vec::new();
        for &candidate in candidates {
            if candidate.hit.file().is_some_and(|i| merged.contains(&i)) {
                continue;
            }
            let group = match candidate.hit {
                QuickHit::File(i) => p.index.file(i).map(|file| SearchGroup::file(file.name)),
                QuickHit::Open(id) => self
                    .editor
                    .document(id)
                    .map(|d| SearchGroup::file(&d.name())),
                QuickHit::Location(i) => match p.locations.get(i) {
                    Some(crate::app::Recent::File(path)) => {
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
        let lower = relevance::normalize(text);
        let words = relevance::terms(&lower);
        let exact: Vec<_> = others
            .iter()
            .filter(|c| c.rank.kind == MatchKind::Exact)
            .map(|c| c.hit)
            .collect();
        let other = RankedHits::select(others);
        let mut other: Vec<_> = other.primary.into_iter().chain(other.paths).collect();
        other.sort_by_key(|hit| !exact.contains(hit));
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
        let explicit = explicit_file(text);
        // The file matcher already checks every supplied directory component
        // and the extension. A partial suffix like "myicon.svg" is not exact.
        let exact_file = |item: &Item| {
            item.label.is_none() && item.name.is_some_and(|r| r.kind == MatchKind::Exact)
        };
        let assets_first =
            explicit && attachments.iter().any(exact_file) && !docs.iter().any(exact_file);
        let mixed = !docs.is_empty() && !attachments.is_empty();
        // Five results share the compact panel. Give an unused document
        // slot to a second attachment, preserving room for exact actions.
        let full_documents = docs.len() >= MIXED_DOCUMENTS;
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
            let limit = if group == Attachments && !explicit && full_documents {
                1
            } else {
                group.limit(LimitContext {
                    explicit,
                    mixed,
                    exact_action: !exact.is_empty(),
                    filtered: p.effective_type().is_some(),
                })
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
                Item::keep_best(&mut items, limit, p.quick_pin);
                items.sort_by_key(Item::order);
            }
            // The first batch can shift a selected document below the short
            // mixed-section limit. Keep its slot until the user edits the query.
            if let Some(pin) = p.quick_pin
                && let Some(i) = items.iter().position(|item| item.hit == pin)
                && i >= limit
            {
                items.swap(i, limit - 1);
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
                if group == Documents
                    && (item.name_hit() || item.content.is_some())
                    && let Some(index) = p.notebook_cache.quick_index()
                    && let Some(path) = item.hit.file().and_then(|i| p.index.absolute(i))
                    && let Some(note) = index.note(&path)
                {
                    let highlights = if p.search_field == SearchField::Name {
                        &[][..]
                    } else {
                        &words[..]
                    };
                    let name_hit = item.name_hit();
                    let mut content = item.content;
                    if let Some((start, window)) = item.window
                        && let Some(m) = &mut content
                    {
                        m.at -= start;
                        row.window = Some((start, window));
                    }
                    let label = item.label.map(|label| search.label(label.text(note)));
                    row.preview = articles::preview(
                        row.window.as_ref().map_or(note, |(_, body)| body.as_ref()),
                        content,
                        highlights,
                        name_hit,
                        label,
                    );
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
