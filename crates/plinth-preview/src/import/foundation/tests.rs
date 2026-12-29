use super::*;
use std::{
    fs, io,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Sample(PathBuf);
impl Sample {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "pif-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn zip(&self, entries: &[(&str, &[u8])]) -> PathBuf {
        let p = self.0.join("source.zip");
        fs::write(&p, crate::zip::build(entries, true)).unwrap();
        p
    }
    fn plan(&self, path: &Path) -> PreparedImport {
        prepare_import(path, &self.0.join("out"), &ImportOptions::default(), None).unwrap()
    }
}
impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn wiki_and_markdown_share_bytes_and_preserve_examples() {
    let s = Sample::new();
    let src = s.zip(&[
        (
            "a.md",
            b"![cat](cat.png)\n![[cat.png|120]]\n`![[inline.png]]`\n~~~\n![[example.png]]\n~~~\n",
        ),
        ("sub/b.md", b"![[../cat.png|alias]]"),
        ("cat.png", b"image"),
        ("inline.png", b"ignore"),
        ("example.png", b"ignore"),
    ]);
    let original = fs::read(&src).unwrap();
    let p = s.plan(&src);
    assert_eq!(p.report.assets_copied, 1);
    assert_eq!(p.manifest()["counts"]["skipped"], 2);
    let out = p.publish().unwrap().output_dir;
    assert_eq!(fs::read(&src).unwrap(), original);
    fs::rename(&src, s.0.join("moved.zip")).unwrap();
    assert_eq!(fs::read(out.join("cat.png")).unwrap(), b"image");
    assert!(
        fs::read_to_string(out.join("a.md"))
            .unwrap()
            .contains("![[cat.png|120]]")
    );
    assert_eq!(
        fs::read(out.join("sub/b.md")).unwrap(),
        b"![[../cat.png|alias]]"
    );
}

#[test]
fn ambiguous_wiki_is_not_guessed_and_broken_links_are_reported() {
    let s = Sample::new();
    let src = s.zip(&[
        ("a.md", b"![[cat.png]] [missing](gone.md)"),
        ("one/cat.png", b"1"),
        ("two/cat.png", b"2"),
        ("one/b.md", b"![[cat.png]]"),
        ("two/c.md", b"![x](cat.png)"),
    ]);
    let p = s.plan(&src);
    assert!(
        p.report
            .warnings
            .iter()
            .any(|w| w.message.contains("Ambiguous"))
    );
    assert!(
        p.report
            .warnings
            .iter()
            .any(|w| w.message.contains("gone.md"))
    );
    let out = p.publish().unwrap().output_dir;
    assert_eq!(fs::read(out.join("one/cat.png")).unwrap(), b"1");
    assert_eq!(fs::read(out.join("assets/cat.png")).unwrap(), b"2");
}

#[test]
fn report_reserves_names_and_accounts_for_duplicate_and_unsafe_entries() {
    let s = Sample::new();
    let src = s.zip(&[
        ("import-report.md", b"SOURCE"),
        ("IMPORT-REPORT-2.md", b"TWO"),
        ("import-report.md", b"late"),
        ("../evil.md", b"bad"),
        ("é.md", b"1"),
        ("e\u{301}.md", b"2"),
    ]);
    let p = s.plan(&src);
    assert_eq!(p.report.documents_imported, 4);
    assert_eq!(p.manifest()["report_path"], "import-report-3.md");
    assert_eq!(p.manifest()["counts"]["skipped"], 2);
    assert_eq!(p.manifest(), s.plan(&src).manifest());
    let out = p.publish().unwrap().output_dir;
    assert_eq!(fs::read(out.join("import-report.md")).unwrap(), b"SOURCE");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 5);
    assert!(!s.0.join("evil.md").exists());
}

#[test]
fn html_detection_and_mixed_notion_pages() {
    let s = Sample::new();
    let a = "A 11111111111111111111111111111111.html";
    let b = "B 22222222222222222222222222222222.html";
    let src = s.zip(&[(a, b"<h1>A</h1>"), (b, b"<h1>B</h1>")]);
    for kind in [ImportSource::Auto, ImportSource::Html, ImportSource::Notion] {
        let p = prepare_import(
            &src,
            &s.0.join("out"),
            &ImportOptions {
                source: kind,
                ..Default::default()
            },
            None,
        );
        if kind == ImportSource::Notion {
            assert_eq!(
                p.unwrap_err(),
                plinth_i18n::trusted!("import-report-notion-error")
            );
        } else {
            let p = p.unwrap();
            assert_eq!(p.report.source_kind, ImportSource::Html);
            assert_eq!(p.report.documents_imported, 2);
            assert_eq!(p.manifest()["counts"]["degraded"], 2);
        }
    }
    let mixed = s.zip(&[
        ("A 11111111111111111111111111111111.md", b"# A"),
        (b, b"<h1>B</h1>"),
    ]);
    let p = s.plan(&mixed);
    assert_eq!(
        (p.report.documents_imported, p.report.assets_copied),
        (2, 0)
    );
    assert!(!p.report.warnings.is_empty());
    let plain = s.zip(&[("a.html", b"A"), ("b.html", b"B")]);
    assert_eq!(s.plan(&plain).report.source_kind, ImportSource::Html);
}

#[test]
fn stale_source_recursive_import_and_destination_race() {
    let s = Sample::new();
    let src = s.0.join("src");
    fs::create_dir(&src).unwrap();
    let note = src.join("a.md");
    fs::write(&note, b"old").unwrap();
    let p = s.plan(&src);
    fs::write(&note, b"new").unwrap();
    assert!(p.publish().unwrap_err().contains("Source changed"));
    assert!(
        prepare_import(
            &src,
            &src.join("nested/out"),
            &ImportOptions::default(),
            None
        )
        .is_err()
    );
    let dest = s.0.join("out");
    assert!(!dest.exists());
    let err = s
        .plan(&src)
        .publish_with(|p| {
            if p.ends_with("import-report.md") {
                fs::create_dir(&dest)?;
                fs::write(dest.join("a.md"), b"external")?;
            }
            Ok(())
        })
        .unwrap_err();
    assert!(
        err.contains("Destination changed") && err.contains(".plinth-import-"),
        "{err}"
    );
    assert_eq!(fs::read(dest.join("a.md")).unwrap(), b"external");
    let retry = s.plan(&src).publish().unwrap();
    assert!(retry.output_dir.ends_with("out-2"));
    assert_eq!(fs::read(retry.output_dir.join("a.md")).unwrap(), b"new");
}

#[test]
fn interruption_full_disk_and_report_collision_leave_recoverable_files() {
    let s = Sample::new();
    let src = s.zip(&[("a.md", b"safe")]);
    for failure in [
        io::ErrorKind::Interrupted,
        io::ErrorKind::StorageFull,
        io::ErrorKind::AlreadyExists,
    ] {
        let mut report = PathBuf::new();
        let err = s
            .plan(&src)
            .publish_with(|p| {
                if p.ends_with("import-report.md") {
                    report = p.into();
                    if failure == io::ErrorKind::AlreadyExists {
                        return fs::write(p, b"external");
                    }
                    return Err(failure.into());
                }
                Ok(())
            })
            .unwrap_err();
        assert!(!s.0.join("out").exists());
        let stage = report.parent().unwrap();
        assert!(err.contains(stage.to_str().unwrap()));
        assert_eq!(fs::read(stage.join("a.md")).unwrap(), b"safe");
        if failure == io::ErrorKind::AlreadyExists {
            assert_eq!(fs::read(&report).unwrap(), b"external");
        }
    }
}

#[cfg(unix)]
#[test]
fn symlinks_are_skipped_and_output_links_never_followed() {
    let s = Sample::new();
    let src = s.0.join("src");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("a.md"), "ok").unwrap();
    std::os::unix::fs::symlink(&s.0, src.join("link")).unwrap();
    std::os::unix::fs::symlink(&src, s.0.join("out")).unwrap();
    let p = s.plan(&src);
    assert_eq!(p.manifest()["counts"]["skipped"], 1);
    assert!(p.publish().unwrap().output_dir.ends_with("out-2"));
    assert_eq!(fs::read_dir(src).unwrap().count(), 2);
}

#[test]
fn image_policy_can_share_a_buffer_without_orphaning_wiki_users() {
    let s = Sample::new();
    let src = s.zip(&[
        ("a.md", b"![[cat.png]]"),
        ("b.md", b"![cat](cat.png)"),
        ("cat.png", b"shared"),
    ]);
    let p = prepare_with_assets(
        &src,
        &s.0.join("out"),
        &ImportOptions::default(),
        None,
        |plan| {
            plan.documents
                .insert("b.md".into(), "![cat](b.assets/cat.png)".into());
            BTreeMap::from([("b.assets/cat.png".into(), "cat.png".into())])
        },
    )
    .unwrap();
    assert_eq!(p.report.assets_copied, 2);
    assert_eq!(p.plan.assets.len(), 1);
    assert_eq!(
        p.manifest()["inputs"][2]["outputs"],
        json!(["b.assets/cat.png", "cat.png"])
    );
    let out = p.publish().unwrap().output_dir;
    assert_eq!(
        fs::read(out.join("b.assets/cat.png")).unwrap(),
        fs::read(out.join("cat.png")).unwrap()
    );
}

#[test]
fn notion_siblings_and_csv_have_separate_counts() {
    let s = Sample::new();
    let src = s.zip(&[
        ("DB/Child 11111111111111111111111111111111.md", b"# One"),
        ("DB/Child 22222222222222222222222222222222.md", b"# Two"),
        (
            "DB 33333333333333333333333333333333.csv",
            b"Name,Status\nChild,Open\nOther,Done\n",
        ),
    ]);
    let p = s.plan(&src);
    assert_eq!(p.report.source_kind, ImportSource::Notion);
    assert_eq!(p.report.documents_imported, 2);
    assert_eq!(p.manifest()["csv_rows"], 2);
    assert_eq!(p.manifest()["input_count"], 3);
    assert!(p.plan.documents.contains_key("DB/Child-2.md"));
}

#[test]
fn directory_case_conflicts_are_rejected_before_writing() {
    let s = Sample::new();
    let src = s.zip(&[("A/a.md", b"first"), ("a/b.md", b"second")]);
    let error =
        prepare_import(&src, &s.0.join("out"), &ImportOptions::default(), None).unwrap_err();
    assert!(error.contains("Directory name conflict"));
    assert!(!s.0.join("out").exists());
}

#[test]
fn mixed_forward_links_follow_the_reserved_document_names() {
    let s = Sample::new();
    let src = s.zip(&[
        ("same.html", br#"<a href="same.md">Original</a>"#),
        ("same.md", b"[Page](same.html#heading)"),
        ("start.html", br#"<a href="same.html">Page</a>"#),
    ]);
    let p = s.plan(&src);
    assert!(p.plan.documents["same.md"].contains("same-2.md#heading"));
    assert!(p.plan.documents["start.md"].contains("same-2.md"));
    assert_eq!(p.report.assets_copied, 0);
    assert!(p.report.warnings.is_empty(), "{:?}", p.report.warnings);
}

#[test]
fn changing_a_staged_file_or_adding_an_extra_file_prevents_publication() {
    let s = Sample::new();
    let src = s.zip(&[("a.md", b"note")]);
    for name in ["a.md", "extra.md"] {
        let result = s.plan(&src).publish_with(|path| {
            if path.ends_with("import-report.md") {
                fs::write(path.with_file_name(name), b"late")?;
            }
            Ok(())
        });
        assert!(result.unwrap_err().contains("recovery"));
        assert!(!s.0.join("out").exists());
    }
}

#[test]
fn corrupt_entries_and_excessive_nesting_are_visible() {
    let s = Sample::new();
    let mut zip = crate::zip::build(&[("a.md", b"body"), ("b.md", b"corrupt")], false);
    let at = zip.windows(7).position(|w| w == b"corrupt").unwrap();
    zip[at] = b'X';
    let src = s.0.join("bad.zip");
    fs::write(&src, zip).unwrap();
    let p = s.plan(&src);
    assert_eq!(p.manifest()["counts"]["skipped"], 1);
    assert_eq!(p.report.documents_imported, 1);
    let mut zip = crate::zip::build(&[("a.md", b"note")], false);
    for _ in 0..3 {
        zip = crate::zip::build(&[("part.zip", &zip)], false);
    }
    fs::write(&src, &zip).unwrap();
    assert_eq!(s.plan(&src).report.documents_imported, 1);
    fs::write(&src, crate::zip::build(&[("part.zip", &zip)], false)).unwrap();
    let err = prepare_import(&src, &s.0.join("out"), &ImportOptions::default(), None).unwrap_err();
    assert!(
        err.contains(&Notice::Depth.at("").localized_message()),
        "{err}"
    );
}

#[test]
fn cancelled_desktop_job_never_publishes_private_vault_data() {
    let s = Sample::new();
    let src = s.zip(&[
        ("note.md", b"hello"),
        (".obsidian/plugins/foo/data.json", b"secret"),
    ]);
    let plan = s.plan(&src);
    assert_eq!(plan.manifest()["counts"]["skipped"], 1);
    assert!(plan.publish_cancellable(|| true).is_err());
    assert_eq!(fs::read_dir(&s.0).unwrap().count(), 1);
    let calls = std::cell::Cell::new(0);
    let err = s
        .plan(&src)
        .publish_cancellable(|| {
            calls.set(calls.get() + 1);
            calls.get() > 3
        })
        .unwrap_err();
    assert!(
        err.contains("cancelled") && err.contains(".plinth-import-"),
        "{err}"
    );
    assert!(!s.0.join("out").exists());
    let report = s.plan(&src).publish().unwrap();
    assert!(!report.output_dir.join(".obsidian").exists());
    assert_eq!(report.assets_copied, 0);
}

#[test]
fn notion_export_index_does_not_disable_database_conversion() {
    let s = Sample::new();
    let src=s.zip(&[
        ("Export-123/index.html",br#"<html><title>Export-123</title><a href="Tasks.csv">Tasks</a></html>"#),
        ("Export-123/Tasks 11111111111111111111111111111111.csv",b"Name,State\nOne,Done"),
        ("Export-123/Tasks 11111111111111111111111111111111/One 22222222222222222222222222222222.md",b"# One")
    ]);
    let p = s.plan(&src);
    assert_eq!(p.report.source_kind, ImportSource::Notion);
    assert_eq!(p.report.front_matter_injected, 1);
    assert_eq!(p.manifest()["csv_rows"], 1);
    assert_eq!(p.manifest()["counts"]["skipped"], 1);
    assert!(p.plan.documents.contains_key("Tasks/One.md"));
}

#[test]
fn html_attachment_links_keep_literal_percent_and_shared_bytes() {
    let s = Sample::new();
    let src = s.zip(&[
        (
            "a.html",
            br#"<a href="sub/%25D0%25BA.jpg">File</a> <a href="sub/%25D0%25BA.jpg">Again</a>"#,
        ),
        ("sub/%D0%BA.jpg", b"photo"),
    ]);
    let p = s.plan(&src);
    assert_eq!(p.report.assets_copied, 1);
    assert!(p.report.warnings.is_empty(), "{:?}", p.report.warnings);
    assert!(p.plan.documents["a.md"].contains("%25D0%25BA.jpg"));
}

#[test]
fn deep_links_are_not_missing_files_or_report_payloads() {
    let s = Sample::new();
    let src=s.zip(&[("a.md",b"[app](obsidian://open?vault=private) [file](file:///secret/file) [url](HTTPS://example.org/token)")]);
    let p = s.plan(&src);
    assert_eq!(p.report.warnings.len(), 1);
    assert_eq!(p.report.warnings[0].notice, Notice::ExternalFile);
    assert!(
        !p.markdown.contains("private")
            && !p.markdown.contains("secret")
            && !p.markdown.contains("token")
    );
}
