# Releasing Plinth (Private Build -> Public Distribution)

Plinth builds and packages releases inside the **private** source repository (`Loosand/plinth`, remote `origin`) and publishes installers, checksums, and update feeds cross-repo to the **public** distribution repository (`DEEIX-AI/plinth`, remote `public`) without exposing private `v0.1.0+` source code.

## Cross-Repo Release Runbook

### 1. Prepare `VERSION` and bilingual changelogs

1. Land changes on `dev` (or a `release/*` branch for hotfixes) after local verification.
2. Update root `VERSION` to an unused version (`X.Y.Z` for stable, `X.Y.Z-beta.N` for beta).
3. Add matching `## <version> · YYYY-MM-DD` sections at the top of both `CHANGELOG.md` and `CHANGELOG.zh-CN.md`:
   - English headings: `### ✨ Feature`, `### ⚡ Optimization`, `### 🐛 Fixed`
   - Chinese headings: `### ✨ 新功能`, `### ⚡ 优化与性能`, `### 🐛 问题修复`
   - Write for people using Plinth. Lead with the feature or task and describe what the reader can do in one short sentence. For a fix, name the situation and the new behavior. Keep both languages aligned and cover only changes available in the release build.
   - Omit empty categories; omit external Issue/PR links when internal or unavailable (`release/common/publish.mjs` handles private-to-public notes cleanly).
4. Run full local verification before committing and tagging:

   ```bash
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo xtask test --all
   RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
   node release/common/check-release.mjs
   node --test release/common/release.test.mjs
   git ls-remote --tags origin "refs/tags/v$(node release/common/version.mjs)"
   ```

   The tag lookup on `origin` must return empty before creating the tag.

### 2. Commit, tag, and trigger `Release` on `origin`

Routine pushes and PRs do **not** run CI. Pushing a version tag (`vX.Y.Z` or `vX.Y.Z-beta.N`) to `origin` triggers `.github/workflows/release.yml`:

```bash
version="$(node release/common/version.mjs)"
tag="v$version"
git push origin dev
# For stable releases, keep main synced with the release baseline if desired:
# git push origin dev:main
git tag -a "$tag" -m "Release $tag"
git push origin "$tag"
```

You can also trigger `.github/workflows/release.yml` manually via `workflow_dispatch`:
- Leave all inputs empty to run an **artifact-only** build for the selected ref (no GitHub Release published).
- Pass `release_tag=vX.Y.Z` to re-run packaging/publishing in that existing tag's context.
- Pass `expected_version` and `expected_sha` on `main` / `release/*` to validate, build, create the tag, and publish.

### 3. Verify the published release on `DEEIX-AI/plinth`

Watch the workflow on `origin` (`Loosand/plinth`), then verify the published release on `DEEIX-AI/plinth`:

```bash
gh run list -R Loosand/plinth --workflow release.yml --limit 5
gh run watch <run-id> -R Loosand/plinth --exit-status
gh release view "v$version" -R DEEIX-AI/plinth --json tagName,isDraft,isPrerelease,publishedAt,assets,url
```

`publish.mjs` verifies that `RELEASE_REPO` (`DEEIX-AI/plinth`) receives all expected platform assets, `SHA256SUMS`, and signed appcasts, ensures the orphan `release-stub` branch exists on `DEEIX-AI/plinth` and passes `target_commitish: "release-stub"` (so GitHub's auto-generated `Source code` archives contain only a tiny download notice rather than the frozen `v0.0.8` `main` branch), and embeds `CHANGELOG.zh-CN.md` inside a `<details>` block (instead of linking to private source blobs).

### 4. Post-release steps (stable releases)

- **Sync website (`Loosand/plinth-site`)**: manually dispatch `.github/workflows/release-sync-website.yml` on `origin` (`gh workflow run release-sync-website.yml -R Loosand/plinth --ref "v$version" -f "release_tag=v$version"`), or run `bash scripts/build-web.sh <path-to-plinth-site>/public/wasm` locally with the `wasm-bindgen` version pinned in `Cargo.lock`.
- **Scoop manifest (`bucket/plinth.json`)**: if updating Scoop on `public` (`DEEIX-AI/plinth`), use a dedicated worktree branched from `public/main` (`v0.0.8` archive), run `node <origin-repo>/release/windows/scoop.mjs --version <version> --checksums <path-to-SHA256SUMS> --manifest <public-worktree>/bucket/plinth.json` (so it uses the latest script rather than the frozen `v0.0.8` copy on `public/main`), and push from that worktree with `ALLOW_PUBLIC_PUSH=1 git push public <archive-branch>:main`.

## Writing performance

Follow the [writing performance standard](../docs/specs/writing-performance.md) for the local release review. Compare a clean candidate with a fixed baseline from the same machine. Keep the complete JSONL and the separate stress history together.

## Versioning and Update Channels

Plinth follows [Semantic Versioning 2.0.0](https://semver.org/) with root `VERSION` as the single source of truth:

- **Core versions**: `0.0.x` during early incubation, `0.x.y` before `1.0.0`, `1.x.y` for stable API/UX lines.
- **Prereleases**: `X.Y.Z-alpha.N`, `X.Y.Z-beta.N`, or `X.Y.Z-rc.N` with a trailing positive integer (`N >= 1`), e.g. `0.1.0-beta.1` -> `0.1.0-beta.2` -> `0.1.0`. Windows MSI maps the trailing integer to its 4th numeric field (`major.minor.patch.N`).
- **Update feeds**:
  - **Stable (`X.Y.Z`)**: `https://github.com/DEEIX-AI/plinth/releases/latest/download/appcast-*.xml`. Publishing a newer stable release marks it as GitHub `latest` on `DEEIX-AI/plinth` and syncs the stable appcasts to `update-channels` (`beta/`) so beta users graduate smoothly.
  - **Beta (`X.Y.Z-beta.N`, `alpha`, `rc`)**: `https://raw.githubusercontent.com/DEEIX-AI/plinth/update-channels/beta/appcast-*.xml`. `publish.mjs` syncs beta appcasts onto the orphan `update-channels` branch of `DEEIX-AI/plinth`.

## Workflow & Directory Layout

| Path | Contents |
| --- | --- |
| `.github/workflows/release.yml` | Entry point (`v*` tag push or manual dispatch): prepare, platform builds, and cross-repo publish |
| `.github/workflows/release-{prepare,macos,linux,windows}.yml` | Reusable jobs called by `release.yml` |
| `.github/workflows/release-sync-website.yml` | Manual (`workflow_dispatch`) WASM rebuild and fallback metadata sync to `Loosand/plinth-site` |
| `.github/workflows/ci.yml` | Manual (`workflow_dispatch`) multi-platform CI check suite |
| `.github/actions/build-setup/` | Shared source check and Rust toolchain setup |
| `release/macos/` | `package.sh` (app, dmg, appcast), `verify.sh`, Apple signing setup |
| `release/linux/` | `baseline.{env,sh}`, `verify-baseline.sh` (`glibc >= 2.28`), `target.sh`, `package.sh` (AppImage, deb), `rpm/`, `arch/`, desktop entry, AppRun |
| `release/windows/` | `package.ps1` (NSIS, MSI, portable zip), `sign.ps1`, `verify.ps1`, installer templates, `scoop.mjs` |
| `release/common/` | Shared scripts: `version.mjs`, `config.mjs`, `check-release.mjs`, `update-signing.mjs`, `collect-assets.mjs`, `publish.mjs` |

## Required & Optional Secrets (`Loosand/plinth`)

Configure Actions secrets in **`Loosand/plinth`** (not in `DEEIX-AI/plinth`):

| Secret | Scope | Purpose |
| --- | --- | --- |
| `PLINTH_UPDATE_PRIVATE_KEY` | Required | Base64-encoded 32-byte Ed25519 Sparkle seed (`io.github.loosand.plinth`) signing all update packages & appcasts. **Never change across releases.** |
| `PUBLIC_RELEASE_TOKEN` | Required for publishing | Fine-grained PAT with `Contents: Read and write` on `DEEIX-AI/plinth` used by `publish.mjs` to create releases and update `update-channels`. |
| `PLINTH_SITE_SYNC_TOKEN` | Website sync | Fine-grained PAT with `Contents: Read and write` on `Loosand/plinth-site` used by `release-sync-website.yml`. |
| `SIGN_AND_NOTARIZE_*` / `APPLE_*` | Optional (macOS) | External or local Apple Developer ID signing & notarization credentials (otherwise ad-hoc signed). |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Optional (Windows) | Base64 PFX & password for Authenticode signing (otherwise unsigned installers). |

Do **not** change shipped platform identifiers (`io.github.loosand.plinth`, `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode` `613AD7CC-CBDD-5750-8C4F-4BEA3E98D506`) or `PLINTH_UPDATE_PRIVATE_KEY` without a coordinated migration plan.

The [update signing migration plan](update-migration.md) records the incompatible signing keys shipped before and after beta.4. Release preparation checks the candidate key against installed clients. Publication verifies staged feeds and payloads using pinned public keys, sets the channel when publishing the draft and checks the returned release before syncing feeds. Beta publication leaves the legacy `releases/download/beta` assets alone. Check the actual `releases/latest` target separately from the fixed 0.0.8 release. Changing that target affects clients in both signing groups.

### File managers and default apps

Plinth remains available in **Open With**. Users choose the default Markdown app through the operating system. Installing Plinth no longer adds separate file or folder commands to Explorer, Dolphin or Nemo by default.

- **Windows Setup** offers separate file and folder checkboxes. For silent installs, pass `/FILEMENU=1` or `/FOLDERMENU=1` before `/D=…`. Pass `0` to disable either choice. Omitted switches keep previous explicit choices. The old `/MARKDOWN` switch is retired. `/FILETYPES` still controls additional Open With listings.
- **Windows MSI** offers the same choices in the feature tree. For example, `ADDLOCAL=Main,FileMenu` installs the app with only the file command. Use `FolderMenu` for folders and their backgrounds, and `REMOVE=FileMenu,FolderMenu` to disable both on an installed copy. The former `MarkdownAssociation` feature is retired. Both installers request bottom placement for enabled commands. Explorer controls final ordering.
- **macOS** advertises Markdown, text and folders as alternate document types. Test dragging those items onto the Dock icon. Other data types may no longer be accepted there. The existing Finder service remains under **System Settings → Keyboard → Keyboard Shortcuts → Services**.
- **Linux** deb, RPM and Arch packages include optional templates. Run `/usr/share/plinth/file-manager/configure enable dolphin files` as the desktop user. Choose `dolphin` or `nemo` and `files`, `folders` or `all`. Run `/usr/share/plinth/file-manager/configure disable dolphin all` before uninstalling to remove that user's Dolphin links. Otherwise the links become inactive and work again on reinstall. AppImage installs no menus.

### Windows MSI migration ([#312](https://github.com/DEEIX-AI/plinth/issues/312))

The old family `00FDC6A5-D527-59AE-B4A5-E051B25222F3` is Winc's. Plinth now uses UUIDv5(DNS, `io.github.loosand.plinth`) for both channels. Keep the old family **detect-only**. The installer adds only known Plinth product codes to the normal major upgrade, before feature migration and transactional removal. Unknown builds and Winc stay installed.

- The allowlist in `windows/installer.wxs` comes from the MSI `Property` table of the [published x64 installers](https://github.com/DEEIX-AI/plinth/releases) for 0.0.1–0.0.8 and 0.1.0-beta.2–4. Beta.1 had no published MSI. Verify the release SHA-256, `ProductName`, `Manufacturer`, `UpgradeCode` and `ProductCode` before adding any other historical package. Rebuilding a tag generates a different product code.
- Ship the installer and updater guard together in fresh releases for both channels, preferably stable first. Keep the MSI marker, signed feeds and install path unchanged. New MSI clients skip the old packages when switching channels. Roll back by shipping a corrected build under the new family. Never repoint a feed to a shared-family MSI.
- Run `windows/verify.ps1` on a clean Windows runner. Before rollout, also check both install orders with Winget Winc and the new MSI on Windows 11. Upgrade each app and uninstall each independently. Check both Start menu entries, executables and installed versions. Test silent updates from 0.0.8 and beta.4 in a custom directory with optional file associations enabled.
- Old packages can still remove each other. If an app is already missing, install the fixed Plinth MSI first, then reinstall Winc if needed. Until a fixed MSI ships, use the Plinth portable ZIP in a separate directory. For unpublished Plinth builds, remove the old Plinth entry manually before migrating.

## Artifacts & Failure Recovery

- **Built assets (`Plinth-<version>-`)**: `macos-arm64.dmg`, `macos-x64.dmg`, `linux-x64.{AppImage,deb,rpm}`, `linux-arm64.{AppImage,deb,rpm}`, `windows-x64{-setup.exe,.msi,-portable.zip}`, `windows-arm64{-setup.exe,.msi,-portable.zip}`, stable Arch packages (`plinth-<version>-1-{x86_64,aarch64}.pkg.tar.zst`), plus six `appcast-*.xml` files and `SHA256SUMS`.
- **Transient runner/upload failure**: `gh run rerun <run-id> -R Loosand/plinth --failed`.
- **Existing tag without release**: verify `origin` tag points to the intended commit, then run `gh workflow run release.yml -R Loosand/plinth --ref "refs/tags/$tag" -f "release_tag=$tag"`.
- **Source bug found after tagging**: bump `VERSION`, fix on `dev`, and push a fresh tag rather than moving an already-built tag.
