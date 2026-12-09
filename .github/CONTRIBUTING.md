# Contributing to Plinth

Thank you for helping improve Plinth. This guide explains how to propose a change and what a pull
request needs before it can be merged.

## Before You Start

- Search the existing issues and pull requests first.
- Every feature, optimization, or bug-fix pull request should resolve a tracked issue. If none
  exists yet, open one using the issue forms first (and for maintainers/AI agents, claim it with
  an assignee such as `gh issue create --assignee @me` or `gh issue edit <N> --add-assignee @me`
  before writing code).
- For a larger change, such as a new feature, a new module, or a change to the rendering pipeline,
  discuss the design in the issue before writing code.
- Report security problems privately as described in [SECURITY.md](SECURITY.md), not in a public
  issue.

## Branches

- `dev` is the default branch for development. Start each change from the latest `dev` and open
  a pull request targeting `dev`. If you lack write access, push the branch to your fork.
- `main` is the release baseline. When the changes on `dev` are ready to ship, open a release
  pull request from `dev` to `main`. Use a merge commit so the next release starts from shared
  history.
- Name short-lived branches `<type>/<topic>`. Use a short topic in lowercase English, with digits
  as needed and hyphens between words. Choose the prefix by the purpose of the change.

| Prefix | Use | Example |
| --- | --- | --- |
| `feat/` | New features | `feat/workspace-search` |
| `fix/` | Bug fixes, including broken tests | `fix/windows-ci` |
| `perf/` | Performance improvements | `perf/preview-scroll` |
| `refactor/` | Code restructuring | `refactor/reader-cache` |
| `chore/` | Maintenance, dependencies, tooling, or documentation | `chore/update-dependencies` |
| `release/` | Version preparation or temporary maintenance line | `release/v0.2.0` |
| `hotfix/` | Urgent production fixes | `hotfix/update-check` |

Keep each development pull request focused. Merge it into `dev` with a merge commit after the required
checks pass, then remove the task branch once it is no longer needed. Use task branches for
experiments that need to stay out of the next release. Review the full release diff before
promoting `dev` to `main`.

## Versioning and Releases

Plinth follows [Semantic Versioning 2.0.0](https://semver.org/):

- **`0.0.x` (early incubation)**: rapid iteration before the first milestone (`0.1.0`).
- **`0.x.y` (pre-1.0)**: increment `MINOR` for new features or larger changes, and `PATCH` for bug
  fixes and small refinements.
- **`1.x.y` and above (stable)**: increment `MAJOR` for breaking changes, `MINOR` for
  backwards-compatible features, and `PATCH` for backwards-compatible fixes.
- **Prereleases**: use `X.Y.Z-alpha.N`, `X.Y.Z-beta.N`, or `X.Y.Z-rc.N` with a trailing positive
  integer (`N >= 1`), always targeting the next stable version (for example,
  `0.1.0-beta.1` -> `0.1.0-beta.2` -> `0.1.0`).

Follow the [release guide](../release/README.md) when preparing `VERSION`, updating both categorized
changelogs (`### ✨ Feature` / `### ⚡ Optimization` / `### 🐛 Fixed` in `CHANGELOG.md` and
`### ✨ 新功能` / `### ⚡ 优化与性能` / `### 🐛 问题修复` in `CHANGELOG.zh-CN.md`, with Issue or PR
links), and running **Release** from the verified merge commit.

## Setting Up

Plinth builds with the Rust toolchain pinned in `rust-toolchain.toml`, which selects the toolchain
and installs rustfmt and clippy.

```bash
cargo run --release                 # build and run
cargo xtask test                    # test the crates changed since HEAD
```

## Before Opening a Pull Request

CI checks formatting and runs clippy, the tests, and the documentation build on macOS, Linux, and
Windows for every pull request that changes code. Run the same checks locally first; all of them
must pass without warnings:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

If your change can affect startup time, memory use, or scrolling, also run `cargo xtask bench` and
include the results in the pull request.

## Guidelines

- Keep each pull request focused on one change. Do not mix in unrelated refactoring or formatting.
- Run `cargo fmt` before committing. `rustfmt.toml` holds the settings, and CI rejects code that
  is not formatted.
- Add tests for fixed bugs and new behavior. Visual changes use the snapshot tests in `plinth-app`.
- Follow the structure of the surrounding code: put logic in the crate that owns it (see the crate
  table in the [README](../README.md)), and keep platform-specific code behind the existing platform
  modules.
- Avoid new dependencies unless they are clearly needed. Plinth keeps its binary small and its startup
  fast, so every dependency is weighed against that.
- Interface strings live in the Fluent bundles of `plinth-i18n`. Add new strings in both English
  (`en-US`) and Simplified Chinese (`zh-CN`).
- Write comments in a formal, neutral style, wrapped at 100 columns. Describe what the code does and
  why, not how it changed over time.

## Commit Messages

Write commit subjects and pull request titles as `type: subject` or `type(scope): subject`.

- `type` is one of `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`,
  `style`, or `test`, in lowercase.
- An optional scope names one or more areas. Use lowercase letters, digits, and hyphens, with
  commas between areas. Follow the type and optional scope with a colon and one space.
- `subject` describes the change in the imperative mood, in printable ASCII: English letters,
  digits, spaces, and ASCII punctuation such as `,` `.` `;` `(` `)` `"`. Non-ASCII characters,
  such as CJK text, full-width punctuation, or emoji, are rejected.
- The body, if any, is free-form. Explain why the change is needed, and wrap it at 72 columns.

Examples:

- `feat: add a minimap to the editor`
- `fix(markdown): preserve blank lines in lists`
- `fix: keep the cursor column after undo`
- `perf: reuse glyph caches across frames, halving redraw time`
- `docs: explain the release workflow`

Development pull requests are merged into `dev` with a merge commit, so every commit in the branch
stays in the history.
CI checks the title and the subject of every commit in the pull request, and the check fails until
they match. Some subjects that Git and GitHub write themselves are exempt:

- merge commits, for example after merging `dev` into your task branch to resolve conflicts
- reverts written by `git revert` or the GitHub Revert button (`Revert "feat: ..."`)
- autosquash commits (`fixup! ...`, `squash! ...`, `amend! ...`);

To fix a commit subject, reword it with `git commit --amend` or `git rebase -i`, then force-push
your branch.

## Pull Request Review

A maintainer reviews every pull request. Development pull requests targeting `dev` from external
contributors must link the issue they resolve (write `Fixes #123` in the description or link it
under Development); pull requests without a linked issue are automatically converted to Draft until
linked, and drafts inactive for 7 days are closed automatically.

Keep pull requests small and focused on one concern (roughly under 400-500 lines of core changes).
Maintainers may ask you to split large multi-topic pull requests, ask for changes, or close a pull
request that does not fit the project's direction.

The checks "CI" and "Commit messages" must pass before a pull request is merged; a pull request into
`main` must also pass "Source branch" and "Release version".

## License

Your contributions are licensed under the [Apache License, Version 2.0](../LICENSE).
