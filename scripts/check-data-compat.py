"""Run an opt-in stable -> HEAD -> stable round trip on disposable data.

Run at release time with Python 3, Git, tar and Cargo. The normal test command
never needs to build an old desktop app. Only committed sources are exercised.
"""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
STABLE = "v0.0.8"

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
        if step == "rollback" { return; }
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
    let file = root.join("history.md");
    let step = std::env::var("COMPAT_STEP").unwrap();
    let (base, _) = Config::load_from(&path);
    let mut next = base.clone();
    if step == "create" {
        next.insert_final_newline = Some(true);
        assert!(record_snapshot(&history, &file, b"stable", 100));
    } else {
        assert_eq!(base.insert_final_newline, Some(true));
        let snaps = list_snapshots(&history, &file);
        assert_eq!(read_snapshot(snaps.last().unwrap()).as_deref(), Some("stable"));
        if step == "upgrade" {
            next.status_bar = Some(false);
            assert!(record_snapshot(&history, &file, b"current", 200));
        } else {
            assert_eq!(base.status_bar, Some(false));
            assert_eq!(read_snapshot(&snaps[0]).as_deref(), Some("current"));
            next.status_bar = Some(true);
        }
    }
    next.save_to(&path, &base).unwrap();
    assert!(std::fs::read_to_string(path).unwrap().contains("future-value"));
}
'''


def checkout(path, rev):
    path.mkdir()
    with subprocess.Popen(["git", "archive", rev], cwd=ROOT, stdout=subprocess.PIPE) as git:
        subprocess.run(["tar", "-xf", "-", "-C", path], stdin=git.stdout, check=True)
    if git.returncode:
        raise RuntimeError(f"git archive failed for {rev}")
    for rel, test in [
        ("plinth-editor/src/backup/tests.rs", EDITOR),
        ("plinth-app/src/app/workspace/local_history.rs", APP),
    ]:
        with (path / "crates" / rel).open("a", encoding="utf-8") as source:
            source.write(test)


def main():
    with tempfile.TemporaryDirectory(prefix="plinth-compat-") as tmp:
        root = Path(tmp).resolve()
        stable, current = root / "stable", root / "current"
        checkout(stable, STABLE)
        checkout(current, "HEAD")
        (root / "config.json").write_text('{"future":{"key":"future-value"}}', encoding="utf-8")
        for step, work in [("create", stable), ("upgrade", current), ("rollback", stable)]:
            print(step, flush=True)
            subprocess.run(
                ["cargo", "test", "--locked", "--lib", "-p", "plinth-editor",
                 "-p", "plinth-app", "compat_round_trip_"],
                cwd=work, check=True,
                env=dict(os.environ, COMPAT_ROOT=str(root),
                         COMPAT_STEP=step, CARGO_TARGET_DIR=str(work / "target")),
            )


if __name__ == "__main__":
    main()
