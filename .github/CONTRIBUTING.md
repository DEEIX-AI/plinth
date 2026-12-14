# Plinth Private Repository Development Guide

All active development (`v0.1.0+`) happens in the **private** repository (`Loosand/plinth`, remote `origin`). The **public** repository (`DEEIX-AI/plinth`, remote `public`) stays archived at `v0.0.8` for source code and hosts compiled installers, checksums, and `update-channels` feeds only.

## Dual-Remote Policy

- **`origin` (`https://github.com/Loosand/plinth`)**: private development, feature branches, tags, and CI/release workflows.
- **`public` (`https://github.com/DEEIX-AI/plinth`)**: public release distribution target only. Never push private `v0.1.0+` source branches, code commits, or source tags to `public` manually.
- **Local push guard (`.githooks/pre-push`)**: blocks pushes to `public` by default unless `ALLOW_PUBLIC_PUSH=1` is set on a verified `v0.0.8` archive commit (`refs/heads/main` only, for README / Scoop archive maintenance).

## Branches & Lightweight Pull Requests

- **`dev`** is the primary integration branch on `origin`.
- **`main`** tracks release baselines when preparing stable or beta releases.
- **Task branches**: branch from `dev` using `<type>/<topic>` in lowercase English with hyphens (e.g. `feat/workspace-search`, `fix/windows-ci`, `perf/scroll-blit`, `refactor/render-layer`).

| Prefix | Use | Example |
| --- | --- | --- |
| `feat/` | New features | `feat/workspace-search` |
| `fix/` | Bug fixes | `fix/windows-ci` |
| `perf/` | Performance improvements | `perf/preview-scroll` |
| `refactor/` | Code restructuring | `refactor/render-layer` |
| `chore/` | Maintenance, dependencies, tooling, or docs | `chore/update-dependencies` |
| `release/` | Version preparation or maintenance line | `release/v0.1.0` |
| `hotfix/` | Urgent release fixes | `hotfix/update-check` |

- **Lightweight collaboration**:
  - Small changes can be merged directly into `dev` and pushed to `origin/dev` after local verification.
  - Larger features or changes worth reviewing in a diff can open a lightweight PR on `origin` — no Issue tracking ceremony, strict line-count splitting, or remote CI gates required.
  - Routine pushes and PRs do **not** trigger remote CI; only `v*` tag pushes run `.github/workflows/release.yml` automatically (`.github/workflows/ci.yml` is `workflow_dispatch` only).

## Commit Messages

Every non-merge commit must use Conventional Commits in printable ASCII, verified locally by `.githooks/pre-push` (`scripts/check-commits.sh`):

- Format: `type: subject` or `type(scope): subject`
- Allowed `type`: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`
- Optional `scope`: lowercase letters, digits, hyphens, comma-separated
- `subject`: imperative English summary in printable ASCII (no CJK or emoji)
- Exempt subjects: merge commits, `Revert "..."`, `fixup! ...`, `squash! ...`, `amend! ...`

Examples:

- `feat(ui): align Windows custom title bar above writing card`
- `fix(markdown): preserve blank lines in lists`
- `perf: reuse glyph caches across frames`

## Local Verification

Local checks serve as the quality gate before merging into `dev` or tagging a release:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
node release/common/check-release.mjs
node --test release/common/release.test.mjs
cargo check -p plinth-web --target wasm32-unknown-unknown --locked   # optional if wasm32 target is installed
```

For performance-sensitive changes (startup, memory, scrolling), also run `cargo xtask bench`.

## Repository Conventions

- **Versioning & Releases**: release version lives solely in root `VERSION`; do not add per-crate versions in `Cargo.toml`. Follow [release/README.md](../release/README.md) when preparing a release.
- **Bilingual UI strings**: user-facing Fluent strings live in `crates/plinth-i18n/locales/en-US/` and `crates/plinth-i18n/locales/zh-CN/` and must be updated together.
- **Keep shipped platform identifiers & update keys stable**: never change `io.github.loosand.plinth` (macOS bundle ID / Sparkle account), `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode`, or `PLINTH_UPDATE_PRIVATE_KEY` without an explicit migration plan.
- **Dependencies & comments**: avoid unnecessary dependencies to keep the binary small and startup fast; write comments describing what the code does and why.
