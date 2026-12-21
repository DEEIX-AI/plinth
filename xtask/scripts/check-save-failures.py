"""Exercise native save failures on Unix, outside the normal test suite.

Run cargo xtask check-save-failures from a checkout with Rust installed.
Only the disposable child sees the small file size limit or receives SIGXFSZ.
"""
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PROBE = r'''
use std::{env, path::PathBuf};
use plinth_backend::fs::{save, SaveError, SaveOptions};
use plinth_config::Config;
use plinth_editor::{Command, Editor, backup::Backups};
use rustix::process::{Resource, Rlimit, setrlimit};

fn main() {
    let path = PathBuf::from(env::args_os().nth(1).unwrap());
    if let Some(action) = env::args().nth(2) {
        let slots = Backups::new(&path.with_extension("drafts"), None);
        let _lock = slots.lock().expect("drafts still locked after exit");
        let mut editor = Editor::default();
        if action == "recover" {
            let mut damaged = Vec::new();
            let drafts = slots.read_for_restore(&mut damaged);
            assert_eq!(drafts.len(), 1);
            assert_eq!(damaged.len(), 1);
            assert!(std::fs::read(&damaged[0]).unwrap().starts_with(b"plinth-backup "));
            let (index, conflict) = editor.restore_backup(&drafts[0]).unwrap();
            let doc = &mut editor.documents[index];
            assert!(conflict && doc.is_dirty() && doc.save().is_err());
            assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "draft original");
        } else {
            let index = editor.open(&path);
            let doc = &mut editor.documents[index];
            doc.execute(Command::Insert(format!("{action} ")), 10, 4);
            slots.snapshot(doc, "", 0).unwrap().write().unwrap();
        }
        return;
    }
    if path.ends_with("rollback.md") {
        // Lower the limit only after the original has been copied. Both writes now fail.
        let options = SaveOptions {
            in_memory: true,
            before_publish: Some(&|_| {
                setrlimit(Resource::Fsize, Rlimit { current: Some(8), maximum: Some(8) })?;
                Ok(())
            }),
            ..Default::default()
        };
        let old = std::fs::read(&path).unwrap();
        match save(&path, &options, |out| out.write_all(&[b'x'; 512])) {
            Err(SaveError::Recovery { path: copy, error }) => {
                assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
                assert_eq!(std::fs::read(copy).unwrap(), old);
                std::process::exit(2);
            }
            result => panic!("expected recovery copy, got {result:?}"),
        }
    }
    let error = if path.ends_with("config.json") {
        let (mut config, _) = Config::load_from(&path);
        let base = config.clone();
        config.word_wrap = Some(true);
        config.save_to(&path, &base).err().unwrap()
    } else {
        let options = SaveOptions { in_memory: true, ..Default::default() };
        match save(path, &options, |out| out.write_all(&[b'x'; 512])) {
            Err(SaveError::Io(error)) => error,
            result => panic!("expected a write error, got {result:?}"),
        }
    };
    assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
    std::process::exit(2);
}
'''


def build_probe(directory):
    result = subprocess.run(
        ["cargo", "build", "--locked", "-p", "plinth-backend", "-p", "plinth-config", "-p", "plinth-editor",
         "--message-format=json"], cwd=ROOT, check=True, text=True, stdout=subprocess.PIPE,
    )
    libs = {}
    for line in result.stdout.splitlines():
        message = json.loads(line)
        name = message.get("target", {}).get("name")
        if name in {"plinth_backend", "plinth_config", "plinth_editor", "rustix"}:
            for file in message.get("filenames", []):
                if file.endswith(".rlib"):
                    libs[name] = Path(file)
    probe = directory / "probe"
    source = directory / "probe.rs"
    source.write_text(PROBE, encoding="utf-8")
    cmd = ["rustc", "--edition=2024", str(source), "-o", str(probe)]
    for name in ("plinth_backend", "plinth_config", "plinth_editor", "rustix"):
        lib = libs[name]
        cmd.extend(["--extern", f"{name}={lib}", "-L", f"dependency={lib.parent}"])
        if lib.parent.name != "deps":
            cmd.extend(["-L", f"dependency={lib.parent / 'deps'}"])
    subprocess.run(cmd, cwd=ROOT, check=True)
    return probe


def limited_write(probe, path, terminate=False, args=()):
    import resource

    def limit_child():
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        resource.setrlimit(resource.RLIMIT_FSIZE, (64, 64))
        signal.signal(signal.SIGXFSZ, signal.SIG_DFL if terminate else signal.SIG_IGN)

    result = subprocess.run([probe, path, *args], preexec_fn=limit_child, stderr=subprocess.PIPE)
    expected = -signal.SIGXFSZ if terminate else 2
    if result.returncode != expected:
        raise RuntimeError(f"unexpected exit {result.returncode}: {result.stderr!r}")


def main():
    if os.name != "posix" or not hasattr(signal, "SIGXFSZ"):
        raise SystemExit("Requires Unix with SIGXFSZ")
    if not __debug__:
        raise SystemExit("Run without -O so verification is enabled")
    with tempfile.TemporaryDirectory(prefix="plinth-save-") as temp:
        root = Path(temp)
        probe = build_probe(root)
        note, alias = root / "note.md", root / "alias.md"
        original = b"original-data!!"
        note.write_bytes(original)
        limited_write(probe, note)
        assert note.read_bytes() == original
        os.link(note, alias)
        limited_write(probe, note)
        assert alias.samefile(note) and alias.read_bytes() == original
        assert not list(root.glob(".*.bak"))
        limited_write(probe, note, terminate=True)
        recovery, = root.glob(".note.md.plinth-*.bak")
        assert recovery.read_bytes() == original and alias.samefile(note)
        assert recovery.stat().st_mode & 0o077 == 0
        rollback = root / "rollback.md"
        rollback.write_bytes(original)
        os.link(rollback, root / "rollback-link.md")
        limited_write(probe, rollback)
        retained, = root.glob(".rollback.md.plinth-*.bak")
        assert retained.read_bytes() == original and retained.stat().st_mode & 0o077 == 0
        draft = root / "draft.md"
        draft.write_bytes(b"original")
        subprocess.run([probe, draft, "draft"], check=True)
        limited_write(probe, draft, terminate=True, args=("interrupted",))
        assert draft.read_bytes() == b"original"
        draft.write_bytes(b"external")
        subprocess.run([probe, draft, "recover"], check=True)
        assert draft.read_bytes() == b"external"
        config, backup = root / "config.json", root / "config.json.bak"
        broken = b'{"broken":' + b"x" * 512
        config.write_bytes(broken)
        backup.write_bytes(original)
        limited_write(probe, config)
        assert config.read_bytes() == broken and backup.read_bytes() == original
        print("OK: atomic save, hard-link rollback, failed rollback, interrupted save, draft recovery, config backup")


if __name__ == "__main__":
    main()
