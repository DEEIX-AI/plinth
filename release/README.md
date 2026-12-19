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
   node --test release/common/*.test.mjs
   git ls-remote --tags origin "refs/tags/v$(node release/common/version.mjs)"
   ```

   The tag lookup on `origin` must return empty before creating the tag.

   To inspect one job locally, run `node release/common/collect-assets.mjs --platform linux-x64 --plan`. This reads `VERSION` and prints the upload name and optional packages without building or publishing anything. Set `PLINTH_UPDATE_TRACK=legacy` to inspect the legacy job of a dual release. The workflow regression tests use Ruby's standard YAML library. They report a skip locally if Ruby is absent and are required on Linux CI.

### 2. Commit, tag, and trigger `Release` on `origin`

Push the candidate commit to `origin` first. Routine pushes and PRs keep CI manual. For a stable publication, dispatch [CI](../.github/workflows/ci.yml) on the candidate ref and wait for it to finish. Use the source branch that actually contains the approved commit.

```bash
git push origin dev
sha="$(git rev-parse HEAD)"
version="$(node release/common/version.mjs)"
tag="v$version"
# Stable candidates only
gh workflow run ci.yml -R Loosand/plinth --ref dev
gh run list -R Loosand/plinth --workflow ci.yml --commit "$sha"
```

Run the following read-only check before tagging. The latest manual run for that exact SHA must pass Changes, both lint jobs, all three platform tests and the CI summary. The workflow checks before automatic tag creation and the publisher checks again before public writes. Drafts, prereleases and artifact-only builds keep their existing CI policy. Preserve the independent [update compatibility check](update-migration.md).

```bash
GH_REPO=Loosand/plinth SOURCE_SHA="$sha" node release/common/main-release.mjs
gh api repos/DEEIX-AI/plinth/private-vulnerability-reporting --jq .enabled
```

Record the Intel Mac result separately. `passed` means the macOS job ran Intel tests under Rosetta with at least one passing test. `skipped` means the test step did not run. `not recorded` means the run lacks a separate test result, as in older workflows. Neither missing case counts as Intel coverage. Record native device upgrades separately.

Check the [public reporting instructions](https://github.com/DEEIX-AI/plinth/security) as a regular user. If private reporting is disabled, confirm that a private contact route is visible and monitored. Escalate a missing route to the distribution repository administrator.

Pushing a version tag to `origin` triggers the release workflow. Tag the verified SHA explicitly.

```bash
git tag -a "$tag" "$sha" -m "Release $tag"
git push origin "$tag"
```

You can also trigger `.github/workflows/release.yml` manually via `workflow_dispatch`:
- Leave all inputs empty on a **branch** to run an **artifact-only** build. Selecting a version tag enters the release path even with empty inputs.
- Pass `release_tag=vX.Y.Z` to re-run packaging/publishing in that existing tag's context.
- Pass `expected_version` and `expected_sha` on `main` / `release/*` to validate, build, create the tag, and publish.

On the release path, `draft=true` can still create a tag and upload assets to a draft in the distribution repository. For local validation of an assembled directory, `node release/common/publish.mjs --tag "v$(node release/common/version.mjs)" --sha "$(git rev-parse HEAD)" --dir release-assets --dry-run` verifies the files and writes local checksums without publishing.

### 3. Verify the published release on `DEEIX-AI/plinth`

Watch the workflow on `origin` (`Loosand/plinth`), then verify the published release on `DEEIX-AI/plinth`:

```bash
gh run list -R Loosand/plinth --workflow release.yml --limit 5
gh run watch <run-id> -R Loosand/plinth --exit-status
gh release view "v$version" -R DEEIX-AI/plinth --json tagName,isDraft,isPrerelease,publishedAt,assets,url
node release/common/verify-published.mjs --tag "v$version"
```

`publish.mjs` verifies that `RELEASE_REPO` (`DEEIX-AI/plinth`) receives all expected platform assets, `SHA256SUMS`, and signed appcasts, ensures the orphan `release-stub` branch exists on `DEEIX-AI/plinth` and passes `target_commitish: "release-stub"` (so GitHub's auto-generated `Source code` archives contain only a tiny download notice rather than the frozen `v0.0.8` `main` branch), and embeds `CHANGELOG.zh-CN.md` inside a `<details>` block (instead of linking to private source blobs).

The verifier only reads remote state by default. Run it from the candidate checkout. It compares the tag with `VERSION`, reads the public downloads, checks the exact asset list, lengths, GitHub digests, signed feeds and payloads, and compares the published `SHA256SUMS` byte for byte. Pass `--dir release-assets` to also compare the original build directory including its checksum file. It checks `latest`, the feeds owned by this release, and the [website download mirror](https://dl.plinthwrite.com). For a release without a mirror, `--skip-r2` records the skipped check. On networks that require a proxy, use a Node version supporting `--use-env-proxy` with the intended proxy settings.

Save the source SHA, CI and build run links, asset digests, verification output and any skipped checks in the release record. Separately test upgrading from stable and Beta on real devices. Record the version after restart, note and draft contents, and results for cancellation, failed installation and channel switching.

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
  - **Stable** releases from 0.1.0 build twice from one SHA. The default installers use `releases/latest/download/current-appcast-*.xml` on GitHub. The legacy build stays on `releases/latest/download/appcast-*.xml` and only offers Stable. Maintenance releases on 0.0.x use the original names and legacy key only.
  - **Beta** uses `https://raw.githubusercontent.com/DEEIX-AI/plinth/update-channels/beta/appcast-*.xml`. The highest active release supplies the current group's feeds under these original filenames. Maintenance releases never sync Beta. Preserve the frozen `releases/download/beta` assets.

For dual releases, both tracks build and verify all signed update payloads and feeds. Only the current track builds Debian, RPM, Arch and Windows portable downloads for both architectures. A legacy-only `0.0.x` stable release still builds the full set of downloads.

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
| `PLINTH_UPDATE_PRIVATE_KEY` | Prereleases and stable 0.1.0+ | Base64-encoded 32-byte Sparkle seed for the current group |
| `PLINTH_LEGACY_UPDATE_PRIVATE_KEY` | Stable releases | Separate Sparkle seed for 0.0.x and legacy builds of 0.1.0+ |
| `PUBLIC_RELEASE_TOKEN` | Required for publishing | Fine-grained PAT with `Contents: Read and write` on `DEEIX-AI/plinth` used by `publish.mjs` to create releases and update `update-channels`. |
| `PLINTH_SITE_SYNC_TOKEN` | Website sync | Fine-grained PAT with `Contents: Read and write` on `Loosand/plinth-site` used by `release-sync-website.yml`. |
| `SIGN_AND_NOTARIZE_*` / `APPLE_*` | Optional (macOS) | External or local Apple Developer ID signing & notarization credentials (otherwise ad-hoc signed). |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Optional (Windows) | Base64 PFX & password for Authenticode signing (otherwise unsigned installers). |

Do **not** change shipped platform identifiers (`io.github.loosand.plinth`, `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode` `613AD7CC-CBDD-5750-8C4F-4BEA3E98D506`) or either update key without a coordinated migration plan.

Follow the [upgrade matrix](update-migration.md) for the two signing groups. Preparation checks every required signer against the pinned public keys. Each native job builds with its public configuration, receives only its own update secret at signing time and checks the packaged configuration before staging. The publisher validates both groups before uploading and checks GitHub’s latest release before syncing Beta. Use the normal filenames for manual downloads, Scoop and the website.

### Local Apple signing

For Developer ID signing, provide a base64-encoded P12 in `APPLE_CERTIFICATE` or set `APPLE_CERTIFICATE_PATH` locally. The file takes precedence for identity detection, app signing and DMG signing. Keep it outside the build directory. Set `APPLE_CERTIFICATE_PASSWORD` if the P12 needs one. Notarization uses `APPLE_ID` and `APPLE_PASSWORD`.

For local iCloud builds, pass a base64-encoded `APPLE_PROVISIONING_PROFILE` to the `app` phase. Only the outer app receives the profile and iCloud entitlements. Run `node --test release/common/macos-signing.test.mjs` to exercise both paths offline. The tests use stand-ins for the keychain, signing and notarization tools. Verify the final signed DMG separately with `release/macos/verify.sh` and `APPLE_TEAM_ID` set to the expected team.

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

- **Built assets (`Plinth-<version>-`)**: `macos-arm64.dmg`, `macos-x64.dmg`, `linux-x64.{AppImage,deb,rpm}`, `linux-arm64.{AppImage,deb,rpm}`, `windows-x64{-setup.exe,.msi,-portable.zip}`, `windows-arm64{-setup.exe,.msi,-portable.zip}`, stable Arch packages (`plinth-<version>-1-{x86_64,aarch64}.pkg.tar.zst`), plus six `appcast-*.xml` files and `SHA256SUMS`. From 0.1.0 stable releases also include six `current-appcast-*.xml` files and eight legacy payloads with `-legacy` after the platform. Expect 37 GitHub files, 12 Stable feeds, six Beta feeds when active and 25 non-feed files on R2. Prereleases keep the existing 21-file layout.
- For a transient runner or upload failure, rerun failed jobs only while the release is absent or still a draft. Once public, preserve the installation assets and use the scoped recovery steps below.
- **Existing tag without release**: verify `origin` tag points to the intended commit, then run `gh workflow run release.yml -R Loosand/plinth --ref "refs/tags/$tag" -f "release_tag=$tag"`.
- **Source bug found after tagging**: bump `VERSION`, fix on `dev`, and push a fresh tag rather than moving an already-built tag.

### Recover one channel after publication

Run the read-only check first. Resolve any GitHub asset or signature mismatch before attempting repairs. Use exactly one command for the affected channel. Both commands download and validate the published release again. Neither rebuilds packages, changes the release, moves a tag or updates the website repository.

```bash
# Beta branch only, using gh authenticated for the public repository
node release/common/verify-published.mjs --tag "$tag" --repair beta
# Missing mirror keys only, using an AWS CLI profile scoped to the R2 bucket
AWS_PROFILE=plinth-r2 node release/common/verify-published.mjs --tag "$tag" --repair r2
```

Beta recovery compares the pinned branch head, rejects a newer release or conflicting same-version feed and uses a non-forced update. R2 recovery checks every public mirror file before writing and uses [conditional creation](https://developers.cloudflare.com/r2/api/s3/conditional-operations/) through `aws s3api put-object --if-none-match '*'`. Use an AWS CLI version with this option and R2 S3 credentials. The normal workflow uses its existing Cloudflare API token for the initial sync. If a key already exists or cached content remains stale, inspect the origin and wait for cache propagation. Run the full read-only check again after recovery.
