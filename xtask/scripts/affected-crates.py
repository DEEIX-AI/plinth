#!/usr/bin/env python3
"""Compute cargo package flags for crates affected by a git diff."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]

EMBEDDED_INPUTS = [
    line.split(" ", 1)
    for line in (ROOT / "xtask/embedded-inputs.txt").read_text(encoding="utf-8").splitlines()
]


def embedded_owners(path: str) -> set[str]:
    return {owner for owner, name in EMBEDDED_INPUTS if path == name or path.startswith(name + "/")}


def direct_readers(members: list[tuple[str, str, set[str], bool]], path: str) -> set[str]:
    packages = {name for name, prefix, _, _ in members if path.startswith(prefix)}
    if path.startswith("crates/") and not packages:
        return set()  # A surviving reader must not mask a removed package.
    return embedded_owners(path) | packages


IGNORED_PREFIXES = (".github/ISSUE_TEMPLATE/",)


def load_members(root: Path) -> list[tuple[str, str, set[str], bool]]:
    """Return `(name, dir_prefix, internal_deps, has_lib)` for every workspace crate."""
    # Match xtask's layer check, including optional and target-specific declarations.
    cargo = os.environ.get("CARGO", "cargo")
    metadata = json.loads(subprocess.check_output(
        [cargo, "metadata", "--format-version=1", "--no-deps", "--offline", "--locked"],
        cwd=root,
    ))
    ids = set(metadata["workspace_members"])
    packages = {
        Path(pkg["manifest_path"]).parent: pkg
        for pkg in metadata["packages"] if pkg["id"] in ids
    }
    if len(packages) != len(ids):
        raise RuntimeError("Missing workspace members in cargo metadata")

    members: list[tuple[str, str, set[str], bool]] = []
    lib_kinds = {"lib", "rlib", "dylib", "cdylib", "staticlib", "proc-macro"}
    for directory, pkg in sorted(packages.items()):
        rel_dir = directory.relative_to(metadata["workspace_root"])
        prefix = rel_dir.as_posix() + "/" if rel_dir.parts else ""
        deps: set[str] = set()
        for dep in pkg["dependencies"]:
            if dep["name"] == pkg["name"] or not dep.get("path"):
                continue
            target = packages.get(Path(dep["path"]))
            if target and target["name"] == dep["name"]:
                deps.add(dep["name"])
        has_lib = any(lib_kinds.intersection(t["kind"]) for t in pkg["targets"])
        members.append((pkg["name"], prefix, deps, has_lib))
    return members


def is_doc_only_file(path: str) -> bool:
    """Return True if CI treats `path` as non-code."""
    if path.startswith(IGNORED_PREFIXES):
        return True
    if path.endswith(".md"):
        if path.startswith(("crates/", "testdata/")) or embedded_owners(path):
            return False
        return True
    return False


def compute_test_args(
    members: list[tuple[str, str, set[str], bool]],
    files: list[str],
    doc_only: bool = False,
) -> str:
    """Return `--workspace` or `-p <crate> ...` for `files`."""
    code_files = [f for f in files if f and not is_doc_only_file(f)]
    if not code_files:
        return "--workspace"

    names = {name for name, _, _, _ in members}
    chosen: set[str] = set()
    for path in code_files:
        owners = direct_readers(members, path)
        if not owners or not owners <= names:
            return "--workspace"
        chosen.update(owners)

    # Expand transitive reverse dependencies so downstream crates are also tested.
    while True:
        before = len(chosen)
        for name, _, deps, _ in members:
            if deps & chosen:
                chosen.add(name)
        if len(chosen) == before:
            break

    if doc_only:
        lib_by_name = {name: has_lib for name, _, _, has_lib in members}
        chosen = {name for name in chosen if lib_by_name.get(name, False)}

    return " ".join(f"-p {name}" for name in sorted(chosen))


def git_changed_files(root: Path, base: str, head: str) -> list[str]:
    output = subprocess.check_output(
        ["git", "diff", "-z", "--no-renames", "--name-only", f"{base}...{head}"],
        cwd=root,
        text=True,
    )
    return [name for name in output.split("\0") if name]


def test_workspace_dependencies() -> None:
    fixture = ROOT / "xtask/tests/dependency-workspace.json"
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        for path, lines in json.loads(fixture.read_text(encoding="utf-8")).items():
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("\n".join(lines), encoding="utf-8")
        members = load_members(root)
        assert members == [
            ("plinth-markdown", "crates/md/", set(), True),
            ("plinth-core", "crates/other/", set(), True),
            ("plinth-theme", "crates/theme/", {"plinth-markdown"}, True),
            ("widget", "tools/widget/", {"plinth-theme"}, True),
            ("xtask", "xtask/", {"plinth-theme", "widget"}, False),
        ], members
        files = ["crates/md/src/lib.rs"]
        assert compute_test_args(members, files) == "-p plinth-markdown -p plinth-theme -p widget -p xtask"
        assert compute_test_args(members, files, doc_only=True) == "-p plinth-markdown -p plinth-theme -p widget"


def run_self_test() -> None:
    test_workspace_dependencies()
    members = load_members(ROOT)

    assert compute_test_args(members, ["crates/plinth/src/main.rs"]) == "-p plinth"

    render_args = compute_test_args(members, ["crates/plinth-render/src/lib.rs"]).split()
    render_crates = {render_args[i + 1] for i in range(0, len(render_args), 2)}
    expected_render = {
        "plinth-render",
        "plinth-app",
        "plinth",
        "plinth-cpui",
        "plinth-richtext",
        "plinth-typeset",
        "plinth-web",
        "xtask",
    }
    assert expected_render.issubset(render_crates), f"Missing expected crates: {expected_render - render_crates}"
    assert "plinth-core" not in render_crates

    for owner, path in EMBEDDED_INPUTS:
        assert (ROOT / path).exists(), f"Missing embedded input: {path}"
        assert owner in compute_test_args(members, [path]).split(), path
    for missing in ("plinth-render", "plinth-theme"):
        stale = [member for member in members if member[0] != missing]
        font = "crates/plinth-render/testdata/fonts/Inter-Regular.ttf"
        for doc_only in (False, True):
            assert compute_test_args(stale, [font], doc_only) == "--workspace", missing
    # Independent examples shared with xtask. An empty reader list means an unknown fixture.
    cases = json.loads((ROOT / "xtask/tests/affected-inputs.json").read_text(encoding="utf-8"))
    dirs = {name: prefix for name, prefix, _, _ in members}
    for path, readers in cases.items():
        assert direct_readers(members, path) == set(readers), path
        for doc_only in (False, True):
            expected = "--workspace"
            if readers:
                expected = compute_test_args(members, [dirs[name] for name in readers], doc_only)
                assert expected != "--workspace", path
            else:
                mixed = [path, "crates/plinth/src/main.rs"]
                assert compute_test_args(members, mixed, doc_only) == "--workspace", path
            assert compute_test_args(members, [path], doc_only) == expected, path
    assert compute_test_args(members, ["Cargo.toml"]) == "--workspace"
    assert compute_test_args(members, [".github/workflows/ci.yml"]) == "--workspace"
    assert compute_test_args(members, ["crates/plinth/src/main.rs", "README.md"]) == "-p plinth"
    for file in ["LICENSE", "NOTICE", ".github/workflows/release-sync-website.yml", "bucket/plinth.json"]:
        assert compute_test_args(members, ["crates/plinth/src/main.rs", file]) == "--workspace", file
    assert compute_test_args(members, ["README.md"]) == "--workspace"
    assert compute_test_args(members, ["xtask/src/sparkle.rs"], doc_only=True) == ""
    assert compute_test_args(members, ["crates/plinth/src/main.rs"], doc_only=True) == ""
    render_doc = compute_test_args(members, ["crates/plinth-render/src/lib.rs"], doc_only=True).split()
    assert "plinth-render" in render_doc and "plinth-app" in render_doc
    assert "xtask" not in render_doc and "plinth" not in render_doc
    print("Self-test passed.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="Base git ref/SHA")
    parser.add_argument("--head", help="Head git ref/SHA")
    parser.add_argument("--files", nargs="*", help="Explicit changed file paths")
    parser.add_argument("--doc", action="store_true", help="Filter affected crates to library targets")
    parser.add_argument("--self-test", action="store_true", help="Run built-in unit checks")
    args = parser.parse_args()

    if args.self_test:
        run_self_test()
        return 0

    if args.files is not None:
        files = args.files
    elif args.base and args.head:
        files = git_changed_files(ROOT, args.base, args.head)
    else:
        parser.error("Provide --base and --head, --files, or --self-test")
        return 2

    members = load_members(ROOT)
    print(compute_test_args(members, files, doc_only=args.doc))
    return 0


if __name__ == "__main__":
    sys.exit(main())
