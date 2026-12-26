use super::*;

pub(super) fn excluded(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        ".git"
            | ".plinth"
            | ".obsidian"
            | ".trash"
            | ".ds_store"
            | ".env"
            | ".ssh"
            | ".gnupg"
            | ".aws"
            | ".cache"
            | "target"
            | "node_modules"
            | "dist"
            | "build"
            | "__pycache__"
            | ".next"
            | ".venv"
            | "package-lock.json"
            | "pnpm-lock.yaml"
    ) || lower.starts_with(".env.")
        || lower.ends_with(".lock")
        || lower.ends_with(".icloud")
        || lower.ends_with(".tmp")
        || lower.starts_with("~$")
}

fn media(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
            | "bmp"
            | "heic"
            | "avif"
            | "pdf"
            | "mp3"
            | "mp4"
            | "mov"
            | "mkv"
            | "wav"
            | "flac"
            | "ogg"
            | "m4a"
            | "webm"
            | "zip"
            | "gz"
            | "exe"
            | "bin"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileState {
    pub hash: Option<String>,
    pub size: u64,
    mtime: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) placeholder: bool,
}

impl FileState {
    pub(super) fn draft(hash: String, len: usize) -> Self {
        Self {
            hash: Some(hash),
            size: len as u64,
            mtime: None,
            placeholder: false,
        }
    }
    fn stamp(meta: &fs::Metadata) -> Self {
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64);
        Self {
            size: meta.len(),
            mtime,
            placeholder: false,
            hash: None,
        }
    }

    pub fn content_eq(&self, other: &Self) -> bool {
        if self.hash.is_some() {
            self.hash == other.hash
        } else {
            self == other
        }
    }
}

pub(super) type Tree = BTreeMap<String, FileState>;

impl ReviewStore {
    pub(super) fn inspect(
        &self,
        name: &str,
        previous: Option<&FileState>,
        persist: bool,
    ) -> io::Result<Option<FileState>> {
        self.inspect_file(name, previous, persist, None)
    }

    fn inspect_file(
        &self,
        name: &str,
        previous: Option<&FileState>,
        persist: bool,
        budget: Option<&mut gc::ScanBudget>,
    ) -> io::Result<Option<FileState>> {
        if self.relative(Path::new(name)).as_deref() != Some(name) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let path = self.workspace().join(name);
        let meta = match path.symlink_metadata() {
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Ok(None);
            }
            result => result?,
        };
        if !meta.is_file() {
            return Ok(None);
        }
        if plinth_backend::is_cloud_placeholder(&meta) {
            // Remember an unavailable name, never fabricate an addition on hydration.
            return Ok(previous.cloned().or_else(|| {
                (self.generation.is_some() && persist).then_some(FileState {
                    size: 0,
                    mtime: None,
                    hash: None,
                    placeholder: true,
                })
            }));
        }
        let mut state = FileState::stamp(&meta);
        if let Some(old) = previous
            && state.mtime.is_some()
            && old.size == state.size
            && old.mtime == state.mtime
            && old
                .hash
                .as_ref()
                .is_none_or(|h| object_path(&self.root, h).is_ok_and(|p| p.is_file()))
        {
            return Ok(Some(old.clone()));
        }
        if state.size <= TEXT_LIMIT as u64 && !media(&path) {
            match read_text(&path) {
                Ok(text) => {
                    if state != FileState::stamp(&path.symlink_metadata()?) {
                        return Err(ErrorKind::WouldBlock.into());
                    }
                    state.hash = Some(if persist {
                        self.put_budgeted(&text, false, budget)?
                    } else {
                        sha256_hex(text.as_bytes())
                    });
                }
                Err(e) if e.kind() == ErrorKind::InvalidData => {}
                Err(e) => return Err(e),
            }
        }
        Ok(Some(state))
    }

    // Existence alone cannot distinguish a reused source from a case-only
    // rename on APFS. Match actual directory entries, including parent folders.
    pub(super) fn exact_entry(&self, key: &str) -> io::Result<bool> {
        let mut dir = self.workspace().to_path_buf();
        for component in key.split('/') {
            let mut found = false;
            for entry in fs::read_dir(&dir)? {
                if entry?.file_name() == component {
                    found = true;
                    break;
                }
            }
            if !found {
                return Ok(false);
            }
            dir.push(component);
        }
        Ok(true)
    }

    pub(super) fn changed_files(
        &self,
        previous: &Tree,
        paths: &[PathBuf],
        mut full: bool,
    ) -> io::Result<Tree> {
        let mut tree = previous.clone();
        let mut keys = Vec::new();
        let mut spellings = None;
        let mut scope = self.scope();
        for path in paths {
            if path == self.workspace() {
                full = true;
            }
            let Some(key) = self.relative(path) else {
                continue;
            };
            let prefix = format!("{key}/");
            // Keep gathering invalidations even after deciding to walk the tree.
            // An explicitly notified file always bypasses the mtime/size cache.
            // Some providers only notify the new spelling. A full walk
            // distinguishes a case-only move from two distinct Linux files.
            if path.is_dir()
                || (!previous.contains_key(&key)
                    && spellings
                        .get_or_insert_with(|| {
                            previous
                                .keys()
                                .map(|key| key.to_lowercase())
                                .collect::<std::collections::BTreeSet<_>>()
                        })
                        .contains(&key.to_lowercase()))
                || previous
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|(name, _)| name.starts_with(&prefix))
                || (previous.contains_key(&key)
                    && path.try_exists()?
                    && files::canonicalize(path).is_ok_and(|actual| actual != *path))
            {
                full = true;
            }
            if scope
                .as_mut()
                .is_some_and(|s| !s.includes(self.workspace(), &key))
            {
                tree.remove(&key);
                continue;
            }
            keys.push(key);
        }
        if full {
            for key in keys {
                if let Some(state) = tree.get_mut(&key) {
                    state.mtime = None;
                }
            }
            return self.scan(&tree);
        }
        if self.generation.is_some() {
            // Validate a whole burst before copying its first file. Keep the
            // previous entry for cloud placeholders and bypass its mtime cache.
            keys.sort_unstable();
            keys.dedup();
            let mut total = Estimate::default();
            for (key, state) in &tree {
                if keys.binary_search(key).is_err() {
                    total.add(state.size)?;
                }
            }
            for key in &keys {
                if let Some(state) = tree.get_mut(key) {
                    state.mtime = None;
                }
                match self.workspace().join(key).symlink_metadata() {
                    Ok(meta) if meta.is_file() => {
                        total.add(if plinth_backend::is_cloud_placeholder(&meta) {
                            tree.get(key).map_or(0, |s| s.size)
                        } else {
                            meta.len()
                        })?;
                    }
                    Ok(_) => {}
                    Err(e)
                        if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        for key in keys {
            let prior = self.generation.and_then(|_| tree.get(&key));
            if let Some(file) = self.inspect(&key, prior, true)? {
                tree.insert(key, file);
            } else if !self.workspace().join(&key).try_exists()? {
                tree.remove(&key);
            }
        }
        Ok(tree)
    }

    pub(super) fn scan(&self, previous: &Tree) -> io::Result<Tree> {
        self.scan_checked(previous, None)
    }

    pub(super) fn scan_cold(&self, mut previous: Tree) -> io::Result<Tree> {
        for state in previous.values_mut() {
            state.mtime = None;
        }
        self.scan(&previous)
    }

    pub(super) fn scan_checked(
        &self,
        previous: &Tree,
        approved: Option<Estimate>,
    ) -> io::Result<Tree> {
        let (estimate, keys) = walk(&self.layout, self.scope(), true)?;
        if approved.is_some_and(|given| given != estimate) {
            return Err(ErrorKind::WouldBlock.into());
        }
        let mut budget = if self.generation.is_some() && previous.is_empty() && estimate.bytes > 0 {
            Some(self.reserve_scan(estimate.bytes)?)
        } else {
            None
        };
        let mut tree = Tree::new();
        for key in keys {
            if let Some(state) =
                self.inspect_file(&key, previous.get(&key), true, budget.as_mut())?
            {
                tree.insert(key, state);
            }
        }
        if let Some(budget) = budget {
            self.finish_scan(budget)?;
        }
        self.check_size(&tree)?;
        Ok(tree)
    }

    pub(super) fn check_size(&self, tree: &Tree) -> io::Result<()> {
        if self.generation.is_some() {
            let mut estimate = Estimate::default();
            for state in tree.values() {
                estimate.add(state.size)?;
            }
        }
        Ok(())
    }
}

/// Size of eligible Markdown files on disk, before content deduplication.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    /// Number of visible files.
    pub files: usize,
    /// Sum of file lengths in bytes.
    pub bytes: u64,
}

impl Estimate {
    fn add(&mut self, size: u64) -> io::Result<()> {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        if self.files > 10_000 || self.bytes > 256 << 20 {
            return Err(ErrorKind::FileTooLarge.into());
        }
        Ok(())
    }
}

impl TrackingRequest {
    /// Inspect names and sizes only. Does not open a store or create a directory.
    ///
    /// # Errors
    /// A partial scan, oversized workspace or replaced directory cannot be confirmed.
    pub fn estimate(&self) -> io::Result<Estimate> {
        self.recheck()?;
        let root = self.workspace();
        let (estimate, _) = walk(
            &WorkspaceLayout::new(root),
            Some(scope::Scope::new(root)),
            false,
        )?;
        self.recheck()?;
        Ok(estimate)
    }
}

// Preflight all entries before any document text is copied. Reuse exactly the
// same traversal for the confirmation estimate and the actual first scan.
fn walk(
    layout: &WorkspaceLayout,
    mut scope: Option<scope::Scope>,
    collect: bool,
) -> io::Result<(Estimate, Vec<String>)> {
    let mut estimate = Estimate::default();
    let mut keys = Vec::new();
    let mut dirs = vec![layout.root().to_owned()];
    while let Some(dir) = dirs.pop() {
        // Incomplete directory listings must never look like mass deletions.
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if excluded(name) {
                continue;
            }
            let kind = entry.file_type()?;
            if let Some(scope) = scope.as_mut() {
                let Some(key) = layout.normalize_relative(&path) else {
                    continue;
                };
                if !scope.entry(layout.root(), &key, kind.is_dir()) {
                    continue;
                }
            }
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file()
                && let Some(key) = layout.normalize_relative(&path)
            {
                if scope.is_some() {
                    let meta = entry.metadata()?;
                    estimate.add(if plinth_backend::is_cloud_placeholder(&meta) {
                        0
                    } else {
                        meta.len()
                    })?;
                }
                if collect {
                    keys.push(key);
                }
            }
        }
    }
    Ok((estimate, keys))
}
