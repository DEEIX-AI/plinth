"""Exercise old -> candidate -> old -> candidate with disposable drafts, history and settings."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
BASELINES = ("v0.0.8", "v0.0.11", "v0.1.0-beta.7", "v0.1.0")

# Use the actual backup writer and restoration logic from each checkout.
EDITOR = r'''
#[test]
fn compat_round_trip_editor() {
    let root = PathBuf::from(std::env::var_os("COMPAT_ROOT").unwrap());
    let file = root.join("note.md");
    let backups = Backups::new(&root.join("backups"), Some(&root));
    let _lock = backups.lock().unwrap();
    let step = std::env::var("COMPAT_STEP").unwrap();
    let mut editor = Editor::default();
    if step == "create" {
        fs::write(&file, "base\n").unwrap();
        editor.open(&file);
        type_into(&mut editor.documents[0], 0, "草稿\r\n");
    } else {
        let entries = backups.read_all();
        assert_eq!(entries.len(), 1);
        let (idx, _) = editor.restore_backup(&entries[0]).unwrap();
        let doc = &mut editor.documents[idx];
        assert!(doc.is_dirty());
        let expected = if step == "upgrade" { "草稿\r\nbase\n" } else { "新🌱草稿\r\nbase\n" };
        assert_eq!(doc.text().rope().unwrap().to_string(), expected);
        assert_eq!(fs::read_to_string(&file).unwrap(), "base\n");
        if step != "upgrade" { return; }
        type_into(doc, 0, "新🌱");
    }
    backups.snapshot(&editor.documents[0], "note", 0).unwrap().write().unwrap();
}
'''

APP = r'''
#[test]
fn compat_round_trip_history_and_config() {
    use plinth_config::Config;
    let root = PathBuf::from(std::env::var_os("COMPAT_ROOT").unwrap());
    let path = root.join("config.json");
    let history = root.join("local-history");
    let notes = root.join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    let file = notes.join("history.md");
    let step = std::env::var("COMPAT_STEP").unwrap();
    let (base, _) = Config::load_from(&path);
    let mut next = base.clone();
    probe_history(&root, &history, &file, &step, &mut next);
    next.save_to(&path, &base).unwrap();
    let (saved, _) = Config::load_from(&path);
    assert_eq!(saved.insert_final_newline, Some(true));
    assert_eq!(saved.status_bar, next.status_bar);
}
'''


# Keep the two sets of APIs separate. Old clients cannot read unified history,
# but must still be able to read and append to their own local snapshots.
LEGACY = r'''
fn probe_history(_: &Path, history: &Path, file: &Path, step: &str, config: &mut plinth_config::Config) {
    if step == "create" {
        config.insert_final_newline = Some(true);
        assert!(record_snapshot(history, file, b"stable", 100));
    } else {
        assert_eq!(step, "rollback");
        assert_eq!(config.insert_final_newline, Some(true));
        assert_eq!(config.status_bar, Some(false));
        let snaps = list_snapshots(history, file);
        assert_eq!(snaps.len(), 1);
        assert_eq!(read_snapshot(&snaps[0]).as_deref(), Some("stable"));
        assert_eq!(std::fs::read(file).unwrap(), b"current");
        assert!(record_snapshot(history, file, b"after rollback", 200));
        config.status_bar = Some(true);
    }
}
'''

UNIFIED = r'''
fn probe_history(root: &Path, history: &Path, file: &Path, step: &str, config: &mut plinth_config::Config) {
    use plinth_config::review::ReviewStore;
    let store = ReviewStore::open_at(&root.join("unified"), file.parent().unwrap()).unwrap();
    assert_eq!(config.insert_final_newline, Some(true));
    assert_eq!(store.import_legacy(history, file).unwrap(), 1);
    assert_eq!(store.import_legacy(history, file).unwrap(), 0);
    let expected = if step == "upgrade" {
        std::fs::write(file, "current").unwrap();
        store.saved(file, None, "current").unwrap();
        config.status_bar = Some(false);
        vec!["current", "stable"]
    } else {
        assert_eq!(step, "reopen");
        assert_eq!(config.status_bar, Some(true));
        assert_eq!(std::fs::read(file).unwrap(), b"current");
        vec!["current", "after rollback", "stable"]
    };
    let versions = store.revisions(file).unwrap();
    let texts: Vec<_> = versions.iter().map(|r| store.text(&r.hash).unwrap()).collect();
    assert_eq!(texts, expected);
    assert_eq!(list_snapshots(history, file).len(), expected.len() - 1);
}
'''


def checkout(path, rev, probe):
    path.mkdir()
    with subprocess.Popen(["git", "archive", rev], cwd=ROOT, stdout=subprocess.PIPE) as git:
        subprocess.run(["tar", "-xf", "-", "-C", path], stdin=git.stdout, check=True)
    if git.returncode:
        raise RuntimeError(f"git archive failed for {rev}")
    for rel, test in [
        ("plinth-editor/src/backup/tests.rs", EDITOR),
        ("plinth-app/src/app/workspace/local_history.rs", APP + probe),
    ]:
        target = path / "crates" / rel
        if not target.is_file() or target.is_symlink():
            raise RuntimeError(f"Missing probe module in {rev}: {rel}")
        with target.open("a", encoding="utf-8") as source:
            source.write(test)


def test_env(root, work, step):
    # Older clients predate PLINTH_DATA_ROOT. Keep their home and locks isolated too.
    env = {k: v for k, v in os.environ.items() if not k.startswith("PLINTH_")}
    env.setdefault("CARGO_HOME", str(Path.home() / ".cargo"))
    env.setdefault("RUSTUP_HOME", str(Path.home() / ".rustup"))
    env.update(HOME=str(root), PLINTH_DATA_ROOT=str(root / "data"),
               PLINTH_LOCK_DIR=str(root / "locks"), CARGO_TARGET_DIR=str(work / "target"),
               COMPAT_ROOT=str(root), COMPAT_STEP=step)
    for key in ("XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR",
                "APPDATA", "LOCALAPPDATA", "USERPROFILE"):
        env[key] = str(root / key)
    return env


def run_step(root, work, step):
    print(f"{step}: {work.name}", flush=True)
    result = subprocess.run(
        ["cargo", "test", "--locked", "--lib", "-p", "plinth-editor", "-p", "plinth-app",
         "compat_round_trip_", "--", "--format", "pretty", "--color", "never"],
        cwd=work, env=test_env(root, work, step), text=True, stdout=subprocess.PIPE,
    )
    print(result.stdout, flush=True)
    result.check_returncode()
    # Cargo also succeeds for zero selected tests or ignored probes.
    for name in ("backup::tests::compat_round_trip_editor",
                 "app::workspace::local_history::compat_round_trip_history_and_config"):
        if f"test {name} ... ok" not in result.stdout.splitlines():
            raise RuntimeError(f"{step}: missing successful probe {name}")
    config = json.loads((root / "config.json").read_text(encoding="utf-8"))
    if config.get("future") != {"key": "future-value"} or (root / "note.md").read_bytes() != b"base\n":
        raise RuntimeError(f"{step}: original note or unknown configuration changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--staged", action="store_true", help="test the index instead of committed HEAD")
    parser.add_argument("--from", dest="tags", choices=BASELINES, nargs="+", default=BASELINES[:1],
                        help="local tags to test (default: v0.0.8)")
    args = parser.parse_args()
    command = ["git", "write-tree"] if args.staged else ["git", "rev-parse", "HEAD^{tree}"]
    tree = subprocess.check_output(command, cwd=ROOT, text=True).strip()
    print(f"Candidate tree: {tree}", flush=True)
    with tempfile.TemporaryDirectory(prefix="plinth-compat-") as tmp:
        root = Path(tmp).resolve()
        current = root / "candidate"
        checkout(current, tree, UNIFIED)
        for tag in dict.fromkeys(args.tags):
            old, data = root / tag, root / f"data-{tag}"
            checkout(old, f"refs/tags/{tag}", LEGACY)
            if (old / "VERSION").read_text().strip() != tag[1:]:
                raise RuntimeError(f"VERSION does not match {tag}")
            data.mkdir(mode=0o700)
            (data / "config.json").write_text('{"future":{"key":"future-value"}}', encoding="utf-8")
            run_step(data, old, "create")
            run_step(data, current, "upgrade")
            run_step(data, old, "rollback")
            run_step(data, current, "reopen")


if __name__ == "__main__":
    main()
