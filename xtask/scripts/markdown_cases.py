"""Review old plinth-case steps without replaying them or printing their text.

The Rust runner validates Markdown structure and action semantics. Here we
compare the marked JSON blocks across files, including optional assertions.
"""
import json
import os
from pathlib import Path
import subprocess
import sys

GUIDE = Path("docs/zh-CN/markdown-editing-regressions.md")
SHEETS = Path("crates/plinth-app/testdata/markdown-cases")
LIMIT = 64 * 1024


def baseline(base):
    files = subprocess.check_output(
        ["git", "ls-tree", "-lrz", base, "--", GUIDE, SHEETS]
    )
    for entry in files.split(b"\0"):
        if not entry:
            continue
        info, raw = entry.split(b"\t", 1)
        path = Path(os.fsdecode(raw))
        if path != GUIDE and (path.parent != SHEETS or path.suffix.lower() != ".md"):
            continue
        mode, kind, oid, size = info.split()
        if kind != b"blob" or not mode.startswith(b"100") or int(size) > LIMIT:
            raise ValueError(f"Expected a regular file of at most 64 KiB at {ascii(str(path))}")
        yield path, subprocess.check_output(["git", "cat-file", "blob", oid.decode()])


def working_files():
    if SHEETS.is_symlink():
        raise ValueError("Expected a regular sample directory")
    files = [GUIDE]
    if SHEETS.exists():
        files.extend(sorted(p for p in SHEETS.iterdir() if p.suffix.lower() == ".md"))
    for path in files:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected a regular file at {ascii(str(path))}")
        with path.open("rb") as source:
            yield path, source.read(LIMIT + 1)


def collect(files, label):
    result = {}
    for path, raw in files:
        location = f"{label} {ascii(str(path))}"
        if len(raw) > LIMIT:
            raise ValueError(f"File exceeds 64 KiB at {location}")
        lines = iter(enumerate(raw.decode().replace("\r\n", "\n").split("\n"), 1))
        for number, line in lines:
            if line != "```plinth-case":
                continue
            at = f"{location}:{number}"
            body = []
            for _, line in lines:
                if line == "```":
                    break
                body.append(line)
            else:
                raise ValueError(f"Unclosed case at {at}")
            try:
                case = json.loads("\n".join(body))
                title, initial, steps = case["title"], case["initial"], case["steps"]
                if not isinstance(title, str) or not isinstance(steps, list) or not steps:
                    raise ValueError()
            except (KeyError, ValueError, TypeError, RecursionError):
                raise ValueError(f"Invalid case at {at}") from None
            if title in result:
                raise ValueError(f"Duplicate case at {at} and {result[title][0]}")
            result[title] = (at, initial, steps)
    if not result:
        raise ValueError(f"No writing cases in {label}")
    return result


def compare(old, new):
    changed = 0
    for title, (at, initial, steps) in old.items():
        if title not in new:
            print(f"Missing case from {at}")
            changed += 1
            continue
        current, start, actions = new[title]
        if initial != start:
            print(f"Initial text changed at {current} (from {at})")
            changed += 1
            continue
        for index, step in enumerate(steps):
            if index >= len(actions) or actions[index] != step:
                print(f"Changed or removed step {index + 1} at {current} (from {at})")
                changed += 1
                break
    if changed:
        raise ValueError(f"Review {changed} changed or missing cases")
    print(f"Verified {len(old)} previous cases, {len(new) - len(old)} new cases.")


if __name__ == "__main__":
    try:
        compare(collect(baseline(sys.argv[1]), "base"), collect(working_files(), "working tree"))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
