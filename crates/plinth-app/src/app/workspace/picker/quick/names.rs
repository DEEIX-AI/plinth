//! Name evidence is aligned with one immutable note snapshot. Keep the
//! per-word coverage even for notes outside the displayed name results.
use super::{SearchNote, relevance};
use plinth_editor::{MatchKind, MatchRank, QuickQuery};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Label {
    Heading,
    Alias(u8),
}

impl Label {
    pub fn text(self, note: &SearchNote) -> &str {
        match self {
            Self::Heading => &note.heading,
            Self::Alias(i) => note.aliases.lines().nth(usize::from(i)).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Evidence {
    pub rank: Option<MatchRank>,
    pub label: Option<Label>,
    pub covered: u16,
}

impl Evidence {
    pub fn best(self, file: Option<MatchRank>) -> (Option<MatchRank>, Option<Label>) {
        match (file, self.rank) {
            (Some(a), Some(b)) if a <= b => (file, None),
            (Some(_), None) => (file, None),
            _ => (self.rank, self.label),
        }
    }
}

pub(super) struct Names {
    query: QuickQuery,
    words: Vec<QuickQuery>,
}

impl Names {
    pub fn fork(&self) -> Self {
        Self {
            query: self.query.fork(),
            words: self.words.iter().map(QuickQuery::fork).collect(),
        }
    }

    pub fn new(text: &str, query: QuickQuery) -> Self {
        let lower = relevance::normalize(text);
        let terms = relevance::terms(&lower);
        let words = if terms.len() > 1 {
            terms.into_iter().map(QuickQuery::new).collect()
        } else {
            Vec::new()
        };
        Self { query, words }
    }

    pub fn score(&mut self, note: &SearchNote) -> Evidence {
        let label_match = |q: &mut QuickQuery| {
            let heading = (q.may_match(note.heading_letters)
                && !note.heading.is_empty()
                && note.heading != note.title)
                .then(|| q.score(&note.heading))
                .flatten()
                .map(|r| (r, Label::Heading));
            if note.aliases.is_empty() || !q.may_match(note.alias_letters) {
                return heading;
            }
            heading
                .into_iter()
                .chain(note.aliases.lines().enumerate().filter_map(|(i, alias)| {
                    if alias == note.title {
                        return None;
                    }
                    Some((q.score(alias)?, Label::Alias(i.try_into().ok()?)))
                }))
                .min()
        };
        let mut result = Evidence::default();
        let mut combined = MatchRank {
            kind: MatchKind::Words,
            cost: 0,
        };
        for (i, word) in self.words.iter_mut().enumerate() {
            let best = word
                .may_match(note.title_letters)
                .then(|| word.score(&note.title))
                .flatten()
                .map(|r| (r, None))
                .into_iter()
                .chain(label_match(word).map(|(r, l)| (r, Some(l))))
                .min();
            if let Some((rank, label)) = best {
                result.covered |= 1 << i;
                result.label = result.label.or(label);
                combined.include(rank);
            }
        }
        // Avoid running the full multiword query on every field when a term
        // is already missing. Preserve partial coverage for body verification.
        if !self.words.is_empty() {
            if result.covered.count_ones() as usize != self.words.len() {
                return result;
            }
            result.rank = result.label.map(|_| combined);
        }
        if let Some((rank, label)) = label_match(&mut self.query) {
            return Evidence {
                rank: Some(rank),
                label: Some(label),
                covered: u16::MAX,
            };
        }
        result
    }

    pub fn marks(&mut self, text: &str) -> Vec<usize> {
        let query = &mut self.query;
        if query.score(text).is_some() {
            return query.positions().to_vec();
        }
        let mut marks = Vec::new();
        for word in &mut self.words {
            if word.score(text).is_some() {
                marks.extend_from_slice(word.positions());
            }
        }
        marks.sort_unstable();
        marks.dedup();
        marks
    }
}
