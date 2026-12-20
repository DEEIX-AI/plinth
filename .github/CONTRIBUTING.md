# Contributing to Plinth

English · [简体中文](CONTRIBUTING.zh-CN.md) · [Project map](../docs/README.md) · [Code of conduct](CODE_OF_CONDUCT.md)

Plinth is a Markdown editor. Some of its most useful regression tests start as two lines of text and a keystroke. You can contribute a reproduction, a translation, a theme or a code change.

## Report a problem

Search [existing issues](https://github.com/DEEIX-AI/plinth/issues) first. If you find the same problem, add the smallest example that shows something new. Otherwise choose a [bug](https://github.com/DEEIX-AI/plinth/issues/new?template=bug_report.yml), [documentation](https://github.com/DEEIX-AI/plinth/issues/new?template=documentation.yml) or [feature](https://github.com/DEEIX-AI/plinth/issues/new?template=feature_request.yml) form. Follow [SECURITY.md](SECURITY.md) for private reports.

Include the Plinth version, OS and editor view. Replace personal notes with a small test folder. For text input, mention the input method, line endings and selection direction if they matter.

> **Example** — A second Enter at the start of a paragraph adds too many blank lines.
>
> Start with `甲|乙`, where `|` marks the caret and `¶` marks a newline. Press Enter twice. The expected document is `甲¶¶¶|乙`. One Backspace should restore `甲¶¶|乙`. Undo should restore the extra newline.

This case lives in [the rich-text command tests](../crates/plinth-richtext/src/commands/tests.rs). A reproduction like this lets a reviewer check both the text and the caret without guessing from a screenshot.

## Start a change

For a new feature or substantial interaction change, open an issue and discuss the scope before starting the implementation. Describe what you’re trying to do and where the current workflow falls short. For changes to file formats, rendering or on-disk data, include a small sample and its expected result. Small fixes and documentation changes can go straight to a pull request. See the [contribution policy in #317](https://github.com/DEEIX-AI/plinth/issues/317).

1. Start from the latest `dev`, the default branch. Fork the repository if you need a place to push your branch. Maintainers fast-forward `main` to the exact tagged commit after verifying the signed release.
2. Create a short-lived branch with `git switch -c fix/paragraph-breaks`. Use a lowercase, hyphenated topic with a prefix such as `feat/`, `fix/`, `perf/`, `refactor/`, `docs/` or `chore/`.
3. Read [AGENTS.md](../AGENTS.md) and any module-specific notes. Keep the change focused enough to show which behavior it affects.

<a id="build"></a>

## Build a development copy

Install rustup. Running Cargo in this checkout selects the [pinned toolchain](../rust-toolchain.toml). Use Xcode Command Line Tools on macOS, MSVC C++ build tools and the Windows SDK on Windows, or a C/C++ toolchain and a linker on Linux. On Ubuntu, CI also installs `zsh`, `fish`, `fonts-dejavu-core`, `fonts-noto-cjk` and `lld` for integration tests.

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance examples/workspace
```

The last command opens a small linked notebook. Use a disposable copy for tests that move, overwrite or delete files. `--new-instance` starts another process. For isolated settings and backups, set `PLINTH_DATA_ROOT` to an empty temporary directory and check for [more specific overrides](../docs/specs/storage-spec.md). On macOS, `python3 scripts/dev.py --once` launches the isolated development app. Omit `--once` to rebuild on changes.

## Test the behavior you changed

Start with a test that fails before the fix. For the paragraph example, this command should select one test.

```sh
cargo test --locked -p plinth-richtext --lib m1_11_repeated_enter_and_backspace_at_paragraph_start_lf_and_crlf
```

Check that the runner actually selected the test. Then cover related paths.

| Area | Things to verify | Where to start |
| --- | --- | --- |
| Markdown and input | Text, caret, selection and undo with LF and CRLF. For IME, check composition, commit and cancellation. | `scripts/check-markdown-editor.sh --quick` in Bash · [behavior matrix](../docs/specs/richtext-matrix.md) |
| File operations | Check the original and recovery copy after a failed write, a concurrent edit and a partial scan. Try both UI and CLI where applicable. | [File safety](../docs/specs/safety-and-platform-invariants.md) · [workspaces](../docs/specs/workspace-spec.md) |
| UI strings | Update [English](../crates/plinth-i18n/locales/en-US) and [Simplified Chinese](../crates/plinth-i18n/locales/zh-CN) Fluent messages together. Check narrow layouts in both languages. | `python3 scripts/language-packs.py check` · `python3 -B scripts/test-language-packs.py` |
| Themes and plugins | Check both appearances, missing fonts and malformed packages. | [Theme authoring](../skills/plinth-theme-author/SKILL.md) · [plugin examples](../docs/examples/plugins) |
| Web editor | Build the browser target after changing a shared crate or embedded sample. | `rustup target add wasm32-unknown-unknown` then `cargo check --locked -p plinth-web --target wasm32-unknown-unknown` |
| Performance | Record the input, hardware, display refresh rate and build profile. Compare on the same machine. | `cargo xtask bench` · [measurement protocol](../docs/specs/writing-performance.md) |

On macOS and Linux, `cargo xtask test` finds changed crates relative to HEAD and their dependents. After committing, use `cargo xtask test --base HEAD^` for the most recent commit. Use a short temporary path on Unix so socket tests have room for file names.

<details>
<summary><strong>Dependency and fixture changes</strong></summary>

[xtask](../xtask/src/dev.rs) checks the workspace dependency layers. Register a new cross-crate fixture in [embedded-inputs.txt](../xtask/embedded-inputs.txt) and update the [reader cases](../xtask/tests/affected-inputs.json). Changes to package detection should also cover the [dependency workspace](../xtask/tests/dependency-workspace.json).

```sh
cargo test --locked -p xtask dev::tests::metadata
cargo test --locked -p xtask dev::tests::inputs
python3 -B scripts/affected-crates.py --self-test
```

The two Rust test modules run on Unix. An unrecognized input under `testdata/` selects the whole workspace.

</details>

## Before opening a pull request

Run the checks that cover your changes. [CI](workflows/ci.yml) lists the platform jobs. The full local suite on macOS and Linux is below.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/*.test.mjs
```

On Windows, use `cargo test --locked --workspace --no-fail-fast` for the test step. In PowerShell set `$env:RUSTDOCFLAGS = "-D warnings"` before running Cargo doc. For changes to native macOS APIs, record which of Apple silicon and Intel you exercised. For experimental modules also run `cargo test --locked -p plinth-app --features experimental-modules --lib`.

<a id="pull-request-review"></a>

## Pull request review

Use an imperative English title in printable ASCII, for example `fix(markdown): preserve blank lines when splitting a paragraph`. Target `dev` in your pull request. Under **Change**, link the issue where you discussed the scope. For small fixes and documentation changes, link a related issue if one exists.

Use the [pull request template](pull_request_template.md) to explain the observed behavior, expected result and verification. Include before and after images for visible changes. For changes that touch user files, explain where each file ends up if the operation stops halfway. Distinguish tested platforms from skipped or blocked checks.

After a merge, review `git status` and `git worktree list` before removing the task branch. Keep any worktree with uncommitted files until the work is accounted for.

Keep version changes in [VERSION](../VERSION) for release work. Changes to public formats or behavior should update the corresponding [specification](../docs/specs), [schema](../docs/schemas) or [privacy notes](../docs/privacy.md). Keep third-party attributions in [NOTICE](../NOTICE). See the [project license](../LICENSE).

## Collaboration and releases

To enable the optional local checks in a fresh clone, run `git config core.hooksPath .githooks`. The hooks check formatting and release metadata before a commit and verify commit subjects for branches being pushed. Pull requests run read-only CI when ready for review. Maintainers can request the full matrix with the `ci: full` label.

Plinth uses [GPL-3.0-or-later](../LICENSE). Confirm you can contribute your changes under those terms and preserve third-party credits and licenses in [NOTICE](../NOTICE). See the [release guide](../release/README.md) for the signing tracks and recovery checks. Leave release tags and update feeds to the release workflow.
