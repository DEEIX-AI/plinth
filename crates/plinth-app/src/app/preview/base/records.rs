//! Background workspace note scanning and cover thumbnail decoding for Obsidian Bases.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use plinth_backend::fs::{self, Stamp};
use plinth_core::Lines as _;
use plinth_preview::base::{EvaluatedView, NoteRecord};

use super::{COVER_EDGE, COVER_MAX_BYTES, MAX_SCANNED_NOTES, resolve_cover_path};
use crate::app::workspace::note_io::{MAX_NOTE_SCAN_BYTES, read_complete_note};
use crate::app::workspace::scan::{ScanReport, markdown_paths};
use crate::app::{App, BackgroundJob};
use plinth_preview::image::{self, Pixels};
use plinth_preview::svg;

pub(super) struct BaseScanResult {
    report: ScanReport,
    pub(super) scan_gen: u64,
    pub(super) root: PathBuf,
    pub(super) records: Vec<NoteRecord>,
    pub(super) record_paths: Vec<PathBuf>,
    pub(super) disk_cache: HashMap<PathBuf, (Option<Stamp>, u64, NoteRecord)>,
}

pub(super) struct BaseCoverResult {
    pub(super) root: PathBuf,
    pub(super) decoded: Vec<(String, Option<Pixels>)>,
}

impl App {
    pub(super) fn schedule_base_scan(&mut self, root: &Path) {
        let scan_gen = self.preview.base.scan_gen.wrapping_add(1);
        self.preview.base.scan_gen = scan_gen;
        self.preview.base.scan_pending_gen = Some(scan_gen);

        let root_buf = root.to_path_buf();
        let canon_root =
            plinth_config::files::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let mut open_docs: HashMap<PathBuf, String> = HashMap::new();
        for doc in &self.editor.documents {
            if let Some(path) = doc.path.as_deref()
                && !doc.is_pending()
                && !matches!(
                    doc.encoding,
                    plinth_editor::Encoding::Lossy | plinth_editor::Encoding::Binary
                )
                && plinth_preview::markdown::is_markdown(path)
            {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if canon.starts_with(&canon_root) || path.starts_with(root) {
                    open_docs.insert(canon, doc.text().substring(0, doc.text().end_pos()));
                }
            }
        }
        let prev_cache = self.preview.base.disk_cache.clone();
        let (tx, rx) = mpsc::channel();
        self.preview.base.scan_rx = Some(rx);

        self.spawn_then(BackgroundJob::BaseScanned, move || {
            let result =
                scan_workspace_records(scan_gen, root_buf, canon_root, open_docs, prev_cache);
            let _ = tx.send(result);
        });
    }

    pub(in crate::app) fn poll_base_scans(&mut self) {
        let Some(result) = self
            .preview
            .base
            .scan_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        else {
            return;
        };
        if result.scan_gen != self.preview.base.scan_gen {
            return;
        }
        self.preview.base.scan_rx = None;
        self.preview.base.scan_pending_gen = None;
        if self.preview.base.query_root.as_ref() != Some(&result.root) {
            return;
        }

        let warning = result
            .report
            .warning(plinth_i18n::t!("workspace-base-incomplete"));
        if warning != self.preview.base.scan_warning {
            if let Some(message) = &warning {
                self.notify(crate::app::NoticeKind::Warning, message.clone());
            }
            self.preview.base.scan_warning = warning;
        }
        self.compute_field_metadata(&result.records);
        self.preview.base.disk_cache = result.disk_cache;
        self.preview.base.records = Arc::new(result.records);
        self.preview.base.record_paths = Arc::new(result.record_paths);
        self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
        self.preview.base.bump_eval();
        self.request_redraw();
    }

    pub(super) fn schedule_base_covers(&mut self, eval: &EvaluatedView) {
        let Some(root) = self.preview.base.query_root.clone() else {
            return;
        };
        let mut jobs: Vec<(String, PathBuf)> = Vec::new();
        let mut queued: HashSet<String> = HashSet::new();
        for group in &eval.groups {
            for row in &group.rows {
                let Some(raw) = &row.cover else {
                    continue;
                };
                if self.preview.base.covers.contains_key(raw)
                    || self.preview.base.cover_pending.contains(raw)
                    || !queued.insert(raw.clone())
                {
                    continue;
                }
                let note_parent = self
                    .preview
                    .base
                    .record_paths
                    .get(row.record_index)
                    .and_then(|p| p.parent())
                    .unwrap_or(&root)
                    .to_path_buf();
                jobs.push((raw.clone(), note_parent));
            }
        }
        if jobs.is_empty() {
            return;
        }
        for (raw, _) in &jobs {
            self.preview.base.cover_pending.insert(raw.clone());
        }

        let (tx, rx) = mpsc::channel();
        self.preview.base.cover_rxs.push(rx);
        self.spawn_then(BackgroundJob::BaseCoverDecoded, move || {
            let canon_root =
                plinth_config::files::canonicalize(&root).unwrap_or_else(|_| root.clone());
            let decoded = jobs
                .into_iter()
                .map(|(raw, note_parent)| {
                    let resolved = resolve_cover_path(&root, &canon_root, &note_parent, &raw);
                    let pixels = resolved.and_then(|p| decode_cover(&p));
                    (raw, pixels)
                })
                .collect();
            let _ = tx.send(BaseCoverResult { root, decoded });
        });
    }

    pub(in crate::app) fn poll_base_covers(&mut self) {
        let mut finished = Vec::new();
        let mut remaining = Vec::new();
        for rx in self.preview.base.cover_rxs.drain(..) {
            match rx.try_recv() {
                Ok(res) => finished.push(res),
                Err(mpsc::TryRecvError::Empty) => remaining.push(rx),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        self.preview.base.cover_rxs = remaining;
        if finished.is_empty() {
            return;
        }
        for res in finished {
            let matches_root = self.preview.base.query_root.as_ref() == Some(&res.root);
            for (raw, pixels) in res.decoded {
                self.preview.base.cover_pending.remove(&raw);
                if matches_root {
                    self.preview.base.covers.insert(raw, pixels);
                }
            }
        }
        self.request_redraw();
    }
}

fn scan_workspace_records(
    scan_gen: u64,
    root: PathBuf,
    canon_root: PathBuf,
    open_docs: HashMap<PathBuf, String>,
    prev_cache: HashMap<PathBuf, (Option<Stamp>, u64, NoteRecord)>,
) -> BaseScanResult {
    let mut report = ScanReport::default();
    let paths = markdown_paths(
        &root,
        Some(MAX_SCANNED_NOTES),
        &[],
        plinth_preview::markdown::is_markdown,
        &mut report,
    );
    let mut records = Vec::with_capacity(paths.len());
    let mut record_paths = Vec::with_capacity(paths.len());
    let mut next_cache = HashMap::with_capacity(paths.len());

    for path in paths {
        let canon = plinth_config::files::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let rel = path
            .strip_prefix(&root)
            .ok()
            .or_else(|| canon.strip_prefix(&canon_root).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });

        let meta = fs::symlink_metadata(&path).ok();
        let len = meta.map_or(0, |m| m.len);
        let stamp = meta.and_then(|m| m.modified);
        let mtime_secs = stamp.map_or(0, |s| s.secs);
        let mtime_display = stamp.map_or_else(String::new, format_stamp);

        if let Some(text) = open_docs.get(&canon) {
            let rec =
                NoteRecord::from_source(rel, text.len() as u64, mtime_secs, mtime_display, text);
            records.push(rec);
            record_paths.push(path);
            continue;
        }

        if meta.is_some_and(|m| m.is_file() && !m.cloud_placeholder && m.len <= MAX_NOTE_SCAN_BYTES)
            && stamp.is_some()
            && let Some((cached_stamp, cached_len, cached_rec)) = prev_cache.get(&path)
            && *cached_stamp == stamp
            && *cached_len == len
        {
            records.push(cached_rec.clone());
            next_cache.insert(
                path.clone(),
                (*cached_stamp, *cached_len, cached_rec.clone()),
            );
            record_paths.push(path);
            continue;
        }

        let note = match read_complete_note(&path) {
            Ok(note) => note,
            Err(error) => {
                report.record(&path, error);
                continue;
            }
        };
        let rec = NoteRecord::from_source(rel, len, mtime_secs, mtime_display, &note.text);
        next_cache.insert(path.clone(), (stamp, len, rec.clone()));
        records.push(rec);
        record_paths.push(path);
    }

    BaseScanResult {
        report,
        scan_gen,
        root,
        records,
        record_paths,
        disk_cache: next_cache,
    }
}

pub(in crate::app) fn decode_cover(path: &Path) -> Option<Pixels> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.cloud_placeholder || meta.len as usize > COVER_MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if image::is_svg(path) {
        let text = std::str::from_utf8(&bytes).ok()?;
        svg::thumbnail(
            text,
            Some(crate::app::preview::images::system_glyphs()),
            COVER_EDGE,
        )
        .ok()
    } else if image::is_image(path) {
        image::decode_thumbnail(path, &bytes, COVER_EDGE).ok()
    } else {
        None
    }
}

fn format_stamp(stamp: Stamp) -> String {
    let secs = stamp.secs;
    if secs <= 0 {
        return String::new();
    }
    crate::system::format_local_datetime_minutes(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_scan_limit_applies_to_the_entire_tree_and_only_on_overflow() {
        let dir = std::env::temp_dir().join(format!("plinth-base-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let nested = dir.join("a/b/c");
        std::fs::create_dir_all(&nested).unwrap();
        for i in 0..MAX_SCANNED_NOTES {
            std::fs::write(nested.join(format!("{i}.md")), "").unwrap();
        }
        std::fs::write(dir.join(".ignored.md"), "").unwrap();
        std::fs::write(dir.join("y.txt"), "").unwrap();
        let scan = || {
            let mut report = ScanReport::default();
            let paths = markdown_paths(
                &dir,
                Some(MAX_SCANNED_NOTES),
                &[],
                plinth_preview::markdown::is_markdown,
                &mut report,
            );
            assert_eq!(paths.len(), MAX_SCANNED_NOTES);
            assert!(paths.iter().all(|p| p.starts_with(&nested)));
            report
        };
        assert!(scan().complete());
        std::fs::write(dir.join("z.md"), "").unwrap();
        std::fs::write(dir.join("a/z.md"), "").unwrap();
        assert_eq!(scan().truncated_at, Some(4000));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn incomplete_base_scan_preserves_readable_rows_and_reports_missing_directories() {
        let dir =
            std::env::temp_dir().join(format!("plinth-base-incomplete-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ok.md"), "ok").unwrap();
        std::fs::File::create(dir.join("big.md"))
            .unwrap()
            .set_len(MAX_NOTE_SCAN_BYTES + 1)
            .unwrap();
        std::fs::write(dir.join("bad.md"), b"\x00\x01\x02\x03\x00\x04\x05\x00").unwrap();
        let scan =
            || scan_workspace_records(1, dir.clone(), dir.clone(), HashMap::new(), HashMap::new());
        let result = scan();
        assert_eq!(result.record_paths, [dir.join("ok.md")]);
        let warning = result.report.warning("base").unwrap();
        assert!(
            warning.contains("big.md") && warning.contains("bad.md"),
            "{warning}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!scan().report.complete());
    }

    #[test]
    fn scan_workspace_records_decodes_gbk_and_utf16_and_formats_local_time() {
        let dir = std::env::temp_dir().join(format!("plinth-base-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let canon = plinth_config::files::canonicalize(&dir).unwrap();

        let gbk = plinth_editor::encoding::CHOICES[5].0;
        let gbk_text = "---\ntitle: 中文笔记\n---\n这里有足够多的中文正文以准确识别 GBK 编码\n";
        let gbk_bytes = plinth_editor::encoding::encode(gbk_text, gbk).unwrap();
        std::fs::write(dir.join("gbk.md"), gbk_bytes).unwrap();

        let utf16_text = "---\ntitle: UTF16 Note\n---\nHello world\n";
        let utf16_bytes =
            plinth_editor::encoding::encode(utf16_text, plinth_editor::Encoding::Utf16Le).unwrap();
        std::fs::write(dir.join("utf16.md"), utf16_bytes).unwrap();

        let result = scan_workspace_records(1, dir.clone(), canon, HashMap::new(), HashMap::new());
        assert_eq!(result.records.len(), 2);
        let titles: Vec<String> = result
            .records
            .iter()
            .filter_map(|rec| {
                rec.fields
                    .iter()
                    .find(|f| f.name == "title")
                    .map(|f| f.display.clone())
            })
            .collect();
        assert!(titles.contains(&"中文笔记".to_owned()), "{titles:?}");
        assert!(titles.contains(&"UTF16 Note".to_owned()), "{titles:?}");

        let stamp = Stamp {
            secs: 1_700_000_000,
            nanos: 0,
        };
        assert_eq!(
            format_stamp(stamp),
            crate::system::format_local_datetime_minutes(1_700_000_000)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
