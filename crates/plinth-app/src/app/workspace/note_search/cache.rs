//! The current snapshot and its shared, byte-weighted LRU draw from one budget.
//! Keep the keys and signatures needed to find every document even when that
//! structural minimum alone exceeds the target. Never shed search coverage.
use super::*;
use hashlink::LinkedHashMap;

const WORD: usize = size_of::<usize>();

impl SearchNote {
    pub(super) fn cost(&self) -> usize {
        size_of::<Self>()
            + 2 * WORD // Arc counters
            + self.stamp.capacity()
            + self.path.capacity()
            + self.title.capacity()
            + self.title_key.capacity()
            + self.folder.capacity()
            + self.heading.capacity()
            + self.aliases.capacity()
            + self.preview.capacity()
            + self.body.capacity()
            + self.original.as_ref().map_or(0, String::capacity)
    }
}

#[derive(Default)]
pub(super) struct Bodies {
    entries: LinkedHashMap<usize, Arc<SearchNote>>,
    used: usize,
    limit: usize,
}

impl Bodies {
    pub(super) fn charge(note: &SearchNote) -> usize {
        // Key, Arc, list nodes and allowance for hash buckets.
        note.cost() + 8 * WORD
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
    pub(super) fn memory_bytes(&self) -> usize {
        self.resident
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

    pub(super) fn balance_cache(&mut self) {
        let mut total = self.memory_bytes();
        // Drop optional raw Markdown before giving up visible introductions.
        // Preserve headroom for frequently accessed full articles.
        for raw in [true, false] {
            let target = if raw {
                BODY_BUDGET * 4 / 5
            } else {
                BODY_BUDGET
            };
            if total <= target {
                continue;
            }
            for entry in self.notes.iter_mut().rev() {
                if total <= target {
                    break;
                }
                if (raw && entry.preview.is_empty()) || (!raw && entry.body.is_empty()) {
                    continue;
                }
                let before = entry.cost();
                let note = Arc::make_mut(entry);
                if raw {
                    note.preview = String::new();
                } else {
                    note.body = String::new();
                    note.original = None;
                    note.cold = true;
                }
                let freed = before - note.cost();
                self.resident -= freed;
                total -= freed;
            }
        }
        if let Ok(mut bodies) = self.bodies.lock() {
            bodies.limit = BODY_BUDGET.saturating_sub(total);
            bodies.evict();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overhead_and_previews_reduce_the_body_allowance() {
        let mut index = NoteIndex::default();
        let entry = Arc::new(SearchNote {
            path: "a.md".into(),
            preview: "x".repeat(512),
            body: "x".repeat(1024),
            ..Default::default()
        });
        index.resident = entry.cost();
        index.by_path.insert(entry.path.clone(), 0);
        index.grams.set(0, &grams::signature(&entry.body), false);
        index.notes.push(Arc::clone(&entry));
        index.balance_cache();
        let limit = index.bodies.lock().unwrap().limit;
        assert!(BODY_BUDGET - limit > entry.cost() + grams::BYTES);
        assert!(entry.cost() >= 1536);
        index.resident = BODY_BUDGET + entry.cost();
        index.balance_cache();
        assert_eq!(index.bodies.lock().unwrap().limit, 0);
        assert!(index.notes[0].body.is_empty() && index.notes[0].cold);
        assert_eq!(entry.body.len(), 1024, "the prior snapshot stays intact");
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
