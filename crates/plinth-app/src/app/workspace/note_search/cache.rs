//! Paths, labels and posting lists are required for coverage. Only previews,
//! visible introductions and expanded articles count against the cache budget.
use super::*;
use hashlink::LinkedHashMap;

const WORD: usize = size_of::<usize>();
// Keep at least one fifth of the optional budget for expanded articles.
const SNIPPETS: usize = BODY_BUDGET * 4 / 5;

impl SearchNote {
    pub(super) fn snippet_bytes(&self) -> usize {
        self.preview.capacity()
            + self.body.capacity()
            + self.original.as_ref().map_or(0, String::capacity)
    }

    pub(super) fn admit(&mut self, intro: String, preview: String, bytes: usize, used: usize) {
        let available = SNIPPETS.saturating_sub(used);
        self.cold = intro.len() != bytes;
        if intro.capacity() > available {
            self.cold = true;
            return;
        }
        if self.cold {
            self.body = intro;
        } else {
            self.set_text(intro);
            if self.snippet_bytes() > available {
                self.body = self.original.take().unwrap_or_default();
                self.cold = true;
            }
        }
        if self.snippet_bytes() + preview.capacity() <= available {
            self.preview = preview;
        }
    }

    fn cost(&self) -> usize {
        size_of::<Self>()
            + 2 * WORD // Arc counters
            + self.stamp.capacity()
            + self.path.capacity()
            + self.title.capacity()
            + self.title_key.capacity()
            + self.folder.capacity()
            + self.heading.capacity()
            + self.aliases.capacity()
            + self.snippet_bytes()
    }
}

#[derive(Clone, Default)]
pub(super) struct Bodies {
    entries: LinkedHashMap<usize, Arc<SearchNote>>,
    used: usize,
    limit: usize,
}

impl Bodies {
    // A provisional result must not evict an earlier match or trigger a
    // second file read. Leave overflow to the complete index.
    pub(super) fn keep_for_page(&mut self, key: usize, body: Arc<SearchNote>) {
        self.limit = 2 * 1024 * 1024;
        if Self::charge(&body) <= self.limit.saturating_sub(self.used) {
            self.insert(key, body);
        }
    }

    pub(super) fn charge(note: &SearchNote) -> usize {
        // Key, Arc, list nodes and allowance for hash buckets.
        note.cost() + 8 * WORD
    }

    pub(super) fn contains(&self, revision: usize) -> bool {
        self.entries.contains_key(&revision)
    }

    pub(super) fn get(&mut self, revision: usize) -> Option<Arc<SearchNote>> {
        self.entries.to_back(&revision).map(|hit| Arc::clone(hit))
    }

    pub(super) fn insert(&mut self, revision: usize, note: Arc<SearchNote>) {
        let cost = Self::charge(&note);
        if cost > self.limit || self.entries.to_back(&revision).is_some() {
            return;
        }
        self.used += cost;
        self.entries.insert(revision, note);
        self.evict();
    }

    pub(super) fn admission_limit(&self) -> usize {
        // A single broad scan must not evict the entire interactive working set.
        self.limit / 4
    }

    fn evict(&mut self) {
        while self.used > self.limit {
            let Some((_, old)) = self.entries.pop_front() else {
                break;
            };
            self.used -= Self::charge(&old);
        }
    }
}

impl NoteIndex {
    // Diagnostics only. Updating a single file must not walk all the path keys.
    #[cfg(test)]
    pub(in crate::app::workspace) fn memory_bytes(&self) -> usize {
        self.notes.iter().map(|note| note.cost()).sum::<usize>()
            + self.grams.memory_bytes()
            + self.notes.capacity() * size_of::<Arc<SearchNote>>()
            + self.by_path.capacity() * (size_of::<(PathBuf, usize)>() + WORD)
            + self.directories.capacity() * (size_of::<PathBuf>() + WORD)
            + self
                .by_path
                .keys()
                .chain(&self.directories)
                .chain(&self.folders)
                .map(PathBuf::capacity)
                .sum::<usize>()
            + self.folders.capacity() * size_of::<PathBuf>()
            + self.excludes.capacity() * size_of::<String>()
            + self.excludes.iter().map(String::capacity).sum::<usize>()
    }

    #[cfg(test)]
    pub(in crate::app::workspace) fn expanded_bytes(&self) -> usize {
        self.bodies.lock().unwrap().used
    }

    // Fork only the bounded LRU bookkeeping. Unchanged articles share their
    // Arc, while late readers of the previous snapshot cannot repopulate ours.
    pub(super) fn fork_bodies(&self, changes: &HashSet<PathBuf>) -> Arc<std::sync::Mutex<Bodies>> {
        let mut next = self.bodies.lock().map(|b| b.clone()).unwrap_or_default();
        for path in changes {
            if let Some(note) = self.note(path)
                && let Some(old) = next.entries.remove(&note.revision)
            {
                next.used -= Bodies::charge(&old);
            }
        }
        Arc::new(std::sync::Mutex::new(next))
    }

    pub(super) fn balance_cache(&mut self) {
        if let Ok(mut bodies) = self.bodies.lock() {
            bodies.limit = BODY_BUDGET.saturating_sub(self.snippet_bytes);
            bodies.evict();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_optional_text_reduces_the_lru_allowance() {
        let mut index = NoteIndex::default();
        let entry = Arc::new(SearchNote {
            path: "a.md".into(),
            preview: "x".repeat(512),
            body: "x".repeat(1024),
            ..Default::default()
        });
        index.snippet_bytes = entry.snippet_bytes();
        Arc::make_mut(&mut index.by_path).insert(entry.path.clone(), 0);
        index.grams.set(0, &grams::signature(&entry.body), false);
        index.notes.push(Arc::clone(&entry));
        index.balance_cache();
        let limit = index.bodies.lock().unwrap().limit;
        assert_eq!(BODY_BUDGET - limit, entry.snippet_bytes());
        assert!(index.memory_bytes() > entry.cost() + grams::BYTES);
        let mut incoming = SearchNote::default();
        incoming.admit("Mixed".into(), "raw".into(), 5, SNIPPETS - 5);
        assert!(incoming.cold);
        assert_eq!(incoming.original(), "Mixed");
        assert_eq!(incoming.snippet_bytes(), 5);
        assert_eq!(entry.body.len(), 1024);
    }

    #[test]
    fn lru_respects_bytes_recency_and_oversized_entries() {
        let note = Arc::new(SearchNote {
            body: "x".repeat(1024),
            ..Default::default()
        });
        let charge = Bodies::charge(&note);
        let mut bodies = Bodies {
            limit: charge * 2,
            ..Default::default()
        };
        bodies.insert(1, Arc::clone(&note));
        bodies.insert(2, Arc::clone(&note));
        assert!(bodies.get(1).is_some());
        bodies.insert(3, Arc::clone(&note));
        bodies.insert(3, note);
        bodies.insert(
            4,
            Arc::new(SearchNote {
                body: "x".repeat(8192),
                ..Default::default()
            }),
        );
        assert_eq!(bodies.used, charge * 2);
        assert!(bodies.get(1).is_some());
        assert!(bodies.get(2).is_none());
        assert!(bodies.get(3).is_some());
        assert!(bodies.get(4).is_none());
        bodies.limit = 0;
        bodies.evict();
        assert_eq!(bodies.used, 0);
    }
}
