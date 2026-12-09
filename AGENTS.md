# Plinth Repository Collaboration & Git Rules

This file defines the mandatory Git, commit, verification, and release rules for human and AI contributors working in `https://github.com/DEEIX-AI/plinth`.

## Issue-First Workflow

Before writing code for any feature, optimization, or bug fix:

1. **Search existing open issues first**: check `gh issue list -R DEEIX-AI/plinth --state open` (or GitHub search) to see if an issue already tracks the work.
2. **Create an issue if none exists**: file one following the matching template under `.github/ISSUE_TEMPLATE/` (`bug_report.yml`, `feature_request.yml`, or `documentation.yml`) and claim it immediately via `--assignee @me` (`gh issue create --assignee @me ...`).
3. **Claim an existing open issue**: before starting implementation, assign yourself (`gh issue edit <N> --add-assignee @me`) so progress and ownership stay visible.
4. **Implement and link**: branch from latest `origin/dev`, verify locally, and link the issue in the PR body with `Closes #<N>` or `Fixes #<N>` so merging closes the issue automatically and release notes can reference it directly.

- **Exemptions**: trivial documentation/typo fixes, CI workflow maintenance, and release preparation PRs (`chore: prepare vX.Y.Z`).
- **macOS proxy note**: in non-login shells on macOS where a system HTTP/HTTPS proxy is active (`scutil --proxy`), pass `HTTPS_PROXY` and `HTTP_PROXY` explicitly to `git` and `gh` commands instead of bypassing network configuration.

## Branches and Pull Requests

- **`dev` is the default integration branch**; **`main` is the release baseline**.
- Both `dev` and `main` are protected by repository rulesets:
  - Never commit directly to `dev` or `main` on shared remotes.
  - Never push directly to `dev` or `main`, never force-push shared branches, and never delete `v*` release tags.
- **Task branches**: always branch from the latest `origin/dev` using `<type>/<topic>` in lowercase English with hyphens (for example `feat/workspace-search`, `fix/windows-ci`, `chore/git-workflow`). Allowed prefixes: `feat/`, `fix/`, `perf/`, `refactor/`, `chore/`, `release/`, `hotfix/`.
- **Development PRs**: target `dev`. Keep each PR focused on a single concern. Development PRs are merged into `dev` with a **merge commit** after required checks pass, and head branches are automatically deleted on merge. Keep every commit in the PR clean and self-contained.
- **Release / promotion PRs**: only `DEEIX-AI/plinth:dev` may be merged into `main`, using a **merge commit** (never squash/rebase `dev` into `main`). Every promotion into `main` must advance `VERSION` to an unreleased SemVer string and add matching entries to `CHANGELOG.md` and `CHANGELOG.zh-CN.md`.

## Commit Messages and PR Titles

- Every commit subject and pull request title must use Conventional Commits in printable ASCII:
  - Format: `type: subject` or `type(scope): subject`
  - Allowed `type`: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`
  - Optional `scope`: lowercase letters, digits, and hyphens, comma-separated (`a-z0-9` and `-`)
  - `subject`: imperative English description in printable ASCII only (no CJK characters, full-width punctuation, or emoji)
  - Optional body: explain *why* the change is needed, wrapped at 72 columns
- Exempt subjects: `Revert "..."`, `fixup! ...`, `squash! ...`, `amend! ...`, merge commits, and `Merge ...` titles on `dev -> main` PRs.
- Validate locally before pushing:

```bash
bash scripts/check-commits.sh origin/dev HEAD 'chore: describe your PR title'
```

## Pre-PR Verification

Run the local checks that correspond to your changes before opening or updating a pull request (CI enforces them with warnings denied across macOS, Linux, and Windows):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all                                   # Windows: cargo test --workspace --locked --no-fail-fast
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/release.test.mjs
cargo check -p plinth-web --target wasm32-unknown-unknown --locked   # optional locally if wasm32 target is installed
```

The official website lives separately in `Loosand/plinth-site`. For releases that update the browser playground, run `bash scripts/build-web.sh <path-to-plinth-site>/public/wasm` and commit the updated bundle in `plinth-site`.

## Changelog and Release Notes Standard

- Both `CHANGELOG.md` and `CHANGELOG.zh-CN.md` follow Winc-style categorized release notes under each `## <version> · YYYY-MM-DD` heading (omit empty categories):
  - `CHANGELOG.md`: `### ✨ Feature`, `### ⚡ Optimization`, `### 🐛 Fixed`
  - `CHANGELOG.zh-CN.md`: `### ✨ 新功能`, `### ⚡ 优化与性能`, `### 🐛 问题修复`
- Write one concise, user-facing bullet per change (avoid bundling unrelated changes into one paragraph).
- **Reference rule**: append the resolved Issue link `([#N](https://github.com/DEEIX-AI/plinth/issues/N))` at the end of the bullet when an Issue exists; for internal improvements or fixes with no separate Issue, append the PR link `([#N](https://github.com/DEEIX-AI/plinth/pull/N))`. Separate multiple links with `, `. Never fabricate numbers for historical commits that had no PR or Issue.
- Keep `CHANGELOG.md` and `CHANGELOG.zh-CN.md` strictly aligned across versions, categories, and references. `node release/common/check-release.mjs` validates both structure and categories.
- GitHub Release bodies are generated automatically by `release/common/publish.mjs` from the matching `CHANGELOG.md` version section, followed by the `### ⏬ Download` asset table and a link to `CHANGELOG.zh-CN.md`.

## Repository Conventions

- **Bilingual UI strings**: user-facing Fluent strings live in `crates/plinth-i18n/locales/en-US/` and `crates/plinth-i18n/locales/zh-CN/` and must be added/updated in both languages together.
- **Single version source of truth**: release versions live exclusively in root `VERSION`; do not add per-crate versions in `Cargo.toml`.
- **Keep shipped platform identifiers stable**: do **not** change `io.github.loosand.plinth` (macOS bundle ID / Sparkle key account), `iCloud.io.github.loosand.plinth`, or the Windows MSI `UpgradeCode` without an explicit, coordinated migration plan.
- See `.github/CONTRIBUTING.md` for coding style and `release/README.md` for the full release runbook.
