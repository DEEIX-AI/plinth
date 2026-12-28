//! One immutable, offline US dictionary per process. Only scan workers initialize it.
use plinth_richtext::spell;
pub(super) use spellbook::Dictionary;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

const AFFIX: &str = include_str!("../../../../assets/en_US/en_US.aff");
const WORDS: &str = include_str!("../../../../assets/en_US/en_US.dic");
static ENGLISH: OnceLock<Dictionary> = OnceLock::new();

fn load(aff: &str, words: &str) -> Option<Dictionary> {
    if aff.is_empty() || words.lines().nth(1).is_none() {
        return None;
    }
    Dictionary::new(aff, words).ok()
}

fn dictionary() -> Option<&'static Dictionary> {
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(d) = ENGLISH.get() {
        return Some(d);
    }
    let _guard = INIT.lock().ok()?;
    if ENGLISH.get().is_none() {
        ENGLISH.set(load(AFFIX, WORDS)?).ok()?;
    }
    ENGLISH.get()
}

#[derive(Default)]
pub(super) struct Cache {
    generation: Option<u64>,
    custom: HashSet<String>,
    known: HashMap<String, bool>,
}

impl Cache {
    pub(super) fn prepare(
        &mut self,
        generation: u64,
        custom: Vec<String>,
    ) -> Option<&'static Dictionary> {
        if self.generation != Some(generation) {
            self.known.clear();
            self.custom = custom
                .iter()
                .map(|w| w.replace('’', "'").to_ascii_lowercase())
                .collect();
            self.generation = Some(generation);
        }
        dictionary()
    }
    pub(super) fn accepts(&mut self, d: &Dictionary, word: &str) -> bool {
        if let Some(&ok) = self.known.get(word) {
            return ok;
        }
        let normalized = word.replace('’', "'");
        let ok = self.custom.contains(&normalized.to_ascii_lowercase())
            || spell::is_whitelisted_word(&normalized, &[])
            || d.check(&normalized);
        if self.known.len() >= 8192 {
            self.known.clear();
        }
        self.known.insert(word.to_owned(), ok);
        ok
    }
}

/// Called on an explicit menu request for an already checked word.
pub(in crate::app) fn suggestions(word: &str) -> Vec<String> {
    let Some(d) = ENGLISH.get() else {
        return vec![];
    };
    if !(2..=32).contains(&word.len()) {
        return vec![];
    }
    let mut raw = Vec::new();
    d.suggester()
        .with_ngram_suggestions(false)
        .suggest(&word.replace('’', "'"), &mut raw);
    let mut out = Vec::new();
    for mut s in raw {
        if word.contains('’') {
            s = s.replace('\'', "’")
        }
        if !s.eq_ignore_ascii_case(word)
            && !out
                .iter()
                .any(|prev: &String| prev.eq_ignore_ascii_case(&s))
        {
            out.push(s);
            if out.len() == 5 {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    #[test]
    fn pinned_dictionary() {
        let sums = include_str!("../../../../assets/en_US/SHA256SUMS");
        for (text, line) in [AFFIX, WORDS].into_iter().zip(sums.lines()) {
            assert_eq!(
                format!("{:x}", Sha256::digest(text)),
                line.split_whitespace().next().unwrap()
            );
        }
        assert_eq!(sums.lines().count(), 2);
        assert!(load("", "").is_none());
        let d = dictionary().unwrap();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| assert!(std::ptr::eq(dictionary().unwrap(), d)));
            }
        });
    }
    #[test]
    fn spelling_552() {
        let mut c = Cache::default();
        let d = c.prepare(1, vec!["Quxxy".into()]).unwrap();
        for (s, expected) in [
            (
                "There is a chance of rain tomorrow morning. Please check the speling.",
                vec!["speling"],
            ),
            ("I’m sure we won’t go. We've checked.", vec![]),
            ("goed maked writed", vec!["goed", "maked", "writed"]),
            (
                "中文🙂 speling. image.png getUserName user_config.json",
                vec!["speling"],
            ),
            ("Plinth quxxy", vec![]),
        ] {
            let issues: Vec<_> = spell::extract_prose_words(s)
                .into_iter()
                .filter(|(_, w)| !c.accepts(d, w))
                .map(|(r, w)| {
                    assert_eq!(&s[r], w);
                    w
                })
                .collect();
            assert_eq!(issues, expected);
        }
        c.prepare(2, vec![]).unwrap();
        assert!(!c.accepts(d, "quxxy"));
        assert!(suggestions("Speling").contains(&"Spelling".to_string()));
        for w in ["colour", "favourite", "London", "london"] {
            eprintln!("{w} {}", d.check(w));
        }
    }
    #[test]
    fn acceptance() {
        let mut c = Cache::default();
        let d = c.prepare(1, vec![]).unwrap();
        let (mut correct, mut false_positive, mut found, mut hit) = (0, 0, 0, 0);
        let mut times = Vec::new();
        for row in include_str!("../../../../testdata/spell/acceptance.tsv").lines() {
            let mut fields = row.split('\t');
            let target = fields.next().unwrap();
            let wrong = fields.next().unwrap();
            let text = fields.next().unwrap();
            let end = text.len() - 1;
            let range = end - wrong.len()..end;
            assert_eq!(&text[range.clone()], wrong);
            for (r, w) in spell::extract_prose_words(text) {
                if r == range {
                    if !c.accepts(d, w) {
                        found += 1;
                        let start = std::time::Instant::now();
                        let options = suggestions(w);
                        times.push(start.elapsed().as_micros());
                        if options.iter().any(|s| s == target) {
                            hit += 1
                        } else {
                            eprintln!("candidate miss {wrong} {options:?}");
                        }
                    } else {
                        eprintln!("miss {wrong}");
                    }
                } else {
                    correct += 1;
                    if !c.accepts(d, w) {
                        false_positive += 1;
                        eprintln!("false positive {w}");
                    }
                }
            }
        }
        eprintln!(
            "correct={correct} false_positive={false_positive} found={found}/100 hit={hit}/100 us={times:?}"
        );
        assert!(correct >= 1000 && false_positive * 100 <= correct && found >= 95 && hit >= 85);
    }
}
