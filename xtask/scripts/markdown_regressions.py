"""Replay historical Markdown faults in a disposable Git snapshot, never in the checkout."""
import argparse
from collections import Counter
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

REPLAY = "app::snapshot::preview::replay::"
# Keep each fault independent. A compile error or an unrelated panic proves nothing.
FAULTS = [
    (
        "整线选中后组字仍显示横线",
        "plinth-richtext/src/mapping.rs",
        "self.kind == LeafKind::Rule && self.preedit_end.is_some()", "false",
        {
            REPLAY + "rule_revisit::contract::composing_over_a_selected_rule_previews_only_the_replacement":
                'left: "前文---后文"',
            REPLAY + "rule_revisit::contract::composing_over_a_selected_rule_keeps_its_place_while_the_tree_is_shared":
                'left: "前文---后文"',
        },
    ),
    (
        "缓存命中后丢失组字标记",
        "plinth-typeset/src/memo.rs",
        "preedit: std::mem::replace(&mut self.preedit, preedit),", "preedit,",
        {
            "tests::reusing_a_paragraph_distinguishes_composition_from_identical_literal_text":
                "组字标记必须跟随字形",
            REPLAY + "headings::transitions::a_draft_after_splitting_a_fence_places_the_same_preedit_on_a_cache_hit":
                'cause=Rebuild("输入法框")',
        },
    ),
    (
        "长段落相邻编辑后丢失行内格式出口",
        "plinth-richtext/src/mapping/inline.rs",
        "|| bytes > CONTEXT_BYTES", "|| bytes > COMMAND_PARSE_BYTES",
        {
            "session::tests::editing_next_to_a_long_inline_span_keeps_the_current_syntax":
                "left: None\n right: Some(",
            "session::tests::neighboring_edits_cannot_reuse_a_definition_or_escape_a_protected_block":
                "left: None\n right: Some(",
            REPLAY + "inline::references::returning_to_inline_markup_after_a_neighbor_edit_keeps_the_next_character_outside":
                'cause=Input(["选区"])',
        },
    ),
]


def verify(result, cases, injected):
    status = "FAILED" if injected else "ok"
    found = re.findall(r"^test ([\w:]+) \.\.\. (\w+)$", result.stdout, re.M)
    expected = Counter((name, status) for name in cases)
    if not cases or result.returncode != (101 if injected else 0) or Counter(found) != expected:
        raise ValueError(f"Expected exactly one {status} per regression test, got {found}")
    if injected:
        for name, signal in cases.items():
            # Match only the panic of this test, never a neighbouring test's diagnostics.
            failure = result.stdout.partition(f"---- {name} stdout ----\n")[2].split("\n---- ", 1)[0]
            if signal not in failure.partition("panicked at ")[2]:
                raise ValueError(f"Unexpected failure in {name}, expected {signal!r}")


def run(repo, cases, injected):
    command = ["cargo", "test", "--locked", "--quiet", "--lib", "--no-fail-fast",
               "-p", "plinth-app", "-p", "plinth-richtext", "-p", "plinth-typeset",
               "--", "--exact", "--format", "pretty", "--color", "never", *cases]
    env = {k: v for k, v in os.environ.items() if not k.startswith(("PLINTH_", "GIT_"))}
    # Cargo can reuse a faulted build in the developer's checkout if either directory is shared.
    env["CARGO_TARGET_DIR"] = str(repo.parent / "target")
    env["CARGO_BUILD_BUILD_DIR"] = env["CARGO_TARGET_DIR"]
    env["PLINTH_DATA_ROOT"] = str(repo.parent / "data")
    env.pop("RUST_TEST_NOCAPTURE", None)
    result = subprocess.run(command, cwd=repo, env=env, capture_output=True, text=True)
    try:
        verify(result, cases, injected)
    except ValueError:
        print(result.stderr, result.stdout, file=sys.stderr)
        raise


def check(repo):
    for _, rel, old, _, _ in FAULTS:
        path = repo / "crates" / rel
        if path.resolve() != path or path.read_text(encoding="utf-8").count(old) != 1:
            raise ValueError(f"Review the changed injection site in {rel}")
    clean = {name: signal for *_, cases in FAULTS for name, signal in cases.items()}
    run(repo, clean, False)
    print(f"正常版本通过 {len(clean)} 项检查。", flush=True)
    for title, rel, old, new, cases in FAULTS:
        path = repo / "crates" / rel
        original = path.read_bytes()
        if original.count(old.encode()) != 1:
            raise ValueError(f"Injection site changed during the baseline run in {rel}")
        path.write_bytes(original.replace(old.encode(), new.encode()))
        try:
            run(repo, cases, True)
        finally:
            path.write_bytes(original)
        print(f"已复现「{title}」，{len(cases)} 项按预期报错。", flush=True)


def main():
    args = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    args.add_argument("--staged", action="store_true", help="Check the index instead of HEAD")
    ref = ["write-tree"] if args.parse_args().staged else ["rev-parse", "HEAD^{tree}"]
    tree = subprocess.check_output(["git", *ref], text=True).strip()
    print(f"检查 Git 文件树 {tree}，不含未暂存改动。", flush=True)
    with tempfile.TemporaryDirectory(prefix="md-faults-") as tmp:
        root = Path(tmp).resolve()
        repo = root / "source"
        repo.mkdir()
        archive = root / "source.tar"
        subprocess.run(["git", "archive", "--format=tar", "-o", archive, tree], check=True)
        subprocess.run(["tar", "-xf", archive, "-C", repo], check=True)
        check(repo)


if __name__ == "__main__":
    try:
        main()
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        sys.exit(str(error))
