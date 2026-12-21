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
            let folder = cache_dir()?.join("quick-search-v2");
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
        ) -> Option<Record> {
            // No body column (even a substr can read every overflow page).
            let mut stmt = self
                .db
                .as_ref()?
                .prepare_cached(
                    "SELECT heading,preview,chars,grams,intro,bytes,partial,aliases
                 FROM note_index WHERE id=?1 AND stamp=?2",
                )
                .ok()?;
            let rec = stmt
                .query_row(params![key(path).as_slice(), stamp], |r| {
                    Ok(Record {
                        heading: r.get(0)?,
                        preview: r.get(1)?,
                        chars: r.get::<_, u32>(2)? as usize,
                        grams: r.get(3)?,
                        intro: r.get(4)?,
                        bytes: r.get::<_, u32>(5)? as usize,
                        partial: r.get(6)?,
                        aliases: r.get(7)?,
                    })
                })
                .ok()?;
            (rec.grams.len() == grams::BYTES && rec.intro.len() <= rec.bytes).then_some(rec)
        }

        pub(in crate::app::workspace::note_search) fn content(
            &self,
            path: &Path,
            stamp: &str,
        ) -> Option<(String, bool)> {
            let mut stmt = self
                .db
                .as_ref()?
                .prepare_cached(
                    "SELECT visible,needs_fold,bytes FROM note_content
                 WHERE id=?1 AND stamp=?2",
                )
                .ok()?;
            let (visible, needs_fold, bytes) = stmt
                .query_row(params![key(path).as_slice(), stamp], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, bool>(1)?,
                        r.get::<_, u32>(2)? as usize,
                    ))
                })
                .ok()?;
            (visible.len() == bytes).then_some((visible, needs_fold))
        }

        pub(in crate::app::workspace::note_search) fn prefetch(
            &self,
            notes: &[&SearchNote],
            batch: &mut HashMap<usize, (String, bool)>,
            cancel: Option<&AtomicBool>,
        ) -> Option<()> {
            let db = self.db.as_ref()?;
            // Only the ordinal and placeholders enter SQL. Match both id and stamp.
            let values = (0..notes.len())
                .map(|i| format!("({i},?,?)"))
                .collect::<Vec<_>>()
                .join(",");
            let mut stmt = db
                .prepare_cached(&format!(
                    "WITH wanted(pos,id,stamp) AS (VALUES {values})
                SELECT wanted.pos,visible,needs_fold,bytes
                FROM wanted JOIN note_content USING(id,stamp) WHERE bytes <= ?"
                ))
                .ok()?;
            for (i, note) in notes.iter().enumerate() {
                stmt.raw_bind_parameter(2 * i + 1, key(&note.path).as_slice())
                    .ok()?;
                stmt.raw_bind_parameter(2 * i + 2, &note.stamp).ok()?;
            }
            stmt.raw_bind_parameter(notes.len() * 2 + 1, Reader::MAX_BATCH_ENTRY as u32)
                .ok()?;
            let mut rows = stmt.raw_query();
            while !cancel.is_some_and(|c| c.load(Ordering::Relaxed))
                && let Some(row) = rows.next().ok()?
            {
                let note = notes.get(row.get::<_, u32>(0).ok()? as usize)?;
                let text = row.get_ref(1).ok()?.as_str().ok()?;
                let bytes = row.get::<_, u32>(3).ok()? as usize;
                if text.len() == bytes && bytes <= Reader::MAX_BATCH_ENTRY {
                    batch.insert(note.revision, (text.to_owned(), row.get(2).ok()?));
                }
            }
            Some(())
        }

        pub(in crate::app::workspace::note_search) fn put(
            &self,
            path: &Path,
            stamp: &str,
            r: &Record,
            content: &SearchNote,
        ) {
            let Some(db) = &self.db else { return };
            let id = key(path);
            // Both statements belong to the outer scan transaction. Roll back
            // just this pair if a cache write fails midway through a scan.
            let write = || -> rusqlite::Result<()> {
                db.prepare_cached(
                    "INSERT INTO note_index(id,stamp,heading,preview,chars,grams,intro,bytes,partial,aliases)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                     ON CONFLICT(id) DO UPDATE SET
                        stamp=excluded.stamp,heading=excluded.heading,preview=excluded.preview,
                        chars=excluded.chars,grams=excluded.grams,intro=excluded.intro,
                        bytes=excluded.bytes,partial=excluded.partial,aliases=excluded.aliases",
                )?.execute(params![
                    id.as_slice(), stamp, r.heading, r.preview, r.chars as i64,
                    r.grams, r.intro, r.bytes as i64, r.partial, r.aliases
                ])?;
                db.prepare_cached(
                    "INSERT INTO note_content(id,stamp,visible,needs_fold,bytes)
                     VALUES(?1,?2,?3,?4,?5)
                     ON CONFLICT(id) DO UPDATE SET
                        stamp=excluded.stamp,visible=excluded.visible,
                        needs_fold=excluded.needs_fold,bytes=excluded.bytes",
                )?
                .execute(params![
                    id.as_slice(),
                    stamp,
                    content.original(),
                    content.original.is_some(),
                    r.bytes as i64
                ])?;
                Ok(())
            };
            if db.execute_batch("SAVEPOINT note").is_ok() {
                if write().is_err() {
                    let _ = db.execute_batch("ROLLBACK TO note");
                }
                let _ = db.execute_batch("RELEASE note");
            }
        }

        pub(in crate::app::workspace::note_search) fn forget(&self, path: &Path) {
            if let Some(db) = &self.db {
                let _ = db.execute("DELETE FROM note_index WHERE id=?1", [key(path).as_slice()]);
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
                        "DELETE FROM note_index WHERE id NOT IN (SELECT id FROM live)",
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
                PRAGMA foreign_keys=ON;
                CREATE TABLE IF NOT EXISTS note_index(
                    id BLOB PRIMARY KEY, stamp TEXT, heading TEXT, preview TEXT,
                    chars INTEGER, grams BLOB, intro TEXT, bytes INTEGER, partial INTEGER, aliases TEXT);
                CREATE TABLE IF NOT EXISTS note_content(
                    id BLOB PRIMARY KEY REFERENCES note_index(id) ON DELETE CASCADE,
                    stamp TEXT, visible TEXT, needs_fold INTEGER, bytes INTEGER);
                CREATE TEMP TABLE live(id BLOB PRIMARY KEY);
                BEGIN IMMEDIATE;",
            )
            .ok()?;
            // Existing v2 rows with front matter need one reparse. NULL is
            // intentionally a cache miss, distinct from a verified empty list.
            if db
                .prepare("SELECT aliases FROM note_index LIMIT 0")
                .is_err()
            {
                db.execute_batch(
                    "ALTER TABLE note_index ADD COLUMN aliases TEXT;
                     UPDATE note_index SET aliases='' WHERE ltrim(preview, char(65279)) NOT LIKE '---%';"
                ).ok()?;
            }
        } else if !db
            .query_row("SELECT EXISTS(SELECT 1 FROM note_content)", [], |r| {
                r.get::<_, bool>(0)
            })
            .ok()?
        {
            // Do not issue a failing SELECT per candidate in a metadata-only cache.
            return None;
        }
        Some(db)
    }

    #[test]
    fn upgrade_reuses_plain_notes_and_refreshes_unparsed_front_matter() {
        let dir = tempfile::tempdir().unwrap();
        // Match Store::connect even when the system temporary folder is a symlink.
        let path = plinth_config::files::canonicalize(dir.path())
            .unwrap()
            .join("v2.sqlite3");
        Connection::open(&path).unwrap().execute_batch(
            "CREATE TABLE note_index(id BLOB PRIMARY KEY, preview TEXT);
            INSERT INTO note_index VALUES (X'01', '# plain'), (X'02', '---'), (X'03', char(65279)||'---');"
        ).unwrap();
        let db = open_database(&path, true).unwrap();
        let aliases = |id| {
            db.query_row("SELECT aliases FROM note_index WHERE rowid=?1", [id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .unwrap()
        };
        assert_eq!(aliases(1), Some(String::new()));
        assert_eq!(aliases(2), None);
        assert_eq!(aliases(3), None);
        db.execute_batch("COMMIT").unwrap();
        assert!(open_database(&path, true).is_some());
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
    pub(super) fn get(&self, _: &Path, _: &str) -> Option<Record> {
        None
    }
    pub(super) fn content(&self, _: &Path, _: &str) -> Option<(String, bool)> {
        None
    }
    pub(super) fn prefetch(
        &self,
        _: &[&SearchNote],
        _: &mut HashMap<usize, (String, bool)>,
        _: Option<&AtomicBool>,
    ) -> Option<()> {
        None
    }
    pub(super) fn put(&self, _: &Path, _: &str, _: &Record, _: &SearchNote) {}
    pub(super) fn forget(&self, _: &Path) {}
    pub(super) fn finish(self, _: &NoteIndex, _: bool) {}
}
