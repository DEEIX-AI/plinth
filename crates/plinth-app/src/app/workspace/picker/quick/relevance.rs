//! Per-term BM25 with a separate exact-phrase tier and a bounded proximity bonus.
use super::articles::ContentMatch;
use crate::app::workspace::note_search::{NoteIndex, Reader, SearchNote};
use plinth_editor::QuickQuery;

const MAX_TERMS: usize = 16;
const MAX_OCCURRENCES: u8 = 16;

/// Normalize before deduplicating: a bit in the name coverage mask must
/// refer to the same term in the body scorer and in the preview.
pub(super) fn normalize(text: &str) -> String {
    let lower = text.to_lowercase();
    match QuickQuery::fold_variants(&lower) {
        std::borrow::Cow::Borrowed(_) => lower,
        std::borrow::Cow::Owned(folded) => folded,
    }
}

/// Treat a long pasted sentence literally instead of running an unbounded number
/// of independent searches. Never drop words from the query.
pub(super) fn terms(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        if !words.contains(&word) {
            if words.len() == MAX_TERMS {
                return vec![text];
            }
            words.push(word);
        }
    }
    words
}

struct Term<'a> {
    text: &'a str,
    candidates: Vec<u64>,
    documents: usize,
}

impl Term<'_> {
    fn possible(&self, i: usize) -> bool {
        self.candidates[i / 64] & (1u64 << (i % 64)) != 0
    }
}

pub(super) struct Scorer<'a> {
    phrase: &'a str,
    prefer_word: bool,
    terms: Vec<Term<'a>>,
    positions: Vec<(usize, usize)>,
    documents: usize,
    chars: usize,
}

/// Store counts, not all occurrences, while collecting corpus statistics.
pub(super) struct Evidence {
    counts: [u8; MAX_TERMS],
    at: usize,
    proximity: u16,
    phrase: bool,
    infix: bool,
    pub(super) window: Option<super::Passage>,
}

impl<'a> Scorer<'a> {
    pub fn new(phrase: &'a str, index: &NoteIndex) -> Self {
        let terms = terms(phrase)
            .into_iter()
            .map(|text| Term {
                text,
                candidates: index.grams.candidates(text),
                documents: 0,
            })
            .collect();
        Self {
            phrase,
            prefer_word: phrase.len() >= 3 && phrase.bytes().all(|b| b.is_ascii_alphabetic()),
            terms,
            positions: Vec::new(),
            documents: 0,
            chars: 0,
        }
    }

    pub fn all_terms_possible(&self, i: usize) -> bool {
        self.terms.iter().all(|t| t.possible(i))
    }

    pub fn observe(
        &mut self,
        i: usize,
        note: &SearchNote,
        covered_names: u16,
        reader: &mut Reader<'_>,
        capture_window: bool,
    ) -> Option<Evidence> {
        if note.chars == 0 {
            return None;
        }
        self.documents += 1;
        self.chars += note.chars;
        // Estimate each word's document frequency across the entire scope,
        // even if another word rules out this document before the disk read.
        // Refine false positives below for documents that we actually read.
        let mut body_possible = false;
        let mut covered = true;
        for (word, term) in self.terms.iter_mut().enumerate() {
            if term.possible(i) {
                term.documents += 1;
                body_possible = true;
            } else if covered_names & (1 << word) == 0 {
                covered = false;
            }
        }
        if !body_possible || !covered {
            return None;
        }
        let loaded = if note.cold {
            Some(reader.expand(note)?)
        } else {
            None
        };
        let note = loaded.as_deref().unwrap_or(note);
        let body = plinth_editor::QuickQuery::fold_variants(&note.body);
        self.positions.clear();
        let mut counts = [0; MAX_TERMS];
        let mut complete = true;
        let mut matched = 0;
        let mut required = 0;
        let mut first_word = None;
        for (word, term) in self.terms.iter_mut().enumerate() {
            if term.possible(i) {
                for (at, _) in body.match_indices(term.text) {
                    if counts[word] < MAX_OCCURRENCES {
                        self.positions.push((at, word));
                        counts[word] += 1;
                    }
                    // Cap term frequency, but don't let frequent infixes hide
                    // a later word start used for ranking, snippets and jumps.
                    if self.prefer_word
                        && first_word.is_none()
                        && QuickQuery::starts_latin_word(&body[..at])
                    {
                        first_word = Some(at);
                    }
                    if counts[word] == MAX_OCCURRENCES
                        && (!self.prefer_word || first_word.is_some())
                    {
                        break;
                    }
                }
                if counts[word] == 0 {
                    term.documents -= 1;
                }
            }
            if counts[word] > 0 {
                matched += 1;
                required += usize::from(covered_names & (1 << word) == 0);
            } else if covered_names & (1 << word) == 0 {
                // Still count later terms for their individual document frequencies.
                complete = false;
            }
        }
        if !complete || matched == 0 {
            return None;
        }
        // "icon" in "Lexicon" remains a fallback. Use the actual word if
        // both occur in the same note, so the preview and jump agree.
        let mut infix = false;
        let phrase = if self.terms.len() == 1 && self.terms[0].text == self.phrase {
            let first = self.positions[0].0;
            if self.prefer_word {
                infix = first_word.is_none();
                Some(first_word.unwrap_or(first))
            } else {
                Some(first)
            }
        } else if matched == self.terms.len() {
            body.find(self.phrase)
        } else {
            None
        };
        let (at, proximity) = if let Some(at) = phrase {
            (at, 0)
        } else if self.terms.len() == 1 {
            return None;
        } else if matched < self.terms.len() {
            (self.positions.iter().min()?.0, 0)
        } else {
            closest_window(&mut self.positions, matched, &body)
        };
        // Score the full query, but anchor a split match at the words that
        // only the passage can explain. A matching H1 may be many pages away.
        let at = if phrase.is_none() && required > 0 && required < matched {
            self.positions
                .retain(|&(_, i)| covered_names & (1 << i) == 0);
            closest_window(&mut self.positions, required, &body).0
        } else {
            at
        };
        // The index and the jump anchor use UTF-8 offsets in the unmodified
        // lowercase text. Only convert the winning offset, only for variants.
        let at = if let std::borrow::Cow::Owned(_) = body {
            note.body.char_indices().nth(body[..at].chars().count())?.0
        } else {
            at
        };
        Some(Evidence {
            counts,
            at,
            proximity,
            phrase: phrase.is_some(),
            infix,
            window: loaded
                .filter(|_| capture_window)
                .map(|note| note.window(at)),
        })
    }

    pub fn finish(&self) -> impl FnMut(&SearchNote, &Evidence) -> ContentMatch + use<'a> {
        let phrase = self.phrase;
        let prefer_word = self.prefer_word;
        let average = self.chars as f32 / self.documents.max(1) as f32;
        let weights: Vec<_> = self
            .terms
            .iter()
            .map(|t| ((self.documents as f32 + 1.0) / (t.documents as f32 + 0.5)).ln())
            .collect();
        let total = weights.iter().sum::<f32>();
        let mut title_key = String::new();
        move |note, hit| {
            let norm = 1.2 * (0.25 + 0.75 * note.chars as f32 / average.max(1.0));
            let bm25 = weights
                .iter()
                .zip(hit.counts)
                .map(|(idf, count)| {
                    let tf = f32::from(count);
                    idf * tf * 2.2 / (tf + norm)
                })
                .sum::<f32>();
            // Normalise by the theoretical maximum to keep tiers comparable
            // across corpora, while retaining the relative weight of rare terms.
            let relevance = bm25 / (2.2 * total).max(f32::EPSILON);
            title_key.clear();
            if note.heading.contains('Σ') {
                // Preserve the context-sensitive final sigma.
                title_key = note.heading.to_lowercase();
            } else {
                title_key.extend(note.heading.chars().flat_map(char::to_lowercase));
            }
            let title = plinth_editor::QuickQuery::fold_variants(&title_key);
            let heading = !hit.infix
                && title
                    .match_indices(phrase)
                    .any(|(at, _)| !prefer_word || QuickQuery::starts_latin_word(&title[..at]));
            let score = if hit.infix {
                (200.0 * relevance).round() as u16
            } else if heading {
                // The fraction of a heading covered by the query is
                // independent of document length (BM25 already accounts for it).
                let base = if title == phrase {
                    1180
                } else {
                    1050 + (100 * phrase.chars().count() / title.chars().count().max(1)) as u16
                };
                base + (100.0 * relevance).round() as u16
            } else if hit.phrase {
                500 + (200.0 * relevance).round() as u16
            } else {
                280 + hit.proximity + (125.0 * relevance).round() as u16
            };
            ContentMatch {
                infix: hit.infix,
                score,
                at: hit.at,
                heading,
            }
        }
    }
}

/// Find the shortest passage covering all words, independent of query order.
/// The preview and the jump use its start rather than a stray first occurrence.
fn closest_window(positions: &mut [(usize, usize)], words: usize, body: &str) -> (usize, u16) {
    positions.sort_unstable();
    let mut counts = [0usize; MAX_TERMS];
    let (mut left, mut distinct) = (0, 0);
    let mut best = (usize::MAX, 0);
    for &(end, term) in positions.iter() {
        distinct += usize::from(counts[term] == 0);
        counts[term] += 1;
        while distinct == words {
            let (start, outgoing) = positions[left];
            best = best.min((end - start, start));
            counts[outgoing] -= 1;
            distinct -= usize::from(counts[outgoing] == 0);
            left += 1;
        }
    }
    let (width, start) = best;
    let passage = &body[start..start + width];
    let distance = passage.chars().take(90).count() as u16;
    let proximity = if passage.contains('\n') {
        0
    } else {
        90 - distance
    };
    (start, proximity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_later_occurrence_sets_the_preview_anchor() {
        let text = "alpha is here.\n\nbeta and alpha";
        let mut hits = [
            (0, 0),
            (text.rfind("alpha").unwrap(), 0),
            (text.find("beta").unwrap(), 1),
        ];
        let (at, bonus) = closest_window(&mut hits, 2, text);
        assert_eq!(&text[at..], "beta and alpha");
        assert!(bonus > 0);
    }
}
