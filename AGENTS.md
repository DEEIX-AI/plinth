# Plinth Repository Collaboration & Git Rules

This file defines the mandatory Git, commit, verification, and release rules for human and AI contributors working in `https://github.com/DEEIX-AI/plinth`.

## Branches and Pull Requests

- **`dev` is the default integration branch**; **`main` is the release baseline**.
- Both `dev` and `main` are protected by repository rulesets:
  - Never commit directly to `dev` or `main` on shared remotes.
  - Never push directly to `dev` or `main`, never force-push shared branches, and never delete `v*` release tags.
- **Task branches**: always branch from the latest `origin/dev` using `<type>/<topic>` in lowercase English with hyphens (for example `feat/workspace-search`, `fix/windows-ci`, `chore/git-workflow`). Allowed prefixes: `feat/`, `fix/`, `perf/`, `refactor/`, `chore/`, `release/`, `hotfix/`.
- **Development PRs**: target `dev`. Keep each PR focused on a single concern. Development PRs are **squash-merged** into `dev` after required checks pass, and head branches are automatically deleted on merge.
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
python3 scripts/wasm-assets.py check
```

If any file listed in `INPUT_PATHS` of `scripts/wasm-assets.py` changes (including `Cargo.toml`, `CHANGELOG*.md`, or `crates/`), rebuild and stage the checked-in website bundle before committing:

```bash
bash scripts/build-web.sh
```

## Repository Conventions

- **Bilingual UI strings**: user-facing Fluent strings live in `crates/plinth-i18n/locales/en-US/` and `crates/plinth-i18n/locales/zh-CN/` and must be added/updated in both languages together.
- **Single version source of truth**: release versions live exclusively in root `VERSION`; do not add per-crate versions in `Cargo.toml`.
- **Keep shipped platform identifiers stable**: do **not** change `io.github.loosand.plinth` (macOS bundle ID / Sparkle key account), `iCloud.io.github.loosand.plinth`, or the Windows MSI `UpgradeCode` without an explicit, coordinated migration plan.
- See `.github/CONTRIBUTING.md` for coding style and `release/README.md` for the full release runbook.
