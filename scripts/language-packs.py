"""Vendor the exact files in the reviewed catalog ZIPs. Never fetch at build time."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import zipfile

ROOT = Path(__file__).resolve().parents[1] / "crates/plinth-app/language-packs"
SOURCE = "DEEIX-AI/plinth-extensions"
LOCALES = ("ja-JP", "ko-KR", "de-DE", "fr-FR")
FILES = ("plugin.json", "ui/main.ftl")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def canonical_zip(files):
    # Match the catalog's stored ZIP format so the lock also checks vendored bytes offline.
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as archive:
        for name in FILES:
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, files[name])
    return buf.getvalue()


def validate(locale, pin, files):
    key = "plinth.locale-" + locale.lower()
    version = pin["version"]
    require(re.fullmatch(r"(0|[1-9][0-9]{0,8})(\.(0|[1-9][0-9]{0,8})){2}", version),
            f"{locale}: invalid version")
    require(pin["id"] == key and pin["asset"] == f"{key}-v{version}.zip", f"{locale}: identity")
    require(digest(canonical_zip(files)) == pin["sha256"], f"{locale}: offline ZIP mismatch")
    manifest = json.loads(files["plugin.json"])
    require(manifest["id"] == key and manifest["version"] == version and not manifest.get("permissions"),
            f"{locale}: unexpected manifest")
    require(manifest["contributes"] == {"localizations": [
        {"locale": locale, "name": manifest["name"], "dir": "ui"}
    ]}, f"{locale}: expected one standalone language")
    files["ui/main.ftl"].decode("utf-8")


def read_dist(dist):
    index = json.loads((dist / "index.json").read_bytes())
    require(index["schema"] == 1, "unsupported catalog schema")
    result = {}
    for locale in LOCALES:
        key = "plinth.locale-" + locale.lower()
        rows = [r for r in index["extensions"] if r["id"] == key]
        require(len(rows) == 1, f"{key}: expected a single release")
        row = rows[0]
        require(row["official"] is True and row["repository"] == SOURCE
                and row["categories"] == ["languages"] and row["permissions"] == []
                and row["tag"] == f'{key}-v{row["version"]}'
                and re.fullmatch(re.escape(key) + r"-v[0-9.]+\.zip", row["asset"])
                and row["asset"] == row["tag"] + ".zip", f"{key}: unexpected release")
        data = (dist / row["asset"]).read_bytes()
        require(digest(data) == row["sha256"], f"{key}: catalog digest mismatch")
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            require(archive.namelist() == list(FILES)
                    and all(f.file_size <= 2**20 for f in archive.infolist()), f"{key}: unexpected files")
            files = {name: archive.read(name) for name in FILES}
        pin = {k: row[k] for k in ("id", "version", "asset", "sha256")}
        validate(locale, pin, files)
        result[locale] = (pin, files)
    return result


def check(root, dist=None):
    lock = json.loads((root / "lock.json").read_bytes())
    require(lock["schema"] == 1 and lock["repository"] == SOURCE, "unknown source")
    require(set(lock["packs"]) == set(LOCALES), "unexpected language set")
    releases = read_dist(dist) if dist else None
    for locale, pin in lock["packs"].items():
        folder = root / locale
        require(not folder.is_symlink(), f"{locale}: symlink in offline pack")
        paths = set()
        for path in folder.rglob("*"):
            require(not path.is_symlink(), f"{locale}: symlink in offline pack")
            if path.is_file() and path.name != ".DS_Store":
                paths.add(path.relative_to(folder).as_posix())
        require(paths == set(FILES), f"{locale}: unexpected offline files")
        files = {name: (folder / name).read_bytes() for name in FILES}
        validate(locale, pin, files)
        if releases:
            require((pin, files) == releases[locale], f"{locale}: different catalog release")
    return lock["packs"]


def sync(root, dist):
    # Check all four before writing anything, including local edits and version reuse.
    previous = check(root) if (root / "lock.json").exists() else {}
    releases = read_dist(dist)
    for locale, old in previous.items():
        new = releases[locale][0]
        if new != old:
            require(tuple(map(int, new["version"].split("."))) >
                    tuple(map(int, old["version"].split("."))), f"{locale}: version must increase")
    pins = {}
    for locale, (pin, files) in releases.items():
        pins[locale] = pin
        for name, data in files.items():
            path = root / locale / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    lock = dict(schema=1, repository=SOURCE, packs=pins)
    (root / "lock.json").write_bytes((json.dumps(lock, indent=2) + "\n").encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "sync"])
    parser.add_argument("--dist", type=Path, help="catalog output directory with index.json and ZIPs")
    args = parser.parse_args()
    try:
        if args.action == "sync":
            if not args.dist:
                parser.error("sync requires --dist")
            sync(ROOT, args.dist)
        for tag, item in check(ROOT, args.dist).items():
            print(tag, item["asset"], item["sha256"])
    except (KeyError, ValueError, OSError, TypeError, zipfile.BadZipFile) as error:
        parser.error(str(error))
