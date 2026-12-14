# Plinth Private Repository Workflow & Release Rules

This file defines the Git, verification, and cross-repo release rules for working in the **private** repository (`https://github.com/Loosand/plinth`, remote `origin`), which builds and publishes releases to the **public** distribution repository (`https://github.com/DEEIX-AI/plinth`, remote `public`).

## Private Repository Workflow

- **Lightweight workflow on `origin` (`Loosand/plinth`)**:
  - Small changes can be merged directly into `dev` and pushed to `origin/dev`.
  - Larger features or changes worth reviewing in a diff can open a **lightweight PR** on `origin` — no Issue tracking ceremony, strict splitting, or remote CI gates required (local checks are the gate).
- **Keep `public` (`DEEIX-AI/plinth`) source archived at `v0.0.8`**: never push private `v0.1.0+` source branches, code commits, or tags to `public` manually. Only compiled release installers and `update-channels` manifests belong on `DEEIX-AI/plinth`.
- **`public` push guard (`.githooks/pre-push`)**: pushes to `DEEIX-AI/plinth` are blocked by default. Only for intentional `v0.0.8` archive maintenance (such as updating `README*` or `bucket/plinth.json`) from a dedicated archive worktree branched off `public/main`, run `ALLOW_PUBLIC_PUSH=1 git push public <archive-branch>:main` (the hook enforces `refs/heads/main`, `VERSION=0.0.8`, `.github/workflows/auto-close-pr.yml`, and no private `origin/dev` ancestry).
- **macOS proxy note**: in non-login shells on macOS where a system HTTP/HTTPS proxy is active (`scutil --proxy`), pass `HTTPS_PROXY=http://127.0.0.1:7890 HTTP_PROXY=http://127.0.0.1:7890` explicitly to `git` and `gh` commands instead of bypassing network configuration.

## Branches, Commits & CI Policy

- **`dev`** is the primary integration branch in `Loosand/plinth`; **`main`** tracks release baselines if desired.
- **Task branches**: branch from `dev` using `<type>/<topic>` in lowercase English with hyphens (e.g. `feat/workspace-search`, `fix/windows-ci`, `perf/scroll-blit`), and merge/squash locally into `dev` when done.
- **Commit messages**: keep using Conventional Commits in printable ASCII (`type: subject` or `type(scope): subject`, imperative English summary) for clean release history.
- **CI/CD runner budget**: routine pushes and PRs do **not** run remote CI; only `.github/workflows/release.yml` runs automatically when a `v*` tag is pushed to `origin`. `.github/workflows/ci.yml` and `.github/workflows/release-sync-website.yml` are **`workflow_dispatch` only** so routine work never burns private macOS/Windows runner minutes.

## Local Pre-Merge Verification

Run local checks matching your changes before merging into `dev` or tagging a release:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/release.test.mjs
cargo check -p plinth-web --target wasm32-unknown-unknown --locked   # optional if wasm32 target is installed
```

## Cross-Repo Release Pipeline (`Loosand/plinth` -> `DEEIX-AI/plinth`)

- Pushing a version tag (`vX.Y.Z` or `vX.Y.Z-beta.N`) to `origin` (`Loosand/plinth`) triggers `.github/workflows/release.yml`.
- Native runners build macOS, Linux, and Windows packages inside the private repo, then `release/common/publish.mjs` publishes the GitHub Release, checksums, and `update-channels` feeds cross-repo to **`DEEIX-AI/plinth`** using `PUBLIC_RELEASE_TOKEN` (while keeping private source code hidden). Cross-repo releases pass `target_commitish: "release-stub"` (an orphan branch on `DEEIX-AI/plinth` containing only a bilingual download `README.md`) so GitHub's auto-generated `Source code` archives never bundle the `v0.0.8` archive tree or confuse users.
- When `RELEASE_REPO !== SOURCE_REPO`, `releaseNotes()` embeds `CHANGELOG.zh-CN.md` inside a `<details>` block rather than linking to non-existent source blobs on `DEEIX-AI/plinth`.
- Both `CHANGELOG.md` and `CHANGELOG.zh-CN.md` follow categorized release notes (`### ✨ Feature` / `### ⚡ Optimization` / `### 🐛 Fixed` and `### ✨ 新功能` / `### ⚡ 优化与性能` / `### 🐛 问题修复`) validated by `node release/common/check-release.mjs`.

## Repository Conventions

- **Bilingual UI strings**: user-facing Fluent strings live in `crates/plinth-i18n/locales/en-US/` and `crates/plinth-i18n/locales/zh-CN/` and must be added/updated in both languages together.
- **Single version source of truth**: release versions live exclusively in root `VERSION`; do not add per-crate versions in `Cargo.toml`.
- **Keep shipped platform identifiers & update keys stable**: do **not** change `io.github.loosand.plinth` (macOS bundle ID / Sparkle key account), `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode`, or the `PLINTH_UPDATE_PRIVATE_KEY` signing key without an explicit, coordinated migration plan, otherwise existing `v0.0.8` / `v0.1.0-beta.x` installs cannot auto-update seamlessly.
- The official website lives separately in `Loosand/plinth-site`; run `.github/workflows/release-sync-website.yml` manually (or `bash scripts/build-web.sh <path-to-plinth-site>/public/wasm`) for stable releases.
