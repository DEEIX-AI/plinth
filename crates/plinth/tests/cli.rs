//! Exercise the shipped executable with an isolated workspace, state and desktop listener.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn isolated_cli(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_plinth"));
    for layer in ["CONFIG", "STATE", "CACHE", "LOGS", "RUNTIME", "LOCK"] {
        command.env_remove(format!("PLINTH_{layer}_DIR"));
    }
    command
        .current_dir(dir)
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("PLINTH_DATA_ROOT", dir.join(".data"))
        .env_remove("PLINTH_CONFIG_PATH")
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("DESKTOP_STARTUP_ID");
    command
}

fn run(dir: &Path, args: &[&str], success: bool) -> Output {
    let out = isolated_cli(dir).args(args).output().unwrap();
    assert_eq!(out.status.success(), success, "{args:?} {out:?}");
    out
}

#[test]
fn move_rewrites_backlinks_and_outgoing_links_without_touching_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("Old.md"), "[ref](ref.md)\n").unwrap();
    let original = "[[Old#Section|Alias]] [text](Old.md) `[[Old]]`\r\n";
    fs::write(root.join("ref.md"), original).unwrap();
    run(root, &["mv", "--dry-run", "Old.md", "archive/New.md"], true);
    assert!(!root.join("archive").exists());
    assert_eq!(fs::read_to_string(root.join("ref.md")).unwrap(), original);
    assert!(!root.join(".plinth").exists());
    let metadata = root.join(".plinth");
    fs::create_dir(&metadata).unwrap();
    fs::write(
        metadata.join("config.json"),
        r#"{"attribution":{"enabled":true}}"#,
    )
    .unwrap();
    let legacy = ["history", "cache/baselines", "attribution"];
    for path in legacy {
        fs::create_dir_all(metadata.join(path)).unwrap();
        fs::write(metadata.join(path).join("old.md"), original).unwrap();
    }
    run(
        root,
        &["--launcher", "mv", "Old.md", "archive/New.md"],
        true,
    );
    assert!(!root.join("Old.md").exists());
    assert_eq!(
        fs::read_to_string(root.join("archive/New.md")).unwrap(),
        "[ref](../ref.md)\n"
    );
    let changed = fs::read_to_string(root.join("ref.md")).unwrap();
    assert!(
        changed.contains("New#Section|Alias]] [text](archive/New.md) `[[Old]]`\r\n"),
        "{changed:?}"
    );
    for path in legacy {
        assert_eq!(
            fs::read_to_string(metadata.join(path).join("old.md")).unwrap(),
            original
        );
        assert_eq!(fs::read_dir(metadata.join(path)).unwrap().count(), 1);
    }
}

#[test]
fn move_refuses_overwrites_metadata_and_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("note.md"), "original").unwrap();
    fs::write(root.join("taken.md"), "keep").unwrap();
    for dst in [
        "taken.md",
        ".plinth/config.json",
        "../escape.md",
        ".git/config",
    ] {
        run(root, &["mv", "note.md", dst], false);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("..", root.join("outside")).unwrap();
        run(root, &["mv", "note.md", "outside/escaped.md"], false);
    }
    assert_eq!(
        fs::read_to_string(root.join("note.md")).unwrap(),
        "original"
    );
    assert_eq!(fs::read_to_string(root.join("taken.md")).unwrap(), "keep");
    assert!(!root.join(".plinth").exists());
}

#[test]
fn diagnostics_and_registry_do_not_create_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert_eq!(
        Path::new(
            String::from_utf8(run(root, &["config", "path"], true).stdout)
                .unwrap()
                .trim()
        ),
        root.join(".data").join("config").join("config.json")
    );
    let version = run(root, &["version"], true);
    assert_eq!(version.stdout, run(root, &["--version"], true).stdout);
    assert!(
        String::from_utf8(version.stdout)
            .unwrap()
            .starts_with("plinth ")
    );
    let help = String::from_utf8(run(root, &["help"], true).stdout).unwrap();
    assert!(help.contains("plinth mv") && !help.contains("hook"));
    assert!(help.contains("plinth config inspect-workspace"));
    assert!(run(root, &["workspaces"], true).stdout.is_empty());
    run(root, &["workspaces", "unknown"], false);
    run(root, &["open", "missing.md"], false);
    assert!(!root.join(".data/state/workspaces.json").exists());
    assert!(!root.join(".plinth").exists());
}

#[test]
fn inspect_workspace_counts_only_metadata_without_opening_a_window_or_writing_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let command = ["config", "inspect-workspace"];
    let empty = run(root, &command, true);
    assert!(
        String::from_utf8(empty.stdout)
            .unwrap()
            .contains("total\t0\t0")
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);

    let metadata = root.join(".plinth");
    let files = [
        ("config.json", "abc"),
        (".gitignore", "custom"),
        ("history/objects/12/34.txt", "old"),
        ("history/events/id.jsonl", "log"),
        ("attribution/user.json", "mark"),
        ("cache/baselines/note.txt", "baseline"),
        ("config.json.bak", "backup"),
        ("assets/private.png", "picture"),
    ];
    for (name, bytes) in files {
        let file = metadata.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }
    fs::write(root.join("outside.md"), "ignored").unwrap();
    let out = run(root, &["--launcher", "config", "inspect-workspace"], true);
    let report = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "kind\tfiles\tbytes",
            "settings\t2\t9",
            "history\t2\t6",
            "attribution\t1\t4",
            "baselines\t1\t8",
            "backups\t1\t6",
            "assets\t1\t7",
            "other\t0\t0",
            "total\t8\t40",
        ]
    );
    assert!(
        !String::from_utf8(out.stderr)
            .unwrap()
            .contains("private.png")
    );
    for (name, bytes) in files {
        assert_eq!(fs::read_to_string(metadata.join(name)).unwrap(), bytes);
    }
    assert!(!root.join(".data").exists());
    run(root, &["config", "inspect-workspace", "extra"], false);
}

#[test]
fn inspect_workspace_reports_partial_counts_at_the_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let metadata = dir.path().join(".plinth");
    let deep = metadata.join("a/".repeat(33));
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("file"), "hidden").unwrap();
    fs::write(metadata.join("config.json"), "ok").unwrap();
    let out = run(dir.path(), &["config", "inspect-workspace"], false);
    assert_eq!(out.status.code(), Some(2));
    assert!(!out.stderr.is_empty());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("total\t1\t2")
    );
    assert!(!metadata.join(".gitignore").exists());
}

#[cfg(unix)]
#[test]
fn inspect_workspace_skips_links_even_for_the_metadata_directory() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let metadata = root.join(".plinth");
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("note"), "private").unwrap();
    symlink(&outside, &metadata).unwrap();
    let command = ["config", "inspect-workspace"];
    let out = run(root, &command, false);
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("total\t0\t0")
    );
    fs::remove_file(&metadata).unwrap();
    fs::create_dir(&metadata).unwrap();
    symlink(&outside, metadata.join("history")).unwrap();
    symlink(outside.join("note"), metadata.join("config.json")).unwrap();
    fs::hard_link(outside.join("note"), metadata.join("config.json.bak")).unwrap();
    let out = run(root, &command, false);
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("total\t0\t0")
    );
    assert!(!out.stderr.is_empty());
    assert!(!root.join(".data").exists());
}

#[cfg(unix)]
#[test]
fn open_and_workspace_switch_reach_the_desktop_listener() {
    use std::io::{Read, Write};
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
    let project = root.join("My Notes");
    fs::create_dir(&project).unwrap();
    let note = project.join("笔记.md");
    fs::write(&note, "one\ntwo\n").unwrap();
    let state = root.join(".data/state");
    fs::create_dir_all(&state).unwrap();
    let registry = format!(
        r#"{{"version":1,"active":"w1","workspaces":[{{"id":"w1","name":"Notes","path":"{}"}},{{"id":"w2","name":"Notes","path":"/nonexistent"}},{{"id":"w3","name":"笔记本","path":"{}"}}]}}"#,
        project.display(),
        root.display()
    );
    fs::write(state.join("workspaces.json"), &registry).unwrap();
    let list = String::from_utf8(run(root, &["workspaces"], true).stdout).unwrap();
    assert!(list.contains("*\tw1\tNotes\t") && list.contains("w2"));
    run(root, &["workspaces", "Notes"], false);
    let root_target = root.to_path_buf();
    let runtime = root.join(".data/runtime");
    fs::create_dir(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let listener = UnixListener::bind(runtime.join("plinth-app.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    for (args, path, position) in [
        (vec!["open", "My Notes/笔记.md:2:3"], &note, "1\x002\0"),
        (vec!["workspaces", "w1"], &project, "\0\0"),
        (vec!["workspaces", "笔记本"], &root_target, "\0\0"),
    ] {
        let handle = std::thread::scope(|scope| {
            let output = scope.spawn(|| run(root, &args, true));
            let start = std::time::Instant::now();
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed().as_secs() < 20 =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(e) => panic!("desktop listener: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).unwrap();
            stream.write_all(b"ok\n").unwrap();
            output.join().unwrap();
            bytes
        });
        #[allow(clippy::disallowed_methods, reason = "only tests Unix socket paths")]
        let path = std::fs::canonicalize(path).unwrap();
        assert_eq!(
            handle,
            format!("plinth-open 1\n{}\0{position}", path.display()).as_bytes()
        );
    }
    assert_eq!(
        fs::read_to_string(state.join("workspaces.json")).unwrap(),
        registry
    );
}

#[cfg(unix)]
#[test]
fn absolute_moves_reject_symlinks_even_under_an_aliased_root() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    let alias = dir.path().join("alias");
    fs::create_dir(&root).unwrap();
    symlink(&root, &alias).unwrap();
    fs::write(root.join("real.md"), "original").unwrap();
    symlink("real.md", root.join("shortcut.md")).unwrap();
    fs::create_dir(root.join("actual")).unwrap();
    symlink("actual", root.join("folder")).unwrap();
    for (src, dst) in [
        ("shortcut.md", "new.md"),
        ("real.md", "folder/new.md"),
        ("real.md", "actual/../new.md"),
    ] {
        let from = alias.join(src);
        let to = alias.join(dst);
        run(
            &root,
            &["mv", from.to_str().unwrap(), to.to_str().unwrap()],
            false,
        );
    }
    assert_eq!(
        fs::read_to_string(root.join("real.md")).unwrap(),
        "original"
    );
    assert!(root.join("shortcut.md").is_symlink());
    assert!(!root.join("actual/new.md").exists());
    // A spelling of the root such as /tmp on macOS is harmless by itself.
    let source = alias.join("real.md");
    run(
        &root,
        &["mv", source.to_str().unwrap(), "actual/new.md"],
        true,
    );
    assert!(root.join("actual/new.md").is_file());
}

#[test]
fn move_disambiguates_old_and_new_wiki_names() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for sub in ["A", "B", "C"] {
        fs::create_dir(root.join(sub)).unwrap();
    }
    for file in ["A/Old.md", "B/Old.md", "A/New.md"] {
        fs::write(root.join(file), "note").unwrap();
    }
    fs::write(
        root.join("A/link.md"),
        "[[Old]] ![[Old.md#s|alias]] [[New]] ![[A/Old.md#s|alias]]",
    )
    .unwrap();
    fs::write(root.join("B/link.md"), "[[Old|B]] [[Old.md]]").unwrap();
    fs::write(root.join("root.md"), "[[Old]] [[A/Old]]").unwrap();
    run(root, &["mv", "A/Old.md", "C/New.md"], true);
    // 普通链接就近绑定。嵌入的短名在移动前已有歧义，只有写明路径的那处跟随移动。
    assert_eq!(
        fs::read_to_string(root.join("A/link.md")).unwrap(),
        "[[C/New]] ![[Old.md#s|alias]] [[New]] ![[C/New.md#s|alias]]"
    );
    assert_eq!(
        fs::read_to_string(root.join("B/link.md")).unwrap(),
        "[[Old|B]] [[Old.md]]"
    );
    assert_eq!(
        fs::read_to_string(root.join("root.md")).unwrap(),
        "[[Old]] [[C/New]]"
    );
}

#[test]
fn move_preserves_relative_and_short_wiki_targets_in_the_moved_note() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for sub in ["a", "b"] {
        fs::create_dir(root.join(sub)).unwrap();
        fs::write(root.join(sub).join("ref.md"), sub).unwrap();
    }
    fs::write(
        root.join("a/note.md"),
        "[[./ref#s|local]] ![[./ref.md]] [[ref]] [ref](ref.md) `[[./ref]]`",
    )
    .unwrap();
    run(root, &["mv", "a/note.md", "b/note.md"], true);
    assert_eq!(
        fs::read_to_string(root.join("b/note.md")).unwrap(),
        "[[../a/ref#s|local]] ![[../a/ref.md]] [[a/ref]] [ref](../a/ref.md) `[[./ref]]`"
    );
}

#[test]
fn move_uses_disk_spelling_on_case_insensitive_volumes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("Old.md"), "[ref](ref.md)").unwrap();
    fs::write(root.join("ref.md"), "[[Old]] [text](Old.md)").unwrap();
    let insensitive = root.join("old.md").exists();
    run(root, &["mv", "old.md", "sub/New.md"], insensitive);
    if insensitive {
        assert_eq!(
            fs::read_to_string(root.join("ref.md")).unwrap(),
            "[[New]] [text](sub/New.md)"
        );
        assert_eq!(
            fs::read_to_string(root.join("sub/New.md")).unwrap(),
            "[ref](../ref.md)"
        );
    } else {
        assert!(root.join("Old.md").is_file());
    }
}

#[test]
fn move_skips_git_ignored_notes_and_respects_negation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join(".git")).unwrap();
    fs::create_dir(root.join("gen")).unwrap();
    fs::write(root.join(".gitignore"), "gen/*\n!gen/keep.md\n").unwrap();
    fs::write(root.join("Old.md"), "text").unwrap();
    for name in ["gen/keep.md", "gen/out.md"] {
        fs::write(root.join(name), "[[Old]]").unwrap();
    }
    let preview = run(root, &["mv", "--dry-run", "Old.md", "New.md"], true);
    assert!(
        String::from_utf8(preview.stdout)
            .unwrap()
            .trim_end()
            .ends_with("\t1")
    );
    run(root, &["mv", "Old.md", "New.md"], true);
    assert_eq!(
        fs::read_to_string(root.join("gen/out.md")).unwrap(),
        "[[Old]]"
    );
    assert_eq!(
        fs::read_to_string(root.join("gen/keep.md")).unwrap(),
        "[[New]]"
    );
}

#[test]
fn cli_uses_the_selected_storage_root_and_honors_explicit_lock_dir() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let ws = root.join("notes");
    std::fs::create_dir(&ws).unwrap();
    std::fs::write(ws.join("note.md"), "initial").unwrap();
    let runtime = root.join("runtime-override");
    let locks = root.join("explicit-locks");
    let mut cli = isolated_cli(&ws);
    cli.env("PLINTH_DATA_ROOT", root)
        .env("PLINTH_RUNTIME_DIR", &runtime)
        .env("PLINTH_LOCK_DIR", &locks)
        .args(["mv", "note.md", "renamed.md"]);
    let out = cli.output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let mut entries = fs::read_dir(&locks).unwrap();
    let path = entries.next().unwrap().unwrap().path();
    assert!(entries.next().is_none());
    assert_eq!(path.extension().unwrap(), "lock");
    assert_eq!(path.file_stem().unwrap().len(), 16);
    // 同一工作区再次移动时应争用这个锁，不能回退到其他目录。
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    lock.try_lock().unwrap();
    fs::rename(ws.join("renamed.md"), ws.join("note.md")).unwrap();
    assert!(!cli.output().unwrap().status.success());
    assert!(ws.join("note.md").is_file());
    drop(lock);
    assert!(cli.output().unwrap().status.success());
    assert!(!runtime.exists() && !root.join("runtime").exists());
    assert!(!root.join("state/locks").exists());
}

#[test]
fn move_saves_the_original_through_the_link_scan_limit() {
    const MIB: usize = 1024 * 1024;
    for size in [2 * MIB, 2 * MIB + 1, 4 * MIB] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("Old.md"), "note").unwrap();
        let original = format!("[[Old]]\n{}", "x".repeat(size - 8));
        fs::write(root.join("Ref.md"), &original).unwrap();
        let history = root.join(".data/state/local-history");
        run(root, &["mv", "--dry-run", "Old.md", "New.md"], true);
        assert!(!history.exists());
        run(root, &["mv", "Old.md", "New.md"], true);
        let saved = fs::read_dir(history)
            .unwrap()
            .flatten()
            .flat_map(|entry| fs::read_dir(entry.path()).unwrap().flatten())
            .any(|snap| fs::read(snap.path()).unwrap() == original.as_bytes());
        assert!(saved, "missing recovery copy at {size} bytes");
        assert!(
            fs::read_to_string(root.join("Ref.md"))
                .unwrap()
                .starts_with("[[New]]")
        );
    }
}

#[test]
fn move_reports_incomplete_scan_and_partial_rewrites_separately() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("Old.md"), "note").unwrap();
    fs::write(root.join("Ref.md"), "[[Old]]").unwrap();
    fs::write(root.join("Big.md"), "x".repeat((4 << 20) + 1)).unwrap();
    let preview = run(root, &["mv", "--dry-run", "Old.md", "New.md"], true);
    assert!(String::from_utf8_lossy(&preview.stderr).contains("Big.md"));
    assert!(root.join("Old.md").exists());
    let state = root.join(".data/state");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("local-history"), "blocked").unwrap();
    let result = run(root, &["mv", "Old.md", "New.md"], false);
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(
        error.contains("Big.md") && error.contains("Ref.md"),
        "{error}"
    );
    assert!(root.join("New.md").is_file());
    assert_eq!(fs::read_to_string(root.join("Ref.md")).unwrap(), "[[Old]]");
}

#[test]
fn move_skips_only_the_note_with_an_unwritable_history_bucket() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("Old.md"), "note").unwrap();
    fs::write(root.join("Blocked.md"), "[[Old]]").unwrap();
    run(root, &["mv", "Old.md", "New.md"], true);
    let bucket = fs::read_dir(root.join(".data/state/local-history"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::rename(&bucket, root.join("saved-history")).unwrap();
    fs::write(&bucket, "not a directory").unwrap();
    fs::write(root.join("Other.md"), "[[New]]").unwrap();
    let result = run(root, &["mv", "New.md", "Old.md"], false);
    assert!(String::from_utf8_lossy(&result.stderr).contains("Blocked.md"));
    assert_eq!(
        fs::read_to_string(root.join("Blocked.md")).unwrap(),
        "[[New]]"
    );
    assert_eq!(
        fs::read_to_string(root.join("Other.md")).unwrap(),
        "[[Old]]"
    );
    assert!(root.join("Old.md").is_file());
}
