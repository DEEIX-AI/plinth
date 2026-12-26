//! Permission for background collection lives in private app data. A legacy
//! baseline, an archive or the presence of a folder never grants permission.

use super::*;

#[derive(Serialize, Deserialize)]
struct Permission {
    workspace: PathBuf,
    generation: Option<u64>,
    #[serde(default)]
    stopped: Option<u64>,
}

/// Bind the confirmation prompt to the directory the user actually selected.
#[derive(Clone, Debug)]
pub struct TrackingRequest {
    path: PathBuf,
    identity: (Option<u64>, Option<u64>, Option<u64>),
    estimate: Option<Estimate>,
}

impl TrackingRequest {
    /// Capture directory identity without creating a binding or reading its contents.
    ///
    /// # Errors
    /// Refuses remote folders, the home directory, volume roots and unknown identities.
    pub fn new(workspace: &Path) -> io::Result<Self> {
        if plinth_backend::is_remote(workspace) {
            return Err(ErrorKind::Unsupported.into());
        }
        let path = files::canonicalize(workspace)?;
        let meta = Workspace::new(&path)?;
        if path.parent().is_none()
            || std::env::home_dir()
                .and_then(|p| files::canonicalize(p).ok())
                .as_ref()
                == Some(&path)
            || (meta.inode.is_none() && meta.birthtime.is_none())
        {
            return Err(ErrorKind::Unsupported.into());
        }
        Ok(Self {
            path,
            identity: meta.identity(),
            estimate: None,
        })
    }

    pub(super) fn recheck(&self) -> io::Result<()> {
        if files::canonicalize(&self.path)? != self.path
            || Workspace::new(&self.path)?.identity() != self.identity
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        Ok(())
    }

    /// Bind the dialog to the file count and total size shown to the user.
    #[must_use]
    pub fn with_estimate(mut self, estimate: Estimate) -> Self {
        self.estimate = Some(estimate);
        self
    }

    /// Root named in the confirmation dialog.
    pub fn workspace(&self) -> &Path {
        &self.path
    }

    /// Begin a new tracking period after confirmation. The old baseline is never
    /// used as evidence of changes made while tracking was off.
    ///
    /// # Errors
    /// A replaced directory, incomplete scan or failed write leaves tracking off.
    pub fn confirm(&self, data: Option<&Path>, head: Option<String>) -> io::Result<ReviewStore> {
        self.recheck()?;
        let store = match data {
            Some(data) => ReviewStore::open_at(data, &self.path),
            None => ReviewStore::open(&self.path),
        }?;
        if store.identity != self.identity || store.workspace() != self.path {
            return Err(ErrorKind::WouldBlock.into());
        }
        store.begin_tracking(head, self.estimate)
    }
}

impl ReviewStore {
    /// Look up local versions without creating directories, rebinding a path or
    /// changing the last-opened timestamp.
    ///
    /// # Errors
    /// Returns errors for inaccessible or malformed local metadata.
    pub fn open_existing(workspace: &Path) -> io::Result<Option<Self>> {
        let Some(root) = files::history_dir() else {
            return Ok(None);
        };
        Self::open_existing_at(&root, workspace)
    }

    /// Same as [`Self::open_existing`] with an isolated history root.
    ///
    /// # Errors
    /// Invalid roots, remote paths or unreadable bindings cannot be used.
    pub fn open_existing_at(root: &Path, workspace: &Path) -> io::Result<Option<Self>> {
        if plinth_backend::is_remote(workspace) || !root.is_absolute() {
            return Err(ErrorKind::Unsupported.into());
        }
        let root = match files::canonicalize(root) {
            Ok(root) => root,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        let layout = WorkspaceLayout::new(files::canonicalize(workspace)?);
        if root.starts_with(layout.root()) {
            return Err(invalid("history must be outside the workspace"));
        }
        let spaces = root.join("workspaces");
        let dir = spaces.join(layout.workspace_id());
        let info = dir.join("workspace.json");
        if spaces.is_symlink() || dir.is_symlink() || info.is_symlink() {
            return Err(invalid("invalid history binding"));
        }
        let Some(old) = load::<Workspace>(&info)? else {
            return Ok(None);
        };
        let meta = Workspace::new(layout.root())?;
        if old.root_path != meta.root_path || !old.same_directory(&meta) {
            return Ok(None);
        }
        Ok(Some(Self {
            layout,
            root,
            dir,
            identity: meta.identity(),
            generation: None,
            read_only: true,
        }))
    }

    fn permission(&self) -> io::Result<Option<u64>> {
        let path = self.dir.join("tracking.json");
        if path.is_symlink() {
            return Err(invalid("invalid tracking permission"));
        }
        Ok(load::<Permission>(&path)?
            .filter(|p| p.workspace == self.workspace())
            .and_then(|p| p.generation))
    }

    /// Check whether this handle still belongs to the authorized tracking period.
    ///
    /// # Errors
    /// Reports unreadable permission data.
    pub fn is_authorized(&self) -> io::Result<bool> {
        Ok(self.generation.is_some()
            && self.generation == self.permission()?
            && Workspace::new(self.workspace())?.identity() == self.identity)
    }

    /// Resume a previously confirmed workspace without touching any untracked files.
    ///
    /// # Errors
    /// Invalid tracking metadata is not treated as consent.
    pub fn open_tracked(workspace: &Path) -> io::Result<Option<Self>> {
        let Some(root) = files::history_dir() else {
            return Ok(None);
        };
        Self::open_tracked_at(&root, workspace)
    }

    /// Check only the device-local opt-in marker on normal startup. Workspace
    /// paths provided by the editor are canonical.
    ///
    /// # Errors
    /// Returns an error for an invalid or unreadable tracking binding.
    pub fn open_tracked_at(root: &Path, workspace: &Path) -> io::Result<Option<Self>> {
        if plinth_backend::is_remote(workspace) || !root.is_absolute() {
            return Ok(None);
        }
        let id = WorkspaceLayout::new(workspace).workspace_id();
        if !root
            .join("workspaces")
            .join(id)
            .join("tracking.json")
            .try_exists()?
        {
            return Ok(None);
        }
        let Some(mut store) = Self::open_existing_at(root, workspace)? else {
            return Ok(None);
        };
        let Some(generation) = store.permission()? else {
            return Ok(None);
        };
        if !store.tracking() {
            return Err(invalid("missing review baseline"));
        }
        store.generation = Some(generation);
        store.read_only = false;
        Ok(Some(store))
    }

    /// True only when a stopped tracking period still has a baseline.
    pub fn can_cleanup(&self) -> bool {
        self.tracking() && self.stopped_period().ok().flatten().is_some()
    }

    pub(super) fn stopped_period(&self) -> io::Result<Option<u64>> {
        let path = self.dir.join("tracking.json");
        if path.is_symlink() {
            return Err(invalid("invalid tracking permission"));
        }
        Ok(load::<Permission>(&path)?
            .filter(|p| p.workspace == self.workspace() && p.generation.is_none())
            .and_then(|p| p.stopped))
    }

    fn set_permission(&self, generation: Option<u64>) -> io::Result<()> {
        write(
            &self.dir.join("tracking.json"),
            &Permission {
                workspace: self.workspace().to_owned(),
                generation,
                stopped: if generation.is_none() {
                    self.generation
                } else {
                    None
                },
            },
        )
    }

    /// Establish a fresh baseline only after explicit approval. Publish the
    /// permission last so an interrupted scan never enables future collection.
    ///
    /// # Errors
    /// Rejects stale, already active or incomplete bindings.
    pub fn start_tracking(&self, head: Option<String>) -> io::Result<Self> {
        self.begin_tracking(head, None)
    }

    fn begin_tracking(&self, head: Option<String>, estimate: Option<Estimate>) -> io::Result<Self> {
        let _lock = self.lock()?;
        if self.permission()?.is_some() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let mut next = self.clone();
        let mut bytes = [0; 8];
        getrandom::getrandom(&mut bytes).map_err(|_| io::Error::other("tracking session"))?;
        next.generation = Some(u64::from_le_bytes(bytes));
        let current = next.scan_checked(&scan::Tree::new(), estimate)?;
        if Workspace::new(self.workspace())?.identity() != self.identity {
            return Err(ErrorKind::WouldBlock.into());
        }
        next.publish_baseline(&baseline::Baseline {
            accepted: current.clone(),
            observed: current,
            head,
            ..Default::default()
        })?;
        next.set_permission(next.generation)?;
        Ok(next)
    }

    /// Revoke all outstanding background handles, retaining the existing history.
    ///
    /// # Errors
    /// Fails if permission has changed or cannot be saved.
    pub fn stop_tracking(&self) -> io::Result<()> {
        let _lock = self.storage_lock()?;
        if !self.is_authorized()? {
            return Err(ErrorKind::WouldBlock.into());
        }
        self.set_permission(None)
    }
}
