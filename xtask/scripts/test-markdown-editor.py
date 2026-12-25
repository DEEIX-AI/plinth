"""Exercise the Markdown check with real Cargo and libtest in a tiny workspace."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("check-markdown-editor.sh")
LIBS = {
    "plinth-app": """
        mod app { mod snapshot { mod preview {
            mod interleaving {
                #[test] fn edit() { std::fs::File::create_new("ran-edit").unwrap(); }
                #[test] fn cross_container_replace_paste() {}
            }
            mod line_boundaries {
                #[test] fn hard_break() { std::fs::File::create_new("ran-boundary").unwrap(); }
            }
            mod replay { #[test] fn replay_one() {} }
            mod writing_latency {
                #[test] fn ime_caret_matches_the_settled_frame() {}
                #[test] #[ignore] fn long_document_ime_latency() {
                    assert!(!cfg!(debug_assertions));
                    std::fs::write("ran-latency", "").unwrap();
                }
            }
            mod source_drawer { #[test] fn open() {} }
            #[test] fn invariant_16_undo() {}
            #[test] fn unrelated() { panic!("outside the quick check"); }
        }}}
    """,
    "plinth-editor": "#[test] fn markdown_byte_steps() {}",
    "plinth-markdown": "#[test] fn image_source_window_wiki() {}",
    "plinth-richtext": """
        #[test] fn navigation_window_tracks_edits() {}
        #[test] fn ordinary_typing_without_parse_skips_scans() {}
    """,
}


class MarkdownCheckTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        root = Path(tmp.name)
        cls.app = root / "plinth-app"
        cls.script = root / "xtask/scripts" / SCRIPT.name
        cls.script.parent.mkdir(parents=True)
        cls.script.write_bytes(SCRIPT.read_bytes())
        cls.env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"), CARGO_NET_OFFLINE="true")
        (root / "Cargo.toml").write_text('[workspace]\nmembers = ["plinth-*"]\nresolver = "2"\n')
        for name, source in LIBS.items():
            package = root / name
            (package / "src").mkdir(parents=True)
            (package / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
            )
            (package / "src/lib.rs").write_text(source)
        subprocess.run(["cargo", "generate-lockfile"], cwd=root, env=cls.env, check=True)

    def check_script(self, source, mode="--quick"):
        (self.app / "src/lib.rs").write_text(source)
        for marker in ("ran-edit", "ran-boundary", "ran-latency", "ran-new"):
            (self.app / marker).unlink(missing_ok=True)
        return subprocess.run(
            ["bash", str(self.script), mode], cwd=self.app, env=self.env,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )

    def test_missing_group_fails_before_other_tests_run(self):
        result = self.check_script(LIBS["plinth-app"].replace("mod replay", "mod renamed"))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replay::", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_reports_all_misspelled_filters(self):
        original = self.script.read_bytes()
        self.addCleanup(self.script.write_bytes, original)
        broken = original.replace(b"preview::replay::", b"preview::replaay::")
        self.script.write_bytes(broken.replace(b"navigation_window_", b"navigation_wndow_"))
        result = self.check_script(LIBS["plinth-app"])
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replaay::", result.stdout)
        self.assertIn("navigation_wndow_", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_only_ignored_tests_do_not_count(self):
        source = LIBS["plinth-app"].replace("fn replay_one", "#[ignore] fn replay_one")
        result = self.check_script(source)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("preview::replay::", result.stdout)
        self.assertFalse((self.app / "ran-edit").exists())

    def test_new_tests_run_alongside_ignored_tests(self):
        source = LIBS["plinth-app"].replace(
            "fn replay_one() {}",
            '#[ignore] fn replay_one() { panic!() } '
            '#[test] fn newly_added() { std::fs::write("ran-new", "").unwrap(); }',
        )
        result = self.check_script(source)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertTrue((self.app / "ran-new").exists())
        self.assertTrue((self.app / "ran-edit").exists())
        self.assertTrue((self.app / "ran-boundary").exists())
        self.assertFalse((self.app / "ran-latency").exists())

    def test_actual_failure_is_not_masked(self):
        source = LIBS["plinth-app"].replace("fn replay_one() {}", "fn replay_one() { panic!() }")
        result = self.check_script(source)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("replay_one", result.stdout)

    def test_latency_only_runs_the_exact_ignored_test_in_release(self):
        source = LIBS["plinth-app"].replace(
            "fn long_document_ime_latency()",
            "fn long_document_ime_latency_extra() { panic!() } "
            "#[test] #[ignore] fn long_document_ime_latency()",
        )
        result = self.check_script(source, "--latency")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertTrue((self.app / "ran-latency").exists())
        self.assertFalse((self.app / "ran-edit").exists())

    def test_latency_rejects_a_missing_exact_match(self):
        source = LIBS["plinth-app"].replace("long_document_ime_latency", "long_document_ime_latency_extra")
        result = self.check_script(source, "--latency")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("No matching tests", result.stdout)


if __name__ == "__main__":
    unittest.main()
