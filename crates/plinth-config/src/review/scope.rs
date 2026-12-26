//! One inclusion rule for the initial walk, watcher, saves and stale decisions.
use super::*;

pub(super) struct Scope {
    matcher: ignore::IncrementalIgnore,
}

impl ReviewStore {
    pub(super) fn scope(&self) -> Option<Scope> {
        self.generation?;
        Some(Scope::new(self.workspace()))
    }

    /// Whether a document participates in the current tracking scope. For a
    /// directory move, use the directory-level operation instead.
    pub fn includes_document(&self, path: &Path) -> bool {
        self.relative(path).is_some_and(|key| {
            self.scope()
                .is_none_or(|mut scope| scope.includes(self.workspace(), &key))
        })
    }
}

impl Scope {
    pub(super) fn new(root: &Path) -> Self {
        let matcher = ignore::WalkBuilder::new(root)
            .require_git(false)
            .parents(false)
            .git_global(false)
            .build_matchers()
            .into_iter()
            .next()
            .expect("one matcher for the workspace root");
        Self { matcher }
    }

    pub(super) fn entry(&mut self, root: &Path, key: &str, dir: bool) -> bool {
        if key
            .rsplit('/')
            .next()
            .is_none_or(|name| name.starts_with('.') || scan::excluded(name))
            || self.matcher.matched(key, dir).is_ignore()
        {
            return false;
        }
        if dir {
            // Do not descend into an independent or linked repository.
            return matches!(root.join(key).join(".git").symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound);
        }
        Path::new(key)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                ["md", "markdown", "mdown", "mkd", "mkdn"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            })
    }

    pub(super) fn includes(&mut self, root: &Path, key: &str) -> bool {
        for (i, _) in key.match_indices('/') {
            if !self.entry(root, &key[..i], true) {
                return false;
            }
        }
        self.entry(root, key, false)
    }
}
