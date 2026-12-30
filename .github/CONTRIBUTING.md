# Contributing to Plinth

English · [简体中文](../docs/zh-CN/CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md)

Plinth is a Markdown editor. Some of its most useful regression tests start as two lines of text and a keystroke. You can contribute a reproduction, a translation, a theme or a code change.

## Report a problem

Search [existing issues](https://github.com/DEEIX-AI/plinth/issues) first. If you find the same problem, add the smallest example that shows something new. Otherwise choose a [bug](https://github.com/DEEIX-AI/plinth/issues/new?template=bug_report.yml), [documentation](https://github.com/DEEIX-AI/plinth/issues/new?template=documentation.yml) or [feature](https://github.com/DEEIX-AI/plinth/issues/new?template=feature_request.yml) form. Follow [SECURITY.md](SECURITY.md) for private reports.

Include the Plinth version, OS and editor view. Replace personal notes with a small test folder. For text input, mention the input method, line endings and selection direction if they matter.

> **Example** — A second Enter at the start of a paragraph adds too many blank lines.
>
> Start with `甲 |乙`, where `|` marks the caret and `¶` marks a newline. Press Enter twice. The expected document is `甲 ¶¶¶|乙`. One Backspace should restore `甲 ¶¶|乙`. Undo should restore the extra newline.

This case lives in [the rich-text command tests](../crates/plinth-richtext/src/commands/tests.rs). A reproduction like this lets a reviewer check both the text and the caret without guessing from a screenshot.

## Start a change

For a new feature or substantial interaction change, open an issue and discuss the scope before starting the implementation. Describe what you’re trying to do and where the current workflow falls short. For changes to file formats, rendering or on-disk data, include a small sample and its expected result. Small fixes and documentation changes can go straight to a pull request. See the [contribution policy in #317](https://github.com/DEEIX-AI/plinth/issues/317).

1. Start from the latest `dev`, the default branch. Fork the repository if you need a place to push your branch. Maintainers fast-forward `main` to a tested `dev` commit to start a release, and the version tag marks the published commit.
2. Create a short-lived branch with `git switch -c fix/paragraph-breaks`. Use a lowercase, hyphenated topic with a prefix such as `feat/`, `fix/`, `perf/`, `refactor/`, `docs/` or `chore/`.
3. Use the same naming convention in linked worktrees. Do not use the `codex/` prefix. See [AGENTS.md](../AGENTS.md) for repository rules.

## Where changes belong

| Content | Location |
| --- | --- |
| Product code and test data | Put fixtures in the owning crate’s `testdata/` directory. Register readers in other crates as described below. |
| Themes, plugins and branding | Maintain examples and author guides in [plinth-extensions](https://github.com/DEEIX-AI/plinth-extensions). Submit community listings to [plinth-registry](https://github.com/DEEIX-AI/plinth-registry). See [schemas](../docs/schemas) and [brand assets](assets/brand). |
| Development commands | Use `cargo xtask`. [Helper scripts](../xtask/scripts) also run directly in CI before Rust is built. |
| Packaging and distribution | [Release guide](../release/README.md), [release tests](../release/tests) and [Scoop manifest](../bucket/plinth.json). |

### Source map

| Area | Crates |
| --- | --- |
| Text and editing | [core](../crates/plinth-core) · [editor](../crates/plinth-editor) |
| Markdown | [markdown](../crates/plinth-markdown) · [richtext](../crates/plinth-richtext) |
| Layout and drawing | [typeset](../crates/plinth-typeset) · [render](../crates/plinth-render) · [cpui](../crates/plinth-cpui) · [emoji](../crates/plinth-emoji) |
| Preview and search | [preview](../crates/plinth-preview) · [syntax](../crates/plinth-syntax) · [search](../crates/plinth-search) |
| Files and processes | [backend](../crates/plinth-backend) · [watch](../crates/plinth-watch) · [server](../crates/plinth-server) · [pty](../crates/plinth-pty) |
| Settings and extensions | [config](../crates/plinth-config) · [theme](../crates/plinth-theme) · [i18n](../crates/plinth-i18n) · [ext](../crates/plinth-ext) · [plugin](../crates/plinth-plugin) |
| Application | [plinth](../crates/plinth) · [app](../crates/plinth-app) · [web](../crates/plinth-web) |
| Builds and updates | [xtask](../xtask) · [version](../crates/plinth-version) · [update](../crates/plinth-update) |

<a id="build"></a>

## Build a development copy

Install rustup. Running Cargo in this checkout selects the [pinned toolchain](../rust-toolchain.toml). Use Xcode Command Line Tools on macOS, MSVC C++ build tools and the Windows SDK on Windows, or a C/C++ toolchain and a linker on Linux. On Ubuntu, CI also installs `zsh`, `fish`, `fonts-dejavu-core`, `fonts-noto-cjk` and `lld` for integration tests.

```sh
cargo build --locked -p plinth -p plinth-pty
cargo run --locked -p plinth -- --version
cargo run --locked -p plinth -- --new-instance crates/plinth-web/assets/en
```

The last command opens the English notebook used by the web demo. Use a disposable copy for tests that change files. `--new-instance` starts a separate process. On macOS, `cargo xtask dev --once` launches the isolated development app. Omit `--once` to rebuild on changes.

### Test isolation

Check `plinth config path`. Before manual tests, clear inherited `PLINTH_CONFIG_PATH`, `PLINTH_LOCK_DIR` and `PLINTH_{CONFIG,STATE,CACHE,LOGS,RUNTIME}_DIR` values. Point `PLINTH_DATA_ROOT` at a dedicated empty directory. Per-directory overrides take priority. Data and State share `state/`. The Windows portable directory and system defaults come last. See [path resolution](../crates/plinth-config/src/files.rs).

### Files and external access

- Use `plinth_backend::fs`. Never redirect a failed remote operation to a local path. Recheck the revision before publishing through `fs::save`. Test hard links, concurrent writes and interrupted saves. Honor ignore rules, skip cloud placeholders, bound reads, handle legacy encodings and report truncated scans.
- Canonicalize local resources with `plinth_config::files::canonicalize` and test symlink escapes. Notes and workspace settings cannot authorize commands, network access or extra paths. Recheck identity, revision, scope and permissions before applying async results. Use exclusive creation and private Unix modes (`0700` directories, `0600` files).
- Use `web::curl` for proxy and platform defaults. Validate document URLs and every redirect, encode parameters and bound time and size. Verify HTTPS downloads and recheck installers before elevation. Test Windows home directories, drive letters and hidden subprocess windows.
- Use protocol time zones on the wire and local time in the UI. Check protocol fixtures in a non-UTC zone and record device results. Handle non-finite numbers explicitly and use `total_cmp` for sorting. Explain exceptions at the call site and add regression tests.

## Test the behavior you changed

Keep originals, recovery copies and caches separate. Preserve originals if recovery fails and confirm permanent deletion separately. Never overwrite a new move target. Lock every affected workspace and report incomplete scans, successes and skips. Check bytes, recovery and messages after failure. Automate repeatable checks in tests, Clippy or xtask.

Start with a test that fails before the fix. For the paragraph example, this command should select one test.

```sh
cargo test --locked -p plinth-richtext --lib m1_11_repeated_enter_and_backspace_at_paragraph_start_lf_and_crlf
```

Check that the runner actually selected the test. Then cover related paths.

If an existing test reproduces the bug, rerun it after the fix. Otherwise, try adding the failing input to a nearby test. Use a second layer when it catches a different failure. For example, a [parser test](../crates/plinth-markdown/src/from_html/tests.rs) can check which clipboard text to keep. An [editor test](../crates/plinth-app/src/app/snapshot/preview/paste.rs) can check that one Undo restores the original text and selection.

Keep cases that protect data, document identity and editing across delayed frames. Check cosmetic changes in the app. Test geometry when it affects what a click selects or whether the caret stays visible. Leave temporary diagnostics out of the patch.

While iterating on Markdown, use `cargo xtask markdown --topics` to find a group and `cargo xtask markdown --topic HR HRKEY` to run the divider cases. For a generated failure, save the [replay command](../docs/zh-CN/markdown-editing-regressions.md) and rerun that sequence after the fix. Run the relevant checks below before submitting.

| Area | Things to verify | Where to start |
| --- | --- | --- |
| Markdown and input | Text, caret, selection and undo with LF and CRLF. For IME, check composition, commit and cancellation. | `cargo xtask markdown --quick` in Bash · [kernel tests](../crates/plinth-richtext/tests/coverage_matrix) · [key replay](../crates/plinth-app/src/app/snapshot/preview/replay.rs) |
| File operations | Check the original and recovery copy after a failed write, a concurrent edit and a partial scan. Try both UI and CLI where applicable. | [Save](../crates/plinth-backend/src/fs/save.rs) · [workspace locks](../crates/plinth-config/src/workspace.rs) |
| UI strings | Update [English](../crates/plinth-i18n/locales/en-US) and [Simplified Chinese](../crates/plinth-i18n/locales/zh-CN) Fluent messages together. Check narrow layouts in both languages. | `cargo test --locked -p plinth-i18n` |
| Themes and plugins | Check both appearances, missing fonts and malformed packages. | [Theme examples](https://github.com/DEEIX-AI/plinth-extensions/tree/main/examples/themes) · [plugin examples](https://github.com/DEEIX-AI/plinth-extensions/tree/main/examples/plugins) |
| Web editor | Build the browser target after changing a shared crate or embedded sample. | `rustup target add wasm32-unknown-unknown` then `cargo check --locked -p plinth-web --target wasm32-unknown-unknown` |
| Performance | Record the input, hardware, display refresh rate and build profile. Compare on the same machine. | `cargo xtask bench` · [measurement protocol](../release/README.md#writing-performance) |

For writing templates, follow the [author guide](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/quickstart.md). Test a local ZIP on a compatible desktop build. Check insertion and undo from F1 and, if provided, the right sidebar. Confirm that switching notes cancels a stale insertion and that disabling the package removes its commands without changing previous edits. Keep example IDs, test folders and nested ZIPs out of published packages.

On macOS and Linux, `cargo xtask test` finds changed crates relative to HEAD and their dependents. After committing, use `cargo xtask test --base HEAD^` for the most recent commit. Use a short temporary path on Unix so socket tests have room for file names.

<details>
<summary><strong>Dependency and fixture changes</strong></summary>

[xtask](../xtask/src/dev.rs) checks the workspace dependency layers. Register a new cross-crate fixture in [embedded-inputs.txt](../xtask/embedded-inputs.txt) and update the [reader cases](../xtask/tests/affected-inputs.json). Changes to package detection should also cover the [dependency workspace](../xtask/tests/dependency-workspace.json).

```sh
cargo test --locked -p xtask dev::tests::metadata
cargo test --locked -p xtask dev::tests::inputs
python3 -B xtask/scripts/affected-crates.py --self-test
```

Both Rust modules run on Unix. The package selector includes each fixture’s crate, registered readers and their dependents. If the crate is gone or a registered reader is missing, it selects the whole workspace.

Use `cargo xtask check-save-failures` on Unix to test interrupted writes with disposable files. By default `cargo xtask check-data-compat` tests `v0.0.8` → committed `HEAD` → `v0.0.8`. To test the index before a commit against both CI baselines, run the following command with the corresponding tags available locally.

```sh
cargo xtask check-data-compat --staged --from v0.0.8 v0.1.2
```

Each tag gets separate temporary data. The command checks drafts, original note bytes, local history and settings. It prints the candidate Git tree so you can compare it with `git write-tree`. Unstaged changes are excluded.

</details>

## Before opening a pull request

Run the checks that cover your changes. [CI](workflows/ci.yml) lists the platform jobs. The full local suite on macOS and Linux is below.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
node release/common/check-release.mjs
node --test release/tests/*.test.mjs
```

For macOS Quick Look changes, run `bash xtask/scripts/check-quick-look.sh` to exercise the Swift controller with the Rust renderer. Run it with `x86_64` under Rosetta for Intel coverage. With a bundled build, open **Settings → General → Finder Quick Look → Manage → Show Sample in Finder**. Press Space and check for “Plinth” above the title. Try switching between `.md` and `.markdown` files with the arrow keys. Record which provider Finder actually used and leave third-party settings unchanged.

On Windows, use `cargo test --locked --workspace --no-fail-fast` for the test step. In PowerShell set `$env:RUSTDOCFLAGS = "-D warnings"` before running Cargo doc. For changes to native macOS APIs, record which of Apple silicon and Intel you exercised. For experimental modules also run `cargo test --locked -p plinth-app --features experimental-modules --lib`.

<a id="pull-request-review"></a>

## Pull request review

Use an imperative English title in printable ASCII, for example `fix(markdown): preserve blank lines when splitting a paragraph`. Target `dev` in your pull request. Under **Change**, link the issue where you discussed the scope. For small fixes and documentation changes, link a related issue if one exists.

Use the [pull request template](pull_request_template.md) to explain the observed behavior, expected result and verification. Include before and after images for visible changes. For changes that touch user files, explain where each file ends up if the operation stops halfway. Distinguish tested platforms from skipped or blocked checks.

After a merge, review `git status` and `git worktree list` before removing the task branch. Keep any worktree with uncommitted files until the work is accounted for.

Each push to `dev` records the build number and full commit ID in [Development build](workflows/dev-build.yml). The number is `git rev-list --first-parent --count HEAD`. A merge commit or squash adds one. Direct commits count too. Reruns keep the same number.

In debug builds, About shows the number and a short commit ID. Copy the version or run `plinth --version` for the full ID. Shallow clones omit the number. Source archives and release builds use the product version alone.

Keep version changes in [VERSION](../VERSION) for release work. Changes to public formats or behavior should update the corresponding behavior test, [schema](../docs/schemas) or [privacy notes](../docs/privacy.md). Keep third-party attributions in [NOTICE](../NOTICE). See the [project license](../LICENSE).

## Collaboration and releases

To enable the optional local checks in a fresh clone, run `git config core.hooksPath .githooks`. The hooks check formatting and release metadata before a commit and verify commit subjects for branches being pushed. Pull requests run read-only CI when ready for review. Maintainers can request the full matrix with the `ci: full` label.

Plinth uses [GPL-3.0-or-later](../LICENSE). Confirm you can contribute your changes under those terms and preserve third-party credits and licenses in [NOTICE](../NOTICE). See the [release guide](../release/README.md) for update verification, archived feeds and recovery checks. Leave release tags and update feeds to the release workflow.
