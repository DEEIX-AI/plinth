//! 经连接串起工作区、文档与 Git。默认使用内存管道，真实 SSH 测试需指定隔离的主机。
use std::os::unix::ffi::OsStrExt;
use std::sync::mpsc;
use std::time::Instant;

use plinth_backend::{fs, virtual_path};
use plinth_core::{EditKind, Lines, Selection, edit};
use ropey::Rope;

use super::*;
use crate::git::{Change, Git, LogQuery};
use crate::shell::Cancel;
use crate::test_util::{loopback, scratch};
use crate::{Changes, Document, DocumentId, FileIndex, ProjectSearch, Query, Watcher, Workspace};

fn workspace(name: &str) -> (Target, PathBuf) {
    workspace_at(name, &scratch(name))
}

fn workspace_at(name: &str, dir: &Path) -> (Target, PathBuf) {
    for (name, run) in plinth_search::host::COMMANDS {
        remote::register_builtin(name, run);
    }
    let target = loopback(name);
    let root = virtual_path(&target, dir.as_os_str().as_bytes());
    (target, root)
}

#[test]
fn servers_are_selected_by_name_and_snapshotted_before_deployment() {
    let dir = scratch("manifest");
    assert_eq!(
        Client::from_dir(&dir).err().unwrap().kind(),
        io::ErrorKind::NotFound
    );
    let file = dir.join("plinth-server-Linux-aarch64");
    std::fs::write(&file, []).unwrap();
    assert_eq!(
        Client::from_dir(&dir).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
    std::fs::write(&file, b"abc").unwrap();
    std::fs::write(dir.join("plinth-server-unknown"), b"unknown").unwrap();
    let client = Client::from_dir(&dir).unwrap();
    assert_eq!(client.deploy.programs.len(), 1);
    let program = &client.deploy.programs[0];
    std::fs::write(&file, b"changed").unwrap();
    assert_eq!(
        program.digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!((program.fetch)().unwrap(), b"abc");
    let target = Target::new("unused").unwrap();
    let cancel = Abort::default();
    cancel.abort();
    assert!(matches!(
        client.open(&target, "~", &cancel, &|_| panic!()),
        Err(ConnectError::Aborted)
    ));
}

fn search(root: &Path, query: Query, dirty: Vec<(PathBuf, Rope)>) -> ProjectSearch {
    let mut search = ProjectSearch::default();
    search.start(root, &query, dirty, || {});
    search.wait();
    assert_eq!(search.error(), None);
    search
}

fn wait_index(index: &mut FileIndex) {
    let stop = Instant::now() + Duration::from_secs(5);
    while !index.is_ready() {
        assert!(Instant::now() < stop);
        index.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_disconnect_does_not_publish_an_empty_file_index() {
    let (target, root) = workspace("lost-host");
    let note = root.join("kept.txt");
    fs::write(&note, "text").unwrap();
    let mut index = FileIndex::collect_now(&root);
    assert!(!index.remote_failed());
    disconnect(&target);
    index.refresh();
    wait_index(&mut index);
    assert!(index.remote_failed());
    assert!(index.position_of(&note).is_some());
    let again = loopback("lost-host");
    index.refresh();
    wait_index(&mut index);
    assert!(!index.remote_failed());
    assert!(index.position_of(&note).is_some());
    disconnect(&again);
}

fn index_and_search(root: &Path) {
    let dir = root.join("notes 目录");
    fs::create_dir(&dir).unwrap();
    let note = dir.join("draft.md");
    let latest = dir.join("最新 记录.md");
    fs::write(&note, "磁盘上的文字\n").unwrap();
    fs::write(&latest, "原文\n").unwrap();
    fs::write(root.join("外部.md"), "🚲 最新\n").unwrap();
    fs::write(root.join("skip.txt"), "最新\n").unwrap();
    let mut tree = Workspace::open(root).unwrap();
    let i = tree.rows().iter().position(|row| row.path == dir).unwrap();
    assert!(!tree.expand_recursively(i));
    assert!(tree.rows().iter().any(|row| row.path == note));
    let mut index = FileIndex::collect_now(root);
    assert!(index.position_of(&note).is_some());
    let moved = dir.join("new note.md");
    assert_eq!(
        fs::rename_no_replace(&note, &latest).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(&latest).unwrap(), "原文\n");
    fs::rename_no_replace(&note, &moved).unwrap();
    index.apply(Changes {
        paths: vec![note.clone(), moved.clone()],
        rescan: false,
    });
    wait_index(&mut index);
    assert!(index.position_of(&note).is_none());
    assert!(index.position_of(&moved).is_some());

    let query = Query {
        text: "最新".into(),
        include: "*.md".into(),
        ..Query::default()
    };
    let dirty = vec![(moved.clone(), Rope::from_str("编辑器中最新内容"))];
    let mut found = search(root, query.clone(), dirty.clone());
    assert!(!found.remote_failed());
    assert_eq!(found.results.len(), 2, "{:?}", found.results);
    let hit = found.results.iter().find(|f| f.path == moved).unwrap();
    assert_eq!(hit.matches[0].cols, 4..6);
    assert_eq!(
        found
            .results
            .iter()
            .find(|f| f.path == root.join("外部.md"))
            .unwrap()
            .matches[0]
            .cols,
        2..4
    );
    found.refresh_files([(moved.clone(), None)]);
    found.wait();
    assert_eq!(found.results.len(), 1);
    let by_name = search(
        root,
        Query {
            file_names: true,
            ..query.clone()
        },
        vec![],
    );
    assert_eq!(by_name.results.len(), 1);
    assert_eq!(by_name.results[0].path, latest);
    let both = search(
        root,
        Query {
            hybrid: true,
            ..query.clone()
        },
        dirty,
    );
    assert_eq!(both.results.len(), 3);
    let excluded = search(
        root,
        Query {
            workspace_exclude: vec!["notes 目录".into()],
            hybrid: true,
            ..query
        },
        vec![],
    );
    assert_eq!(excluded.results.len(), 1);
}

#[test]
fn properties_search_uses_the_opened_text_locally_and_over_the_connection() {
    let local = scratch("properties-search");
    let (target, remote) = workspace_at("properties-search", &local);
    // 同一份文件。转义保留原样，直接写入的中文仍按字符计列、按字节高亮。
    let text = "title=\\u4E2D\\u6587 END\r\nname=中文 END\r\n";
    let name = "messages.properties";
    fs::write(local.join(name), text).unwrap();
    for root in [&local, &remote] {
        let path = root.join(name);
        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        assert_eq!(doc.text().rope().unwrap().to_string(), text);
        for (needle, expected) in [
            ("中文", vec![(1, 5..7)]),
            (r"\u4E2D", vec![(0, 6..12)]),
            ("END", vec![(0, 19..22), (1, 8..11)]),
        ] {
            let query = Query {
                text: needle.into(),
                ..Query::default()
            };
            let found = search(root, query.clone(), vec![]);
            assert!(!found.remote_failed());
            assert_eq!(found.results.len(), 1, "{path:?} {needle}");
            let file = &found.results[0];
            assert_eq!(file.path, path);
            assert!(!file.lossy);
            let actual: Vec<_> = file
                .matches
                .iter()
                .map(|m| (m.line, m.cols.clone()))
                .collect();
            assert_eq!(actual, expected, "{path:?} {needle}");
            for m in &file.matches {
                assert_eq!(&m.preview[m.highlight.clone()], needle);
            }
            if needle == "END" {
                let count =
                    crate::replace_in_document(&mut doc, &query, "done", &file.matches).unwrap();
                assert_eq!(count, 2);
                assert_eq!(
                    doc.text().rope().unwrap().to_string(),
                    text.replace("END", "done")
                );
            }
        }
    }
    disconnect(&target);
}

#[test]
fn large_gb18030_search_agrees_with_the_opened_document_on_both_hosts() {
    let local = scratch("large-gb18030");
    let (target, remote) = workspace_at("large-gb18030", &local);
    let path = local.join("large.txt");
    let line = "模型表文件😀中文名称";
    let (encoded, _, damaged) = encoding_rs::GB18030.encode(line);
    assert!(!damaged);
    let mut bytes = vec![b'a'; 128 << 10];
    bytes.push(b'\n');
    bytes.extend_from_slice(&encoded);
    bytes.extend_from_slice(b"\r\n");
    bytes.resize(crate::LARGE_FILE as usize + 1, b' ');
    fs::write(&path, bytes).unwrap();
    let doc = Document::open(DocumentId(1), path).unwrap();
    assert_eq!(doc.text().line_content(1).slice().to_string(), line);
    let q = Query {
        text: "中文名称".into(),
        ..Query::default()
    };
    for root in [&remote, &local] {
        let found = search(root, q.clone(), vec![]);
        assert!(!found.remote_failed());
        assert_eq!(found.total(), 1, "{root:?}");
        assert!(!found.results[0].lossy);
        let hit = &found.results[0].matches[0];
        assert_eq!((hit.line, hit.cols.clone()), (1, 6..10));
        assert_eq!(&hit.preview[hit.highlight.clone()], q.text);
    }
    disconnect(&target);
}

#[test]
fn remote_search_uses_unsaved_text_and_index_receives_renames() {
    let (target, root) = workspace("connected-search");
    index_and_search(&root);
    disconnect(&target);
    let result = search(
        &root,
        Query {
            text: "最新".into(),
            ..Query::default()
        },
        vec![],
    );
    assert!(result.remote_failed());
}

fn prepend(doc: &mut Document, text: &str) {
    doc.apply(edit::replace_selection(
        doc.text().rope().unwrap(),
        Selection::point(0),
        text,
        EditKind::Other,
    ));
}

#[test]
fn external_changes_remote_copy_refuses_a_name_taken_during_upload() {
    let dir = scratch("remote-conflict-copy");
    let (target, root) = workspace_at("remote-conflict-copy", &dir);
    let copy = root.join("note.conflict.md");
    let local = dir.join("note.conflict.md");
    let competing = |_: &Path| std::fs::write(&local, b"competitor");
    let options = fs::SaveOptions {
        create_new: true,
        before_publish: Some(&competing),
        ..Default::default()
    };
    let result = fs::save(&copy, &options, |out| out.write_all(b"draft"));
    disconnect(&target);
    assert_eq!(std::fs::read(&local).unwrap(), b"competitor");
    assert!(
        matches!(result, Err(fs::SaveError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists)
    );
}

#[test]
fn background_save_keeps_new_edits_and_detects_an_intervening_write() {
    let (target, root) = workspace("save-jobs");
    let path = root.join("note.md");
    fs::write(&path, "原文").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    prepend(&mut doc, "第一");
    let job = doc.begin_save().unwrap().unwrap();
    prepend(&mut doc, "第二");
    doc.finish_save(job.run()).unwrap();
    assert!(doc.is_dirty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "第一原文");
    doc.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "第二第一原文");
    prepend(&mut doc, "第三");
    let job = doc.begin_save().unwrap().unwrap();
    fs::write(&path, "外部修改").unwrap();
    assert!(doc.finish_save(job.run()).is_err());
    assert!(doc.in_conflict());
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部修改");
    disconnect(&target);
}

#[test]
fn a_background_save_finishing_after_undo_marks_only_the_merged_version_saved() {
    use crate::{AutoMergeOutcome, Command, DiskChange};

    let (target, root) = workspace("undo-save-job");
    let path = root.join("note.md");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    prepend(&mut doc, "local ");
    fs::write(&path, "one\ntwo\nexternal three\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(doc.try_auto_merge_disk().unwrap(), AutoMergeOutcome::Merged);

    let job = doc.begin_save().unwrap().unwrap();
    doc.execute(Command::Undo, 10, 4);
    doc.finish_save(job.run()).unwrap();
    assert!(doc.is_dirty() && doc.in_conflict());
    assert!(doc.begin_save().is_err());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "local one\ntwo\nexternal three\n"
    );
    doc.execute(Command::Redo, 10, 4);
    assert!(!doc.is_dirty() && !doc.in_conflict());
    assert!(doc.can_save_quietly());
    disconnect(&target);
}

#[test]
fn large_remote_document_keeps_a_stable_snapshot() {
    let (target, root) = workspace("original");
    let file = root.join("large.md");
    let content = "abcdefghijklmno\n".repeat((crate::LARGE_FILE / 16 + 2) as usize);
    fs::write(&file, &content).unwrap();
    let mut doc = Document::open(DocumentId(1), file.clone()).unwrap();
    assert!(doc.is_large());
    fs::write(&file, "external").unwrap();
    assert!(doc.save().is_err());
    assert_eq!(fs::read(&file).unwrap(), b"external");
    disconnect(&target);
    assert_eq!(doc.text_range(0, 7).unwrap(), "abcdefg");
}

fn git_roundtrip(root: &Path) {
    let git = Git::remote();
    let cancel = Cancel::default();
    git.init(root).unwrap();
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        let exec = Exec::new("git")
            .arg("config")
            .arg("--local")
            .arg(key)
            .arg(value);
        let out = remote::exec(root, &exec, &|| false).unwrap();
        assert_eq!(out.code, Some(0));
    }
    let path = root.join("笔记 01.md");
    fs::write(&path, "一\n").unwrap();
    let paths = std::slice::from_ref(&path);
    git.stage(root, paths).unwrap();
    assert_eq!(
        git.index_content(root, &path, &cancel).unwrap().unwrap(),
        "一\n".as_bytes()
    );
    git.commit(root, "test: first note", false).unwrap();
    fs::write(&path, "二\n").unwrap();
    git.stage(root, paths).unwrap();
    assert_eq!(
        git.status(root, &cancel)
            .unwrap()
            .entries
            .iter()
            .find(|e| e.path == path)
            .unwrap()
            .staged,
        Some(Change::Modified)
    );
    git.unstage(root, paths).unwrap();
    assert_eq!(
        git.index_content(root, &path, &cancel).unwrap(),
        git.head_content(root, &path, &cancel).unwrap()
    );
    assert_eq!(
        git.log_stream(root, &LogQuery::default())
            .unwrap()
            .next(5)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn git_does_not_require_a_local_executable_for_remote_repositories() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let (target, root) = workspace("git-headless");
    git_roundtrip(&root);
    disconnect(&target);
    assert!(Git::remote().status(&root, &Cancel::default()).is_err());
}

/// 在隔离的 Unix 测试主机上运行。仅删除本测试新建的目录，服务部署目录留给下次连接。
#[test]
#[ignore = "需要 PLINTH_TEST_SSH_TARGET 和 PLINTH_SERVER_DIR"]
fn openssh_workspace() {
    let target = Target::new(&std::env::var("PLINTH_TEST_SSH_TARGET").unwrap()).unwrap();
    let mut client =
        Client::from_dir(Path::new(&std::env::var_os("PLINTH_SERVER_DIR").unwrap())).unwrap();
    client.deploy.dir = "~/.plinth-test-server".into();
    let abort = Abort::default();
    let Resolved::Folder(home) = client.open(&target, "~", &abort, &|_| {}).unwrap() else {
        panic!()
    };
    let name = format!("plinth test-{}", std::process::id());
    let root = home.join(&name);
    fs::create_dir(&root).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_all(&self.0);
        }
    }
    let cleanup = Cleanup(root.clone());
    assert_eq!(
        client
            .open(&target, &name, &abort, &|_| panic!("reused connection"))
            .unwrap(),
        Resolved::Folder(root.clone())
    );
    let (tx, rx) = mpsc::channel();
    let watcher = Watcher::start(&root, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let wait = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    wait();
    assert!(watcher.reliable() && watcher.take().rescan);
    let note = root.join("watch.md");
    fs::write(&note, "test").unwrap();
    wait();
    let events = watcher.take();
    assert!(events.rescan || events.paths.contains(&note), "{events:?}");
    drop(watcher);
    assert_eq!(
        resolve(&target, &format!("{name}/watch.md"), &abort).unwrap(),
        Resolved::File(note)
    );
    assert!(
        matches!(resolve(&target,&format!("{name}/gone"),&abort).unwrap(),Resolved::Missing{nearest,..} if nearest==root)
    );
    index_and_search(&root);
    git_roundtrip(&root);
    drop(cleanup);
    disconnect(&target);
}

#[test]
fn remote_commit_recreate_requires_the_original_parent_and_keeps_the_draft() {
    let dir = scratch("recreate-parent");
    let (target, root) = workspace_at("recreate-parent", &dir);
    let local = dir.join("folder/note.md");
    std::fs::create_dir(dir.join("folder")).unwrap();
    std::fs::write(&local, b"original").unwrap();
    let path = root.join("folder/note.md");
    let mut doc = Document::open(DocumentId(1), path).unwrap();
    prepend(&mut doc, "draft ");
    std::fs::remove_file(&local).unwrap();
    doc.check_disk();
    let job = doc.recreate().unwrap().unwrap();
    std::fs::remove_dir(dir.join("folder")).unwrap();
    let result = doc.finish_save(job.run());
    assert!(!dir.join("folder").exists());
    assert!(result.is_err() && doc.is_dirty());
    assert_eq!(doc.text_range(0, 14).unwrap(), "draft original");
    std::fs::create_dir(dir.join("folder")).unwrap();
    let job = doc.recreate().unwrap().unwrap();
    std::fs::write(&local, b"new owner").unwrap();
    assert!(doc.finish_save(job.run()).is_err());
    assert_eq!(std::fs::read(&local).unwrap(), b"new owner");
    assert!(doc.is_dirty() && doc.in_conflict());
    disconnect(&target);
}

#[test]
fn remote_commit_recreate_accepts_a_confirmed_missing_file_once() {
    let dir = scratch("recreate-once");
    let (target, root) = workspace_at("recreate-once", &dir);
    let local = dir.join("note.md");
    std::fs::write(&local, b"original").unwrap();
    let mut doc = Document::open(DocumentId(1), root.join("note.md")).unwrap();
    prepend(&mut doc, "draft ");
    std::fs::remove_file(&local).unwrap();
    doc.check_disk();
    let job = doc.recreate().unwrap().unwrap();
    doc.finish_save(job.run()).unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), b"draft original");
    assert!(!doc.is_dirty() && !doc.is_deleted_on_disk());
    assert!(doc.recreate().is_err());
    disconnect(&target);
}

#[test]
fn remote_commit_interrupted_save_keeps_the_unsaved_document() {
    let dir = scratch("interrupted-save");
    let (target, root) = workspace_at("interrupted-save", &dir);
    let local = dir.join("note.md");
    std::fs::write(&local, b"original").unwrap();
    let mut doc = Document::open(DocumentId(1), root.join("note.md")).unwrap();
    prepend(&mut doc, "draft ");
    let job = doc.begin_save().unwrap().unwrap();
    disconnect(&target);
    assert!(doc.finish_save(job.run()).is_err());
    assert!(doc.is_dirty());
    assert_eq!(doc.text_range(0, 14).unwrap(), "draft original");
    assert_eq!(std::fs::read(&local).unwrap(), b"original");
}
