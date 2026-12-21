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
    words: Vec<QuickQuery>,
}

impl Names {
    pub fn new(text: &str) -> Option<Self> {
        if text.contains(['/', '\\'])
            || text.rsplit_once('.').is_some_and(|(stem, ext)| {
                !stem.is_empty() && !ext.is_empty() && ext.chars().all(char::is_alphanumeric)
            })
        {
            return None;
        }
        let lower = text.to_lowercase();
        let terms = relevance::terms(&lower);
        let words = if terms.len() > 1 {
            terms.into_iter().map(QuickQuery::new).collect()
        } else {
            Vec::new()
        };
        Some(Self { words })
    }

    pub fn score(&mut self, query: &mut QuickQuery, note: &SearchNote) -> Evidence {
        let fields = || {
            std::iter::once((Label::Heading, note.heading.as_str()))
                .chain(
                    note.aliases
                        .lines()
                        .enumerate()
                        .filter_map(|(i, s)| Some((Label::Alias(i.try_into().ok()?), s))),
                )
                .filter(|(_, s)| !s.is_empty() && *s != note.title)
        };
        let mut result = Evidence::default();
        let mut combined = MatchRank {
            kind: MatchKind::Words,
            cost: 0,
        };
        for (i, word) in self.words.iter_mut().enumerate() {
            let best = word
                .score(&note.title)
                .map(|rank| (rank, None))
                .into_iter()
                .chain(fields().filter_map(|(label, text)| Some((word.score(text)?, Some(label)))))
                .min();
            if let Some((rank, label)) = best {
                result.covered |= 1 << i;
                result.label = result.label.or(label);
                combined.kind = combined.kind.max(rank.kind);
                combined.cost += rank.cost;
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
        if let Some((rank, label)) = fields()
            .filter_map(|(label, text)| Some((query.score(text)?, label)))
            .min()
        {
            return Evidence {
                rank: Some(rank),
                label: Some(label),
                covered: u16::MAX,
            };
        }
        result
    }

    pub fn marks(&mut self, query: &mut QuickQuery, text: &str) -> Vec<usize> {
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
