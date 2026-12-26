"""Check the round-trip driver without compiling historical apps in PR CI."""
from contextlib import redirect_stdout
import importlib.util
from io import StringIO
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("compat", Path(__file__).with_name("check-data-compat.py"))
compat = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compat)


class CompatibilityTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        out = redirect_stdout(StringIO())
        out.__enter__()
        self.addCleanup(out.__exit__, None, None, None)

    @patch.dict(os.environ, {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}, clear=True)
    def test_index_excludes_worktree_edits_and_each_tag_gets_its_own_data(self):
        os.environ["HOME"] = str(self.root)

        def git(*args):
            return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

        git("init", "-q")
        version = self.root / "VERSION"
        for file in ["plinth-editor/src/backup/tests.rs", "plinth-app/src/app/workspace/local_history.rs"]:
            path = self.root / "crates" / file
            path.parent.mkdir(parents=True)
            path.touch()
        tags = ["v0.0.8", "v0.1.0-beta.7"]
        for tag in tags:
            version.write_text(tag[1:])
            git("add", ".")
            git("update-ref", "refs/tags/" + tag, git("write-tree"))
        version.write_text("staged")
        git("add", "VERSION")
        version.write_text("unstaged")
        calls = []

        def step(data, work, phase):
            calls.append((phase, (work / "VERSION").read_text()))
            marker = data / "marker"
            if phase == "create":
                self.assertFalse(marker.exists())
                marker.touch()
            else:
                self.assertTrue(marker.exists())

        with patch.object(compat, "ROOT", self.root), patch.object(compat, "run_step", step), \
                patch("sys.argv", ["compat", "--staged", "--from", *tags]):
            compat.main()
        self.assertEqual(calls, [
            ("create", "0.0.8"), ("upgrade", "staged"), ("rollback", "0.0.8"),
            ("create", "0.1.0-beta.7"), ("upgrade", "staged"), ("rollback", "0.1.0-beta.7"),
        ])

    def test_all_baselines_are_checked_before_any_build(self):
        def checkout(work, rev):
            work.mkdir()
            if rev.endswith("v0.0.11"):
                raise RuntimeError("Missing probe module")
            (work / "VERSION").write_text("0.0.8")

        with patch.object(compat, "checkout", checkout), patch.object(compat, "run_step") as build, \
                patch.object(subprocess, "check_output", return_value="candidate"), \
                patch("sys.argv", ["compat", "--from", "v0.0.8", "v0.0.11"]):
            with self.assertRaisesRegex(RuntimeError, "Missing probe module"):
                compat.main()
        build.assert_not_called()

    def test_overrides_do_not_point_to_the_developers_files(self):
        with patch.dict(os.environ, {"PLINTH_CONFIG_PATH": "real", "PLINTH_STATE_DIR": "real",
                                     "PLINTH_LOCK_DIR": "real", "HOME": "/real"}):
            env = compat.test_env(self.root, self.root / "old", "create")
        self.assertNotIn("PLINTH_CONFIG_PATH", env)
        self.assertNotIn("PLINTH_STATE_DIR", env)
        for name in ("HOME", "PLINTH_DATA_ROOT", "PLINTH_LOCK_DIR", "XDG_CONFIG_HOME", "APPDATA"):
            self.assertTrue(Path(env[name]).is_relative_to(self.root), name)

    def test_successful_cargo_exit_requires_both_probes_and_preserved_data(self):
        editor = "test backup::tests::compat_round_trip_editor ... ok\n"
        history = "test app::workspace::local_history::compat_round_trip_history_and_config ... ok\n"
        note = self.root / "note.md"
        config = self.root / "config.json"
        note.write_bytes(b"base\n")
        config.write_text('{"future":{"key":"future-value"}}')
        with patch.object(subprocess, "run") as run:
            for output in ["running 0 tests", editor, history, editor + history.replace("ok", "ignored")]:
                run.return_value.stdout = output
                with self.assertRaisesRegex(RuntimeError, "missing successful probe"):
                    compat.run_step(self.root, self.root, "upgrade")
            run.return_value.stdout = editor + history
            compat.run_step(self.root, self.root, "upgrade")
            note.write_bytes(b"base\r\n")
            with self.assertRaisesRegex(RuntimeError, "original note"):
                compat.run_step(self.root, self.root, "rollback")
            note.write_bytes(b"base\n")
            config.write_text('{"other":"future-value"}')
            with self.assertRaisesRegex(RuntimeError, "unknown configuration"):
                compat.run_step(self.root, self.root, "rollback")


if __name__ == "__main__":
    unittest.main()
