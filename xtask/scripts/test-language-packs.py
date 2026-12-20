"""Regression tests for catalog imports. No checkout of the public repository is needed."""
import importlib.util
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

spec = importlib.util.spec_from_file_location("packs", Path(__file__).with_name("language-packs.py"))
packs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(packs)


class PackTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dist = Path(tmp.name) / "dist"
        self.dist.mkdir()
        self.root = Path(tmp.name) / "local"
        self.build("1.0.0")
        packs.sync(self.root, self.dist)

    def build(self, version, extra=""):
        rows = []
        for locale in packs.LOCALES:
            key = "plinth.locale-" + locale.lower()
            tag = f"{key}-v{version}"
            manifest = dict(id=key, name=locale, version=version,
                            contributes=dict(localizations=[dict(name=locale, locale=locale, dir="ui")]))
            data = packs.canonical_zip({"plugin.json": json.dumps(manifest).encode(),
                                        "ui/main.ftl": f"common-save = Save{extra}".encode()})
            asset = tag + ".zip"
            (self.dist / asset).write_bytes(data)
            rows.append(dict(id=key, version=version, official=True, repository=packs.SOURCE,
                             categories=["languages"], permissions=[], asset=asset, tag=tag,
                             sha256=packs.digest(data)))
        (self.dist / "index.json").write_text(json.dumps(dict(schema=1, extensions=rows)))

    def test_sync_round_trip_and_refuse_local_edits(self):
        self.build("1.0.1", "!")
        packs.sync(self.root, self.dist)
        packs.check(self.root, self.dist)
        path = self.root / "ja-JP/ui/main.ftl"
        path.write_bytes(b"common-save = edited")
        with self.assertRaisesRegex(ValueError, "offline ZIP mismatch"):
            packs.sync(self.root, self.dist)
        self.assertEqual(path.read_bytes(), b"common-save = edited")

    def test_reject_same_version_changes_and_downgrades(self):
        for version in ("1.0.0", "0.9.0"):
            self.build(version, "!")
            with self.assertRaisesRegex(ValueError, "version must increase"):
                packs.sync(self.root, self.dist)

    def test_only_finder_metadata_is_ignored(self):
        before = packs.check(self.root)
        folder = self.root / "fr-FR/ui"
        (folder / ".DS_Store").write_bytes(b"metadata")
        self.assertEqual(packs.check(self.root, self.dist), before)
        (folder / "notes.txt").touch()
        with self.assertRaisesRegex(ValueError, "unexpected offline files"):
            packs.check(self.root)

    def test_metadata_symlink_is_not_ignored(self):
        try:
            (self.root / "de-DE/.DS_Store").symlink_to("plugin.json")
        except OSError as error:
            self.skipTest(str(error))
        with self.assertRaisesRegex(ValueError, "symlink"):
            packs.check(self.root)

    def test_reject_last_bad_digest_before_updating_the_first_pack(self):
        before = packs.check(self.root)
        self.build("2.0.0")
        (self.dist / "plinth.locale-fr-fr-v2.0.0.zip").write_bytes(b"invalid")
        with self.assertRaisesRegex(ValueError, "catalog digest mismatch"):
            packs.sync(self.root, self.dist)
        self.assertEqual(packs.check(self.root), before)


if __name__ == "__main__":
    unittest.main()
