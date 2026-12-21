//! One rebuildable cache per set of local roots. A cache row is never a source
//! of paths or permissions. The scanner supplies the path and file revision.
use super::index::Record;
use super::*;

#[derive(Default)]
pub(in crate::app::workspace) struct Store {
    #[cfg(not(target_arch = "wasm32"))]
    db: Option<rusqlite::Connection>,
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use plinth_config::files::{cache_dir, ensure_private_dir};
    use rusqlite::{Connection, OpenFlags, params};
    use sha2::{Digest, Sha256};

    fn key(path: &Path) -> [u8; 32] {
        Sha256::digest(path.as_os_str().as_encoded_bytes()).into()
    }

    impl Store {
        pub(super) fn connect(roots: &[PathBuf], writing: bool) -> Option<Connection> {
            if roots.is_empty() || roots.iter().any(|p| plinth_backend::is_remote(p)) {
                return None;
            }
            let mut hash = Sha256::new();
            for root in roots {
                hash.update(key(root));
            }
            let folder = cache_dir()?.join("quick-search-v1");
            ensure_private_dir(&folder).ok()?;
            let path = plinth_config::files::canonicalize(&folder)
                .ok()?
                .join(format!("{:x}.sqlite3", hash.finalize()));
            open_database(&path, writing)
        }

        pub(in crate::app::workspace::note_search) fn get(
            &self,
            path: &Path,
            stamp: &str,
            full: bool,
        ) -> Option<Record> {
            // Read only the introduction for cold entries during startup.
            let mut stmt = self.db.as_ref()?.prepare_cached(
                "SELECT heading,preview,chars,grams,CASE WHEN ?3 THEN body ELSE substr(body,1,512) END,
                        bytes,partial FROM notes WHERE id=?1 AND stamp=?2",
            ).ok()?;
            let rec = stmt
                .query_row(params![key(path).as_slice(), stamp, full], |r| {
                    Ok(Record {
                        heading: r.get(0)?,
                        preview: r.get(1)?,
                        chars: r.get::<_, u32>(2)? as usize,
                        grams: r.get(3)?,
                        visible: r.get(4)?,
                        bytes: r.get::<_, u32>(5)? as usize,
                        partial: r.get(6)?,
                    })
                })
                .ok()?;
            (rec.grams.len() == grams::BYTES && (!full || rec.visible.len() == rec.bytes))
                .then_some(rec)
        }

        pub(in crate::app::workspace::note_search) fn put(
            &self,
            path: &Path,
            stamp: &str,
            r: &Record,
        ) {
            let Some(db) = &self.db else {
                return;
            };
            if let Ok(mut stmt) = db.prepare_cached(
                "INSERT OR REPLACE INTO notes(id,stamp,heading,preview,chars,grams,body,bytes,partial)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            ) {
                let _ = stmt.execute(params![
                    key(path).as_slice(), stamp, r.heading, r.preview,
                    r.chars as i64, r.grams, r.visible, r.bytes as i64, r.partial
                ]);
            }
        }

        pub(in crate::app::workspace::note_search) fn forget(&self, path: &Path) {
            if let Some(db) = &self.db {
                let _ = db.execute("DELETE FROM notes WHERE id=?1", [key(path).as_slice()]);
            }
        }

        pub(in crate::app::workspace::note_search) fn finish(self, index: &NoteIndex, full: bool) {
            let Some(db) = self.db else { return };
            if full {
                // Only a complete enumeration can declare unvisited cache entries obsolete.
                let Ok(mut seen) = db.prepare("INSERT OR IGNORE INTO live VALUES(?1)") else {
                    return;
                };
                for note in &index.notes {
                    if seen.execute([key(&note.path).as_slice()]).is_err() {
                        return;
                    }
                }
                if db
                    .execute(
                        "DELETE FROM notes WHERE id NOT IN (SELECT id FROM live)",
                        [],
                    )
                    .is_err()
                {
                    return;
                }
            }
            let _ = db.execute_batch("COMMIT");
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "private, rebuildable SQLite cache, never a workspace document"
    )]
    fn open_database(path: &Path, writing: bool) -> Option<Connection> {
        let flags = if writing {
            let mut create = std::fs::OpenOptions::new();
            create.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                create.mode(0o600);
            }
            if let Err(err) = create.open(path)
                && err.kind() != std::io::ErrorKind::AlreadyExists
            {
                return None;
            }
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        if !std::fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW).ok()?;
        db.busy_timeout(std::time::Duration::from_millis(60)).ok()?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")
            .ok()?;
        if writing {
            db.execute_batch(
                "PRAGMA synchronous=NORMAL;
                CREATE TABLE IF NOT EXISTS notes(
                    id BLOB PRIMARY KEY, stamp TEXT, heading TEXT, preview TEXT,
                    chars INTEGER, grams BLOB, body TEXT, bytes INTEGER, partial INTEGER);
                CREATE TEMP TABLE live(id BLOB PRIMARY KEY);
                BEGIN IMMEDIATE;",
            )
            .ok()?;
        }
        Some(db)
    }
}

impl Store {
    pub(super) fn open(roots: &[PathBuf], writing: bool) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self {
                db: Self::connect(roots, writing),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (roots, writing);
            Self::default()
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Store {
    pub(super) fn get(&self, _: &Path, _: &str, _: bool) -> Option<Record> {
        None
    }
    pub(super) fn put(&self, _: &Path, _: &str, _: &Record) {}
    pub(super) fn forget(&self, _: &Path) {}
    pub(super) fn finish(self, _: &NoteIndex, _: bool) {}
}
