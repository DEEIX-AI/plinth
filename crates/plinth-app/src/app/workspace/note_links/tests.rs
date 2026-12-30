use super::*;
use crate::app::workspace::relocate::{disk_note, plan_links};
use plinth_preview::note_links::extract_references;
use std::fs;

#[test]
fn text_edits_reuse_links_but_label_and_read_status_changes_do_not() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source = root.join("source.md");
    let target = root.join("target.md");
    fs::write(&target, "target").unwrap();
    fs::write(&source, "[one](target.md)").unwrap();
    let first = update(root, None, Changes::All);
    let refresh = |prev: &Arc<Index>, text: &[u8]| {
        fs::write(&source, text).unwrap();
        update(root, Some(prev), Changes::Paths([source.clone()].into()))
    };
    let edited = refresh(&first, b"new paragraph\n\n[one](target.md)");
    assert!(Arc::ptr_eq(&first, &edited));
    let changed = refresh(&edited, b"[two](target.md)");
    assert_eq!(changed.backlinks(&target).unwrap()[&source][0].label, "two");
    let empty = refresh(&changed, b"text only");
    assert!(empty.backlinks(&target).is_none());
    let failed = refresh(&empty, b"\0\0\0\0");
    assert!(!failed.report.complete());
    assert!(refresh(&failed, b"fixed").report.complete());
}

fn sample_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("minc-{}-{name}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    dir
}

// 命令行在移动前规划，桌面在移动后规划。两边的结果都要能被真实笔记索引重新解析。
fn move_and_reindex(root: &Path, from: &Path, to: &Path) -> Arc<Index> {
    let directory = from.is_dir();
    let plan = || {
        let (edits, report) = plan_links(root, from, to, directory, |_| true, disk_note);
        assert!(report.complete());
        edits
    };
    let before = plan();
    fs::rename(from, to).unwrap();
    let after = plan();
    assert_eq!(before, after);
    for edit in after {
        fs::write(edit.path, edit.next_text).unwrap();
    }
    update(root, None, Changes::All)
}

#[test]
fn wiki_relocation_keeps_the_embedded_note_when_its_new_name_collides() {
    for (folder, parent, expected) in [
        ("wiki-rename", "A", "A/Plan"),
        ("wiki-rename-root", "", "./Plan"),
    ] {
        let root = sample_folder(folder);
        let dir = root.join(parent);
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(root.join("B")).unwrap();
        let source = dir.join("Index.md");
        let from = dir.join("Draft.md");
        let to = dir.join("Plan.md");
        fs::write(&from, "# 第一节").unwrap();
        fs::write(root.join("B/Plan.md"), "# Other").unwrap();
        let text = "中文 ![[Draft#第一节|别名]] [[Draft]]\r\n`![[Draft]]`\r\n\r\n~~~\r\n![[Draft]]\r\n~~~\r\n";
        fs::write(&source, text).unwrap();
        let old = update(&root, None, Changes::All);
        assert_eq!(
            old.resolve_embed(&root, &source, "Draft"),
            WikiResult::Found(&from)
        );
        let index = move_and_reindex(&root, &from, &to);
        let actual = fs::read_to_string(&source).unwrap();
        let links: Vec<_> = extract_references(&actual).collect();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].kind, ReferenceKind::Image);
        let Wiki::Note(name, Some("第一节")) = wiki_target(&links[0].target) else {
            panic!("unexpected embed in {actual}");
        };
        assert_eq!(
            index.resolve_embed(&root, &source, name),
            WikiResult::Found(&to)
        );
        assert_eq!(
            index.resolve_wiki(&root, &source, &links[1].target),
            WikiResult::Found(&to)
        );
        assert_eq!(index.backlinks(&to).unwrap()[&source].len(), 1);
        assert_eq!(
            actual,
            text.replacen("Draft", expected, 1)
                .replacen("[[Draft]]", "[[Plan]]", 1)
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn wiki_relocation_does_not_guess_which_ambiguous_embed_was_intended() {
    let root = sample_folder("wiki-existing-ambiguity");
    fs::create_dir(root.join("A")).unwrap();
    fs::create_dir(root.join("B")).unwrap();
    let source = root.join("A/Index.md");
    let from = root.join("A/Plan.md");
    let to = root.join("A/Next.md");
    fs::write(&source, "![[Plan]] [[Plan]] ![[./Plan.md#Title|Caption]]").unwrap();
    fs::write(&from, "# Title").unwrap();
    fs::write(root.join("B/Plan.md"), "# Other").unwrap();
    let old = update(&root, None, Changes::All);
    assert!(matches!(
        old.resolve_embed(&root, &source, "Plan"),
        WikiResult::Ambiguous(_)
    ));
    let index = move_and_reindex(&root, &from, &to);
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "![[Plan]] [[Next]] ![[./Next.md#Title|Caption]]"
    );
    assert_eq!(
        index.resolve_embed(&root, &source, "./Next.md"),
        WikiResult::Found(&to)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn wiki_relocation_rebases_links_inside_a_moved_directory() {
    let root = sample_folder("wiki-folder");
    let from = root.join("A/sub");
    let to = root.join("B/sub");
    fs::create_dir_all(&from).unwrap();
    fs::create_dir(root.join("B")).unwrap();
    let target = root.join("A/Note.md");
    fs::write(&target, "# Original").unwrap();
    fs::write(root.join("B/Note.md"), "# Other").unwrap();
    fs::write(
        from.join("Index.md"),
        "[[Note]] ![[../Note]] [ref](../Note.md)",
    )
    .unwrap();
    let index = move_and_reindex(&root, &from, &to);
    let source = to.join("Index.md");
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "[[A/Note]] ![[../../A/Note]] [ref](../../A/Note.md)"
    );
    assert_eq!(
        index.resolve_embed(&root, &source, "../../A/Note"),
        WikiResult::Found(&target)
    );
    assert_eq!(index.backlinks(&target).unwrap()[&source].len(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn wiki_relocation_counts_preview_only_names_without_rewriting_those_files() {
    let root = sample_folder("wiki-preview-only");
    fs::create_dir(root.join("A")).unwrap();
    let source = root.join("A/Index.md");
    let from = root.join("A/Draft.md");
    let to = root.join("A/Plan.md");
    let other = root.join("Plan.mkdn");
    fs::write(&source, "![[Draft]] [[Draft]]").unwrap();
    fs::write(&other, "[[Draft]]").unwrap();
    fs::write(&from, "# Title").unwrap();
    let index = move_and_reindex(&root, &from, &to);
    assert_eq!(fs::read_to_string(&other).unwrap(), "[[Draft]]");
    assert_eq!(fs::read_to_string(&source).unwrap(), "![[A/Plan]] [[Plan]]");
    assert_eq!(
        index.resolve_embed(&root, &source, "A/Plan"),
        WikiResult::Found(&to)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn wiki_relocation_counts_excluded_directory_names_without_editing_their_notes() {
    for excluded in ["target", "node_modules"] {
        let root = sample_folder(&format!("wiki-excluded-{excluded}"));
        let nested = root.join("project").join(excluded);
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(root.join("A")).unwrap();
        let source = root.join("A/Index.md");
        let from = root.join("A/Draft.md");
        let to = root.join("A/Plan.md");
        let other = nested.join("Plan.md");
        fs::write(&from, "# Draft").unwrap();
        fs::write(&other, "[[Draft]]").unwrap();
        fs::write(&source, "![[Draft]] [[Draft]]").unwrap();
        let (_, report) = plan_links(
            &root,
            &from,
            &to,
            false,
            |_| true,
            |path| {
                assert!(!path.starts_with(&nested), "不应读取 {}", path.display());
                disk_note(path)
            },
        );
        assert!(report.complete());
        assert!(report.ignored >= 1);
        let index = move_and_reindex(&root, &from, &to);
        assert_eq!(fs::read_to_string(&other).unwrap(), "[[Draft]]");
        assert!(matches!(
            index.resolve_embed(&root, &source, "Plan"),
            WikiResult::Ambiguous(_)
        ));
        assert_eq!(fs::read_to_string(&source).unwrap(), "![[A/Plan]] [[Plan]]");
        assert_eq!(
            index.resolve_embed(&root, &source, "A/Plan"),
            WikiResult::Found(&to)
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn wiki_relocation_distinguishes_attachments_from_notes_with_dotted_names() {
    let root = sample_folder("wiki-attachment");
    let source = root.join("Index.md");
    let old = root.join("pic.png.md");
    let new = root.join("Plan.v2.md");
    fs::write(&source, "![[pic.png|200]] ![[pic.png.md]] [[pic.png]]").unwrap();
    fs::write(&old, "# Note").unwrap();
    fs::write(root.join("pic.png"), b"attachment").unwrap();
    let index = move_and_reindex(&root, &old, &new);
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        "![[pic.png|200]] ![[Plan.v2.md]] [[Plan.v2]]"
    );
    assert_eq!(
        index.resolve_embed(&root, &source, "Plan.v2.md"),
        WikiResult::Found(&new)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn url_fragments_and_escapes_are_distinct_from_filename_punctuation() {
    let dir = sample_folder("note-link-escapes");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let source = root.join("A.md");
    let target = root.join("notes/章 节#.md");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(&target, "# 中文标题").unwrap();
    std::fs::write(&source, "[# 标题](#标题) [**中文**](./notes/章%20节%23.md#中文标题) [外链](https://example.org) ![附件](./notes/章%20节%23.md)\n[[../outside]]").unwrap();
    let index = update(&root, None, Changes::All);
    let backlinks = &index.backlinks(&target).unwrap()[&source];
    assert_eq!(backlinks.len(), 1);
    assert_eq!(backlinks[0].label, "中文");
    assert!(index.backlinks(&source).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn wiki_links_in_the_original_and_its_copy_use_the_nearest_directory() {
    let dir = sample_folder("note-link-nearest");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let copy = root.join("Export/Notebook");
    let source = root.join("Thoughts/from.md");
    let target = root.join("Topics/same.md");
    let copied_source = copy.join("Thoughts/from.md");
    let copied_target = copy.join("Topics/same.md");
    let same_directory = root.join("Thoughts/same.md");
    for note in [&source, &target, &copied_source, &copied_target] {
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    }
    for note in [&source, &copied_source] {
        std::fs::write(note, "[[same]] [[same.md]]").unwrap();
    }
    for note in [&target, &copied_target] {
        std::fs::write(note, "# Note").unwrap();
    }

    let index = update(&root, None, Changes::All);
    assert_eq!(
        index.resolve_wiki(&root, &source, "same"),
        WikiResult::Found(&target)
    );
    assert_eq!(
        index.resolve_wiki(&root, &copied_source, "same"),
        WikiResult::Found(&copied_target)
    );
    assert_eq!(
        index.resolve_wiki(&root, &source, "Export/Notebook/Topics/same"),
        WikiResult::Found(&copied_target)
    );
    assert_eq!(
        index.resolve_wiki(&root, &copied_source, "../Topics/same"),
        WikiResult::Found(&copied_target)
    );
    assert_eq!(index.backlinks(&target).unwrap()[&source].len(), 2);
    assert_eq!(
        index.backlinks(&copied_target).unwrap()[&copied_source].len(),
        2
    );

    std::fs::write(&same_directory, "# Nearer note").unwrap();
    let updated = update(
        &root,
        Some(&index),
        Changes::Paths([same_directory.clone()].into()),
    );
    assert_eq!(
        updated.resolve_wiki(&root, &source, "same"),
        WikiResult::Found(&same_directory)
    );
    assert_eq!(
        updated.backlinks(&same_directory).unwrap()[&source].len(),
        2
    );
    assert!(updated.backlinks(&target).is_none());
    assert_eq!(
        updated.backlinks(&copied_target).unwrap()[&copied_source].len(),
        2
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn wiki_path_rebinds_when_an_equally_near_duplicate_appears_and_disappears() {
    let dir = sample_folder("note-link-ambiguity");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let notes = root.join("notes");
    let source = root.join("from.md");
    let original = root.join("archive/same.md");
    let duplicate = notes.join("same.md");
    std::fs::create_dir_all(original.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(&original, "# Note").unwrap();
    std::fs::write(
        &source,
        "[[same]] [[notes/same#Note]] [website](https://example.org)",
    )
    .unwrap();
    let first = update(&root, None, Changes::All);
    assert_eq!(
        first.resolve_wiki(&root, &source, "same"),
        WikiResult::Found(&original)
    );
    std::fs::write(&duplicate, "# Note").unwrap();
    let second = update(
        &root,
        Some(&first),
        Changes::Paths([duplicate.clone()].into()),
    );
    assert!(matches!(
        second.resolve_wiki(&root, &source, "same"),
        WikiResult::Ambiguous(paths) if paths.len() == 2
    ));
    assert_eq!(
        second.resolve_wiki(&root, &source, "./archive/same"),
        WikiResult::Found(&original)
    );
    assert!(second.backlinks(&original).is_none());
    assert_eq!(second.backlinks(&duplicate).unwrap()[&source].len(), 1);
    std::fs::remove_dir_all(&notes).unwrap();
    let third = update(&root, Some(&second), Changes::Paths([notes].into()));
    assert_eq!(
        third.resolve_wiki(&root, &source, "same"),
        WikiResult::Found(&original)
    );
    assert!(third.backlinks(&duplicate).is_none());
    assert_eq!(third.backlinks(&original).unwrap()[&source].len(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn attachment_changes_skip_relinking_but_directory_replacements_are_indexed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let image = root.join("cover.png");
    fs::write(root.join("article.md"), "[[nested]]").unwrap();
    fs::write(&image, "png").unwrap();
    let first = update(root, None, Changes::All);
    let refresh = |old| update(root, Some(old), Changes::Paths([image.clone()].into()));
    assert!(Arc::ptr_eq(&first, &refresh(&first)));
    fs::remove_file(&image).unwrap();
    assert!(Arc::ptr_eq(&first, &refresh(&first)));
    fs::create_dir(&image).unwrap();
    let note = image.join("nested.md");
    fs::write(&note, "hello").unwrap();
    let second = refresh(&first);
    assert!(second.backlinks(&note).is_some());
    fs::remove_dir_all(&image).unwrap();
    let third = refresh(&second);
    assert!(!third.has_note(&note));
    assert!(third.backlinks(&note).is_none());
}

#[test]
fn right_sidebar_counts_distinct_notes_and_refreshes_metadata_only_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("notes.md");
    fs::write(&path,"---\ntags: [topic, 中文/子项]\nproject: Alpha\n---\n# Title\n\n#topic #中文/子项 #123 `#ignored`\n\n```\n#ignored\n```\n").unwrap();
    fs::write(root.join("second.md"), "#topic\n").unwrap();
    let first = update(root, None, Changes::All);
    assert_eq!(
        first.tags,
        BTreeMap::from([("topic".into(), 2), ("中文/子项".into(), 1)])
    );
    assert_eq!(first.keys["project"], 1);
    fs::write(&path, "---\nstatus: Done\n---\n#new").unwrap();
    let next = update(root, Some(&first), Changes::Paths([path].into()));
    assert_eq!(next.tags["topic"], 1);
    assert_eq!(next.tags["new"], 1);
    assert!(!next.keys.contains_key("project"));
    assert_eq!(next.keys["status"], 1);
}
