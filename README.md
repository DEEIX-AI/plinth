# <img src="./docs/brand/mark.svg" width="38" align="center" alt=""> Plinth (Private Development Repository)

[简体中文](./README.zh-CN.md)

This private repository (`Loosand/plinth`, remote `origin`) hosts the active source code for Plinth **`v0.1.0+`**.
The public repository ([DEEIX-AI/plinth](https://github.com/DEEIX-AI/plinth), remote `public`) is archived at `v0.0.8` and remains the public distribution hub for **Releases**, **`update-channels`**, and **Issues**.

---

## Local Development & Verification

Toolchain is pinned via `rust-toolchain.toml`:

```bash
python3 scripts/dev.py                          # macOS hot-reload dev build (isolated dev config/session)
cargo run --release -- <notes-dir>              # run release build against a workspace
cargo xtask test                                # run tests for crates changed since HEAD
cargo xtask test --all                          # full workspace test suite
cargo xtask bench                               # startup, memory, and scroll latency benchmarks
cargo clippy --workspace --all-targets -- -D warnings
node release/common/check-release.mjs           # validate VERSION and bilingual changelogs
node --test release/common/release.test.mjs     # release script unit tests
```

Note: `.github/workflows/ci.yml` is **`workflow_dispatch` only** on this private repository to avoid consuming runner minutes on regular commits. Merge or squash task branches locally into `dev`.

### Measure scrolling and typing

In the desktop app, enable **Developer Mode** under **Settings → General → Application** (`ui.developerMode`, off by default). Open a document to see the panel in the top right of the editor. Use a release build for measurements.

- **FPS and gap** use frame submission timestamps. After 300 ms without a frame the badge switches to Idle and the last readings remain visible. Sparse input can produce low FPS in an on-demand renderer. The system compositor determines which frames reach the display.
- **Long gaps** counts intervals longer than 1.5 refresh periods between consecutive vertical scrolling frames, alongside the total number of such intervals measured. At 120 Hz the threshold is about 12.5 ms. **Reuse** shows the share of scrolling frames that moved existing pixels.
- **Render** bars cover the last 60 frames. The horizontal line marks one refresh period. Red bars exceed the render budget. Orange bars mark long scroll gaps within the render budget. The panel shows the dominant stage and total time of the last slow frame. Skipped counts only attempts that could not acquire a presentation buffer.
- **Input latency** starts when a keyboard or IME event edits the document and ends at frame submission. When a frame includes several edits, timing starts at the earliest event. Input P95 uses a separate history of the last 60 submissions with edits.

P95 means the 95th percentile. The panel samples each frame, updates its readings every 100 ms and includes the final frame when idle. Measurements stay in memory and reset when you switch documents, switch between source and Markdown preview, or close the panel. Drawing the panel adds overhead. Benchmarks disable it by default. To measure its cost, repeat a `PLINTH_BENCH=wheel-preview` run with `PLINTH_BENCH_HUD=1`.

---

## Cross-Repo Release Process (`Loosand/plinth` -> `DEEIX-AI/plinth`)

Pushing any SemVer tag (`vX.Y.Z` or `vX.Y.Z-beta.N`) to `origin` triggers `.github/workflows/release.yml`, builds macOS/Linux/Windows installers in private Actions runners, and publishes the GitHub Release + `update-channels` appcasts directly to **`DEEIX-AI/plinth`** without exposing private source commits.

Checklist before tagging:

1. Update root `VERSION` (e.g. `0.1.0-beta.4` or `0.1.0`).
2. Add matching categorized entries in `CHANGELOG.md` and `CHANGELOG.zh-CN.md`.
3. Verify release metadata locally:
   ```bash
   node release/common/check-release.mjs
   node --test release/common/release.test.mjs
   ```
4. Commit on `dev`, push `origin/dev`, then create and push the annotated tag:
   ```bash
   git tag -a "v$(node release/common/version.mjs)" -m "Release v$(node release/common/version.mjs)"
   git push origin "v$(node release/common/version.mjs)"
   ```
5. For stable `vX.Y.Z` releases, optionally run **Release · Sync website** (`workflow_dispatch`) to update `Loosand/plinth-site`.

### Required GitHub Actions Secrets (`Loosand/plinth`)

Configure at `https://github.com/Loosand/plinth/settings/secrets/actions`:

| Secret | Required For | Notes |
| --- | --- | --- |
| `PUBLIC_RELEASE_TOKEN` | Cross-repo publish | Fine-grained PAT on `DEEIX-AI/plinth` with **Contents: Read and write** |
| `PLINTH_UPDATE_PRIVATE_KEY` | Current builds | Signs prereleases and the default installers for 0.1.0 and later |
| `PLINTH_LEGACY_UPDATE_PRIVATE_KEY` | Legacy builds | Signs 0.0.x maintenance releases and [compatible stable updates](release/update-migration.md) for existing clients |
| `PLINTH_SITE_SYNC_TOKEN` | Website sync (optional) | Fine-grained PAT on `Loosand/plinth-site` with **Contents: Read and write** |
| `APPLE_*` / `SIGN_AND_NOTARIZE_*` | Signed macOS builds (optional) | Same Apple signing secrets if shipping signed/notarized DMGs |

---

## Workspace Crates

| Crate | Responsibility |
| --- | --- |
| `plinth-update` | Shared native appcast addresses and Ed25519 verification for clients and release tooling |
| `plinth-core` | Text buffer (Rope), editing commands, undo stack, word-level diff |
| `plinth-editor` | Document state, file tree, workspace search |
| `plinth-preview` | Markdown parser, note links, image/SVG/PDF/docx/spreadsheet/JSON previews |
| `plinth-typeset` | Live-formatted Markdown layout engine |
| `plinth-richtext` | Rich-text editor kernel: source mapping, geometry, session, commands |
| `plinth-cpui` | CPU-rendered declarative desktop UI layer (layout, hit-testing, cache, widgets) |
| `plinth-render` | Glyph handling, rasterization, and presentation |
| `plinth-watch` | Local workspace file watching |
| `plinth-config` | Configuration, themes, and session state persistence |
| `plinth-i18n` | Interface localization (Fluent bundles in `en-US` / `zh-CN`) |
| `plinth-app` | Desktop application shell, views, and platform integrations |
| `plinth` | Binary entry point |
| `xtask` | Testing, benchmarking, icon sync, and packaging utilities |
