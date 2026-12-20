# Building and releasing Plinth

The [Plinth repository](https://github.com/DEEIX-AI/plinth) hosts development and official releases. Check out the source commit linked from a release to rebuild it. Older editions carry their original licenses and some historic tags contain only a download page. Leave those tags, `release-stub` and the existing update feeds intact.

## Build without publishing

Install the [platform prerequisites](../.github/CONTRIBUTING.md#build-a-development-copy). The repository pins the Rust toolchain and dependencies. A desktop build includes the terminal helper.

```sh
bash scripts/build-release.sh -p plinth -p plinth-pty
./target/release/plinth --version
```

The release script uses Bash (Git Bash on Windows) and remaps compiler paths so packaged binaries omit the build account’s home directory. Windows binaries have an `.exe` suffix. Keep the two executables together. On macOS, `cargo xtask app` creates a local app. To build the browser editor install the `wasm32-unknown-unknown` target and the `wasm-bindgen-cli` version matching `Cargo.lock`, then run `bash scripts/build-web.sh`. None of these commands requires production credentials.

## GitHub-only release candidates

The distribution policy in [config.mjs](common/config.mjs) keeps `v0.1.0-rc.1` on GitHub. The signed packages remain manual downloads. Publication, recovery and website sync must leave Stable, Beta, the mirror and the website build untouched. Keep this historical exception when shipping later versions so the active Beta can still be verified. Compare the latest stable release, the heads of `update-channels` and `update-channels-c` (including absence) and the frozen `beta` tag before and after publication.

## Prepare a release

### 1. Prepare `VERSION` and bilingual changelogs

1. Land changes on `dev` (or a `release/*` branch for hotfixes) after local verification.
2. Update root `VERSION` to an unused version (`X.Y.Z` for stable, `X.Y.Z-beta.N` for beta).
3. Add matching `## <version> · YYYY-MM-DD` sections at the top of both `CHANGELOG.md` and `CHANGELOG.zh-CN.md`:
   - English headings: `### ✨ Feature`, `### ⚡ Optimization`, `### 🐛 Fixed`
   - Chinese headings: `### ✨ 新功能`, `### ⚡ 优化与性能`, `### 🐛 问题修复`
   - Write for people using Plinth. Lead with the feature or task and describe what the reader can do in one short sentence. For a fix, name the situation and the new behavior. Keep both languages aligned and cover only changes available in the release build.
   - Omit empty categories; omit private or inaccessible links.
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

   To inspect one job locally, run `node release/common/collect-assets.mjs --platform linux-x64 --plan`. This reads `VERSION` and prints the upload name and optional packages without building or publishing anything. The workflow regression tests use Ruby’s standard YAML library and run on Linux CI.

### 2. Verify the candidate and choose a release mode

The release workflow runs in `DEEIX-AI/plinth`. Protect `main`, maintenance branches and version tags before enabling release credentials. Run [CI](../.github/workflows/ci.yml) manually for the exact stable source SHA. Automatic PR and push checks provide feedback, but the stable-release check requires a successful manual run of Changes, both lint jobs, the three platform tests and the CI summary on that commit.

```sh
sha="$(git rev-parse HEAD)"
version="$(node release/common/version.mjs)"
tag="v$version"
GH_REPO=DEEIX-AI/plinth SOURCE_SHA="$sha" node release/common/main-release.mjs
gh api repos/DEEIX-AI/plinth/private-vulnerability-reporting --jq .enabled
```

Record the Intel Mac result separately. `passed` means the macOS job ran Intel tests under Rosetta with at least one passing test. `skipped` means the test step did not run. `not recorded` means the run lacks a separate test result, as in older workflows. Neither missing case counts as Intel coverage. Record native device upgrades separately.

Check the [public reporting instructions](https://github.com/DEEIX-AI/plinth/security) as a regular user. If private reporting is disabled, confirm that a private contact route is visible and monitored. Escalate a missing route to the distribution repository administrator.

Cut a protected `release/<version>` branch at the reviewed `dev` commit. Check its SHA and prevent updates and deletion before granting the exact branch access to the signing and release environments. Run [Release](../.github/workflows/release.yml) there. Keep `dev` as the default branch and leave `main` at the previous release during the build. Never grant signing access to a wildcard or the development branch.

| Mode | Inputs and effects |
| --- | --- |
| Artifacts only | On a branch, leave all inputs empty. This runs native packaging and feed signing without creating a tag or release. |
| New version | Provide `expected_sha` and `expected_version` together. Preparation rejects an existing tag. After all platforms pass, the workflow validates the assets, creates an annotated tag and assembles a GitHub release. |
| Draft | Set `draft` when requesting a release to stop before publication, update-feed changes and R2 sync. The tag and uploaded files can already exist. |
| Existing release tag | Provide `release_tag` alone on a branch to dispatch in that tag's context. A version tag event also enters the release path. Only use a tag containing the approved source and workflow. |

Publication uses the repository's `GITHUB_TOKEN`. The publisher checks that the tag resolves to the build SHA before uploading and again before making the draft public. It includes a link to the exact source archive and build scripts in the release notes, including when resuming a draft. Keep the corresponding source available to recipients of mirrored downloads and the browser build under [GPL-3.0-or-later](../LICENSE).

### 3. Verify the published release

```sh
gh release view "$tag" -R DEEIX-AI/plinth --json tagName,isDraft,isPrerelease,publishedAt,assets,url
node release/common/verify-published.mjs --tag "$tag" --sha "$sha"
```

Check that the release source link resolves to the approved commit and contains `Cargo.lock`, `LICENSE`, `NOTICE`, the workspace crates and the build scripts. Record the tag, commit and download link alongside the installer checksums.

The read-only Verify public downloads job runs after publication without access to signing credentials. It checks GitHub and the update feeds. Check the optional R2 mirror separately from the candidate checkout. For new releases it resolves the tag and checks the corresponding source link against the exact commit. Pass `--sha` to compare against an independently approved commit. Archived versions through 0.0.11 and 0.1.0-beta.1 to beta.7 predate this link. Omit `--sha` for those historical audits. It compares the tag with `VERSION`, reads the public downloads, checks the exact asset list, lengths, GitHub digests, signed feeds and payloads, and compares the published `SHA256SUMS` byte for byte. Pass `--dir release-assets` to also compare the original build directory including its checksum file. It checks `latest`, the feeds owned by this release, and the [website download mirror](https://dl.plinthwrite.com). For a release without a mirror, `--skip-r2` records the skipped check. On networks that require a proxy, use a Node version supporting `--use-env-proxy` with the intended proxy settings.

Save the source SHA, CI and build run links, asset digests, verification output and any skipped checks in the release record. Separately test upgrading from stable and Beta on real devices. Record the version after restart, note and draft contents, and results for cancellation, failed installation and channel switching.

For a new stable release on a protected `release/*` branch, the final job checks Latest, the tag and the commit's ancestry on `dev`. It reports the completed publication and verification jobs as commit statuses because [GitHub branch rules filter manually triggered checks](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks). It then fast-forwards `main` to the verified commit. Drafts, prereleases, artifact builds and tag reruns do not advance `main`.

Keep `main` protected against deletion and force pushes. Require the push CI check, `release/published`, `release/verified` and a successful deployment to `release`. Check the resulting SHA against the peeled tag and revoke temporary environment access. If promotion fails, inspect the checks and retry only the failed job. Never republish a public version or force the branch.

### 4. Update the website and Scoop

- After publication, dispatch [Sync website](../.github/workflows/release-sync-website.yml) on `main` with the published tag as `release_tag`. Both channels rebuild WebAssembly from the verified commit in a job without website credentials. A separate job rechecks the release before copying the bundle, `LICENSE`, `NOTICE` and `SOURCE.txt` into `public/wasm`. Only the latest stable release may update the fallback download metadata. Verify the website links to the corresponding source for the browser build.
- For the latest stable release, verify the published checksums and run `node release/windows/scoop.mjs --version "$version" --checksums /path/to/SHA256SUMS`. The manifest requires both CPU architectures from 0.0.11 onward. Verify both hashes and the license for the exact version, then run `node release/windows/scoop.mjs --check`. Submit the updated [manifest](../bucket/plinth.json) through the normal contribution process.

## Writing performance

Follow the [writing performance standard](../docs/specs/writing-performance.md) for the local release review. Compare a clean candidate with a fixed baseline from the same machine. Keep the complete JSONL and the separate stress history together.

## Versioning and Update Channels

Plinth follows [Semantic Versioning 2.0.0](https://semver.org/) with root `VERSION` as the single source of truth:

- **Core versions**: `0.0.x` during early incubation, `0.x.y` before `1.0.0`, `1.x.y` for stable API/UX lines.
- **Prereleases**: `X.Y.Z-alpha.N`, `X.Y.Z-beta.N`, or `X.Y.Z-rc.N` with a trailing positive integer (`N >= 1`), e.g. `0.1.0-beta.1` -> `0.1.0-beta.2` -> `0.1.0`. Windows MSI maps the trailing integer to its 4th numeric field (`major.minor.patch.N`).
- **Update feeds**:
  - **Stable** clients with key C use `releases/latest/download/unified-appcast-*.xml`. Preserve the signed A responses under the original unprefixed names. Build one set of installers with C.
  - **Beta** clients with key C use `update-channels-c/beta/appcast-*.xml` on raw.githubusercontent.com. Keep B’s `update-channels/beta` branch and the frozen `releases/download/beta` assets separate. Only the highest eligible version owns C’s Beta feeds.

For the one-time transition and manual installs, follow the [upgrade matrix](update-migration.md). The offline bridge tool accepts only the C-signed Windows and AppImage packages for 0.1.0. Keep historical signing material out of normal release jobs.

## Workflow & Directory Layout

| Path | Contents |
| --- | --- |
| `.github/workflows/release.yml` | Entry point (`v*` tag push or manual dispatch): prepare, platform builds, and publication from the same repository |
| `.github/workflows/release-{prepare,macos,linux,windows}.yml` | Reusable jobs called by `release.yml` |
| `.github/workflows/release-sync-website.yml` | Manual (`workflow_dispatch`) WASM rebuild and fallback metadata sync to the configured website repository |
| `.github/workflows/ci.yml` | Read-only PR checks and full push or manual CI |
| `.github/actions/build-setup/` | Shared source check and Rust toolchain setup |
| `release/macos/` | `package.sh` (app, dmg, appcast), `verify.sh`, Apple signing setup |
| `release/linux/` | `baseline.{env,sh}`, `verify-baseline.sh` (`glibc >= 2.28`), `target.sh`, `package.sh` (AppImage, deb), `rpm/`, `arch/`, desktop entry, AppRun |
| `release/windows/` | `package.ps1` (NSIS, MSI, portable zip), `sign.ps1`, `verify.ps1`, installer templates, `scoop.mjs` |
| `release/common/` | Shared scripts: `version.mjs`, `config.mjs`, `check-release.mjs`, `update-signing.mjs`, `collect-assets.mjs`, `publish.mjs` |

## Release environments

Use protected GitHub Actions environments with branch and tag restrictions. Keep production credentials out of repository-level CI. The caller must pass the named signing secret to each reusable workflow. Its value comes from the job’s signing environment. Keep the early signer check even for artifact-only builds because a required input can still resolve to an empty string. The publisher writes release assets. The final job uses the repository token to report statuses and advance the branch without checking out code or reading signing credentials. Configure the website token only in the website environment.

| Environment | Setting | Purpose |
| --- | --- | --- |
| `signing` | `PLINTH_UNIFIED_UPDATE_PRIVATE_KEY` | C signing seed. Only preparation and native signing steps map it to the process variable `PLINTH_UPDATE_PRIVATE_KEY`. |
| `signing` | `SIGN_AND_NOTARIZE_*` or `APPLE_*` | Optional macOS signing and notarization. Without a configured provider the bundle is ad hoc signed. |
| `signing` | `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Optional PFX and password for Authenticode. |
| `release` | Secret `CLOUDFLARE_API_TOKEN` and variables `CLOUDFLARE_ACCOUNT_ID`, `R2_BUCKET` | Optional mirror. With a token configured, both variables must be set. Use the same destination for recovery. |
| `website` | Secret `PLINTH_SITE_SYNC_TOKEN` and variables `PLINTH_SITE_REPO`, `PLINTH_SITE_BRANCH` | Scope writes to the website repository. Set the repository to `owner/name`. The branch defaults to `main`. |

Do **not** change shipped platform identifiers (`io.github.loosand.plinth`, `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode` `613AD7CC-CBDD-5750-8C4F-4BEA3E98D506`) or the pinned update keys without a coordinated migration plan.

Preparation checks C against the pinned public key. Each native job builds with its public configuration and verifies the packaged verifier and feed URLs before staging. Publication verifies the new packages and byte-for-byte continuity of the legacy responses. Preserve an encrypted backup and keep the recovery password separately.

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

- **Built assets (`Plinth-<version>-`)**: `macos-arm64.dmg`, `macos-x64.dmg`, `linux-x64.{AppImage,deb,rpm}`, `linux-arm64.{AppImage,deb,rpm}`, `windows-x64{-setup.exe,.msi,-portable.zip}`, `windows-arm64{-setup.exe,.msi,-portable.zip}`, stable Arch packages (`plinth-<version>-1-{x86_64,aarch64}.pkg.tar.zst`), six C feeds, six frozen A feeds for stable releases and `SHA256SUMS`. Expect 29 stable GitHub files and 17 non-feed files on R2. Prereleases have 21 files. GitHub-only releases never update R2.
- For a transient runner or upload failure, rerun failed jobs only while the release is absent or still a draft. Once public, preserve the installation assets and use the scoped recovery steps below.
- **Existing tag without release**: verify `origin` tag points to the intended commit, then run `gh workflow run release.yml -R DEEIX-AI/plinth --ref "refs/tags/$tag" -f "release_tag=$tag"`.
- **Source bug found after tagging**: bump `VERSION`, fix on `dev`, and request a fresh version rather than moving an already-built tag.

### Recover one channel after publication

Run the read-only check first. Resolve any GitHub asset or signature mismatch before attempting repairs. Use exactly one command for the affected channel. Both commands download and validate the published release again. Neither rebuilds packages, changes the release, moves a tag or updates the website repository.

```bash
# Beta branch only, using gh authenticated for the public repository
node release/common/verify-published.mjs --tag "$tag" --repair beta
# Missing mirror keys only. Export CLOUDFLARE_ACCOUNT_ID and R2_BUCKET first.
AWS_PROFILE=plinth-r2 node release/common/verify-published.mjs --tag "$tag" --repair r2
```

Beta recovery compares the pinned branch head, rejects a newer release or conflicting same-version feed and uses a non-forced update. R2 recovery checks every public mirror file before writing and uses [conditional creation](https://developers.cloudflare.com/r2/api/s3/conditional-operations/) through `aws s3api put-object --if-none-match '*'`. Use an AWS CLI version with this option and R2 S3 credentials. The normal workflow uses its existing Cloudflare API token for the initial sync. If a key already exists or cached content remains stale, inspect the origin and wait for cache propagation. Run the full read-only check again after recovery.
