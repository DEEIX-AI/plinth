//! Exercise the shipped executable with an isolated workspace, state and desktop listener.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str], success: bool) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_plinth"))
        .current_dir(dir)
        .args(args)
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("PLINTH_DATA_ROOT", dir.join(".data"))
        .env_remove("PLINTH_STATE_DIR")
        .env_remove("PLINTH_CONFIG_DIR")
        .env_remove("PLINTH_LOCK_DIR")
        .env_remove("PLINTH_RUNTIME_DIR")
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("DESKTOP_STARTUP_ID")
        .output()
        .unwrap();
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
        String::from_utf8(run(root, &["config", "path"], true).stdout)
            .unwrap()
            .trim(),
        root.join(".data/config/config.json").to_str().unwrap()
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
    assert!(run(root, &["workspaces"], true).stdout.is_empty());
    run(root, &["workspaces", "unknown"], false);
    run(root, &["open", "missing.md"], false);
    assert!(!root.join(".data/state/workspaces.json").exists());
    assert!(!root.join(".plinth").exists());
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
    let listener = UnixListener::bind(root.join("plinth-app.sock")).unwrap();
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
