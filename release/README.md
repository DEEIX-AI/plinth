# Building and releasing Plinth

The [Plinth repository](https://github.com/DEEIX-AI/plinth) hosts development and official releases. Check out the source commit linked from a release to rebuild it. Older editions carry their original licenses and some historic tags contain only a download page. Leave those tags, `release-stub` and the existing update feeds intact.

## Build without publishing

Install the [platform prerequisites](../.github/CONTRIBUTING.md#build-a-development-copy). The repository pins the Rust toolchain and dependencies. A desktop build includes the terminal helper.

```sh
bash release/build.sh -p plinth -p plinth-pty
./target/release/plinth --version
```

The release script uses Bash (Git Bash on Windows) and remaps compiler paths so packaged binaries omit the build account’s home directory. Windows binaries have an `.exe` suffix. Keep the two executables together. On macOS, `cargo xtask app` creates a local app. To build the browser editor install the `wasm32-unknown-unknown` target and the `wasm-bindgen-cli` version matching `Cargo.lock`, then run `bash release/web/build.sh`. None of these commands requires production credentials.

For macOS, `cargo xtask app` uses `xcrun swiftc` to embed the Finder preview. When building binaries separately for `--no-build`, include `-p plinth-quicklook` alongside `-p plinth -p plinth-pty` for the same target. Sign `Contents/PlugIns/PlinthQuickLook.appex` with [its sandbox entitlements](../crates/plinth-quicklook/QuickLook.entitlements) before signing the app. The sandboxed WebKit process needs the network client entitlement to launch even for inline HTML. The renderer strips external URLs and the page policy blocks remote resources. External signers must preserve both entitlements and use the host’s team. The DMG verifier checks the extension’s architecture, macOS minimum, version, content types, signature and entitlements. Test Finder selection separately on a Mac with multiple Markdown preview providers.

## GitHub-only release candidates

The distribution policy in [config.mjs](common/config.mjs) keeps `v0.1.0-rc.1` on GitHub. The signed packages remain manual downloads. Publication, recovery and website sync must leave Stable, Beta, the mirror and the website build untouched. Keep this historical exception when shipping later versions so the active Beta can still be verified. Compare the latest stable release, the heads of `update-channels` and `update-channels-c` (including absence) and the frozen `beta` tag before and after publication.

## Prepare a release

For a step-by-step run of a stable release, including known failures and cleanup, use the [stable release checklist](CHECKLIST.md). This section explains the requirements behind it.

### 1. Prepare `VERSION` and bilingual changelogs

1. Land changes on `dev` (or a `release/*` branch for hotfixes) after local verification.
2. Update root `VERSION` to an unused version (`X.Y.Z` for stable, `X.Y.Z-beta.N` for beta).
3. Add matching `## <version> · YYYY-MM-DD` sections at the top of both [English](../docs/changelog/en.md) and [Simplified Chinese](../docs/changelog/zh-CN.md) release notes:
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
   node --test release/tests/*.test.mjs
   git ls-remote --tags https://github.com/DEEIX-AI/plinth.git "refs/tags/v$(node release/common/version.mjs)"
   ```

   The tag lookup on the public repository must return empty before creating the tag.

   To inspect one job locally, run `node release/common/collect-assets.mjs --platform linux-x64 --plan`. This reads `VERSION` and prints the upload name and optional packages without building or publishing anything. The workflow regression tests use Ruby’s standard YAML library and run on Linux CI.

### 2. Verify the candidate and choose a release mode

The release workflow runs in `DEEIX-AI/plinth`. Protect `main`, maintenance branches and version tags before enabling release credentials. Run [CI](../.github/workflows/ci.yml) for the exact stable source SHA. The stable-release check accepts a successful push, nightly or manual run of Changes, both lint jobs, the three platform tests and the CI summary on that commit. Pull request runs and cancelled runs do not count. Pushes to `dev` cancel each other, so when the head of `dev` has no complete run yet, start one manually.

```sh
sha="$(git rev-parse HEAD)"
version="$(node release/common/version.mjs)"
tag="v$version"
GH_REPO=DEEIX-AI/plinth SOURCE_SHA="$sha" node release/common/main-release.mjs
gh api repos/DEEIX-AI/plinth/private-vulnerability-reporting --jq .enabled
```

Record the Intel Mac result separately. `passed` means the macOS job ran Intel tests under Rosetta with at least one passing test. `skipped` means the test step did not run. `not recorded` means the run lacks a separate test result, as in older workflows. Neither missing case counts as Intel coverage. Record native device upgrades separately.

Check the [public reporting instructions](https://github.com/DEEIX-AI/plinth/security) as a regular user. If private reporting is disabled, confirm that a private contact route is visible and monitored. Escalate a missing route to the distribution repository administrator.

A stable release starts when `main` moves. `main` only fast-forwards to commits already on `dev` (`node release/cli.mjs ship` does this after its checks). **Release · Start from main** verifies that `VERSION` has no tag, the commit is on `dev` and full CI passed. It then dispatches [Release](../.github/workflows/release.yml) on `main` with that commit and version.

**Publish release** runs in the `release` environment. A maintainer must review the builds and approve the deployment. A failed build or a rejected deployment leaves the version untagged. After approval, the workflow validates the assets, pushes the tag and then uploads the files. If it fails after approval, check the tag and release status before retrying. Follow the [recovery steps](#artifacts--failure-recovery).

The `signing` and `release` environments allow `main`. Grant a maintenance branch the same access only while it ships a hotfix.

For a hotfix that cannot come from `dev`, cut a protected `release/<version>` branch, allow it in both environments, and dispatch Release there with `expected_sha` and `expected_version`. The promotion job described below then fast-forwards `main` if the commit is also on `dev`. Never grant signing access to a wildcard or the development branch.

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
node release/distribution/verify-published.mjs --tag "$tag" --sha "$sha"
```

Check that the release source link resolves to the approved commit and contains `Cargo.lock`, `LICENSE`, `NOTICE`, the workspace crates and the build scripts. Record the tag, commit and download link alongside the installer checksums.

The read-only **Verify public downloads** job checks GitHub and the active feeds without signing credentials. It checks the tag against `VERSION`, resolves the source link and compares it with the approved `--sha`. It verifies the asset list, lengths, GitHub digests, signed feeds, payloads and `SHA256SUMS`. Pass `--dir release-assets` to compare the original build directory as well.

The publisher verifies objects through the authenticated R2 bucket API before and after conditional writes. Only NoSuchKey permits creation. The website workflow reports a pending public check if a Cloudflare challenge forces it to verify GitHub asset sizes instead. Ordinary HTTP errors still fail.

The local command also checks R2 and, for versions after 0.1.6, compares each active download-host appcast with its published digest. The release workflow also checks the feed routes when `--skip-r2` skips package mirroring checks. The CLI retries once after the 60-second cache expires. A redirect to GitHub keeps the website download usable but counts as a missing mirror object. Pass `--skip-r2` when the mirror is disabled. For a proxy, use a Node version supporting `--use-env-proxy` with the intended proxy settings.

To audit the two frozen entries from a newer checkout, run these read-only checks. Both archives predate the source link. [Update history](common/update-history.mjs) identifies these tags and the signed Stable responses for each release. Mirror repair rejects both frozen tags even when the checkout version matches. Earlier versions have different asset sets and use offline fixtures.

```bash
node release/distribution/verify-published.mjs --tag v0.0.11 --skip-r2
node release/distribution/verify-published.mjs --tag v0.1.0-beta.7 --skip-r2
```

Save the source SHA, CI and build run links, asset digests, verification output and any skipped checks in the release record. Separately test upgrading from stable and Beta on real devices. Record the version after restart, note and draft contents, and results for cancellation and failed installation. Starting with 0.1.7, check that Stable ignores a saved Beta preference and that upgrading from Beta to Stable switches future checks to Stable.

For a new stable release on a protected `release/*` branch, the promotion job checks Latest, the tag and the commit's ancestry on `dev`. It reports the completed publication and verification jobs as commit statuses, then fast-forwards `main` to the verified commit, retrying for about a minute because branch rules can miss a status written a moment earlier. Releases started from `main` need no promotion. Drafts, prereleases, artifact builds and tag reruns do not advance `main`.

Keep `main` protected against deletion and force pushes, and require the CI check so that it only moves to tested commits. Since `main` moves before publication, the tag and the GitHub release mark what was verified. Never republish a public version or force the branch.

### 4. Update the website and Scoop

[Release](../.github/workflows/release.yml) queues [Sync website](../.github/workflows/release-sync-website.yml) on protected `main` with the verified tag and commit. A new stable release from `release/*` waits for promotion. Eligible prereleases can refresh the editor without moving `main`. Artifact builds, drafts, GitHub-only releases, existing-tag runs and failed verification never trigger this dispatch.

**Sync website** verifies the tag, source archive and active releases with tooling from protected `main`. The App can trigger Actions but cannot write repository contents. If the App token or `PLINTH_SITE_REPO` is missing, this run can succeed without starting a website sync.

Check [Sync Plinth release](https://github.com/DEEIX-AI/plinth-website/actions/workflows/sync-plinth-release.yml) in the website repository. Plinth sends the verified tag and commit. Scheduled runs select the latest stable release. The workflow loads the same verification code from Plinth's protected `main`, rechecks the release and the public download routes, builds the browser editor from the release's source archive together with its site changes in `public/wasm/site-demo/`, and commits the result to its `main`. Each route must serve the expected size or redirect to the exact GitHub release asset.

The newest eligible release supplies `public/wasm`, including `LICENSE`, `NOTICE` and `SOURCE.txt`. The site's description of its own changes below the source link is kept. Only the latest stable updates the fallback version, publication time and asset sizes in `src/lib/releases.ts`. It also supplies `content/changelog.en.md` and `content/changelog.zh-CN.md` from the same tagged commit, so keep every published version in `docs/changelog/`. A stable hotfix can refresh downloads while a newer Beta keeps its editor.

For a new sync commit, review **Site checks** and confirm deployment separately. If the files already match, the sync makes no commit. The download pages are generated at build time. Verify `/downloads`, `/zh/downloads` and `/wasm/SOURCE.txt` on the live site.

If no sync started or a retry is needed, run **Sync Plinth release** on the website repository's `main` with `tag` and the approved `expected_sha`. To retry the dispatch from here, run **Sync website** on protected `main` with `release_tag` and the same `expected_sha`. Never rerun publication for a public release.

- For the latest stable release, verify the published checksums and run `node release/windows/scoop.mjs --version "$version" --checksums /path/to/SHA256SUMS`. The manifest requires both CPU architectures from 0.0.11 onward. Verify both hashes and the license for the exact version, then run `node release/windows/scoop.mjs --check`. Submit the updated [manifest](../bucket/plinth.json) through the normal contribution process.

## Writing performance

Measure the baseline and candidate serially on the same idle machine, power source, display, scale and window size. Use the same sample set and a clean checkout for each build. Keep the original baseline for retries. Record the commits, binary and sample hashes, display refresh rate, JSONL output and separate stress history, including failures.

```sh
# Baseline checkout
cargo xtask bench 20 --record /path/to/reference.jsonl
# Candidate checkout on the same machine
cargo xtask bench 20 --compare /path/to/reference.jsonl --record target/candidate.jsonl
cargo xtask markdown --latency
```

[Daily writing (P0)](../xtask/src/bench.rs) uses absolute budgets. [Heavy workloads (P1)](../xtask/src/bench/history.rs) must exceed both the relative and absolute thresholds to count as a regression. Document missing baselines. Stress results (P2) track trends. The stress archive contains only P2 measurements, but its `all_passed` field reports the verdict for the entire run. Crashes, timeouts and invalid readings fail the run in every tier.

On macOS, add `--terminal` to both bench commands to include terminal rendering. Pin a unique physical display with `PLINTH_BENCH_DISPLAY=2560x1440` when needed.

For a two-hour session, sample the same process with `python3 xtask/scripts/bench/writing_memory.py "$pid" > target/writing-memory.csv`. Repeat typing, composition, paste, scrolling and search every 20 minutes, then close extra documents and compare idle memory. Verify system IME and frame presentation on the device. The latency test replays input offscreen.

## Versioning and Update Channels

Plinth follows [Semantic Versioning 2.0.0](https://semver.org/) with root `VERSION` as the single source of truth:

- **Core versions**: `0.0.x` during early incubation, `0.x.y` before `1.0.0`, `1.x.y` for stable API/UX lines.
- **Prereleases**: `X.Y.Z-alpha.N`, `X.Y.Z-beta.N`, or `X.Y.Z-rc.N` with a trailing positive integer (`N >= 1`), e.g. `0.1.0-beta.1` -> `0.1.0-beta.2` -> `0.1.0`. Windows MSI maps the trailing integer to its 4th numeric field (`major.minor.patch.N`).
- **Update feeds**. Before shipping the first version after 0.1.6, serve all six platform feeds at both `https://dl.plinthwrite.com/stable/` and `https://dl.plinthwrite.com/beta/`. Compare the exact response bytes with the respective GitHub sources below after cache expiry. The Stable route uses the unprefixed filename on the download host and the **unified** filename on GitHub. Never serve a frozen A response on this route.
  - Windows and Linux check the download host first, then GitHub on failure. macOS checks both sources in parallel before passing a verified URL to Sparkle. Signed enclosures retain the GitHub URL for installed clients and Sparkle. Windows and Linux try the corresponding versioned download route for official packages and retry transport failures at the signed URL. Both paths require the original length and signature.
  - If the download service is unavailable, keep both original GitHub feed sources and the signed GitHub package URLs available while restoring the feed and package routes.
  - **Stable** clients with key C use `releases/latest/download/unified-appcast-*.xml`. Preserve the signed A responses under the original unprefixed names. Build one set of installers with C.
  - **Beta** clients with key C use `update-channels-c/beta/appcast-*.xml` on raw.githubusercontent.com. Keep B’s `update-channels/beta` branch and the frozen `releases/download/beta` assets separate. Only the highest eligible version owns C’s Beta feeds.

New builds sign only with C. Starting with 0.1.5, each stable release carries six offline-signed A feeds from [legacy-stable/0.1.4](common/legacy-stable/0.1.4/). Keep the original 0.1.4 release available. Windows installers and Linux AppImages use its exact bytes with A signatures. Mac users get a one-time manual installation prompt. After restarting 0.1.4, users check again with C. B clients still need a manual installation. See the [upgrade matrix](../docs/zh-CN/upgrade.md).

Keep the original 0.0.11 responses for audits of releases through 0.1.4. Never sign with A or B in CI. Before publishing, check that the six unprefixed files match the approved 0.1.4 responses and that the six unified feeds target the version being published.

## Workflow & Directory Layout

| Path | Contents |
| --- | --- |
| `release/CHECKLIST.md` | Ordered steps for a stable release |
| `release/cli.mjs` | Maintainer driver: `prepare` drafts the version and changelogs, `ship` advances `main`, `verify` checks the publication and prints a release record |
| `.github/workflows/release-start.yml` | Starts a release when `main` moves to a new `VERSION` |
| `.github/workflows/release.yml` | Entry point (`v*` tag push or manual dispatch): prepare, platform builds, and publication from the same repository |
| `.github/workflows/release-{prepare,macos,linux,windows}.yml` | Reusable jobs called by `release.yml` |
| `.github/workflows/release-sync-website.yml` | Verifies a release and notifies the website repository, automatically dispatched with manual retries |
| `.github/workflows/ci.yml` | Read-only PR checks and full push, nightly or manual CI |
| `.github/workflows/rerun-shortage.yml` | Reruns CI and Release jobs cancelled for lack of a hosted runner |
| `.github/actions/build-setup/` | Shared source check and Rust toolchain setup |
| `release/macos/` | `package.sh` (app, dmg, appcast), `verify.sh`, Apple signing setup |
| `release/linux/` | `baseline.{env,sh}`, `verify-baseline.sh` (`glibc >= 2.28`), `target.sh`, `package.sh` (AppImage, deb), `rpm/`, `arch/`, desktop entry, AppRun |
| `release/windows/` | `package.ps1` (NSIS, MSI, portable zip), `sign.ps1`, `verify.ps1`, installer templates, `scoop.mjs` |
| `release/build.sh` | Shared release build with compiler path remapping for native and web targets |
| `release/web/` | Browser editor build and the website sync code that the website repository runs |
| `release/common/` | Shared release planning, signing and publication |
| `release/distribution/` | Public GitHub downloads, active feed verification and R2 mirroring |
| `release/common/legacy-stable/` | Versioned A responses copied byte for byte into stable releases |
| `release/tests/` | Offline workflow and packaging tests, including historical samples in `appcasts/` |

## Release environments

Use protected GitHub Actions environments with branch and tag restrictions. Keep production credentials out of repository-level CI. The caller must pass the named signing secret to each reusable workflow. Its value comes from the job’s signing environment. Keep the early signer check even for artifact-only builds because a required input can still resolve to an empty string. The publisher writes release assets. The promotion job uses the repository token to report statuses and advance the branch without checking out code or reading signing credentials. Keep the dispatch App client ID in the two target environments.

| Environment | Setting | Purpose |
| --- | --- | --- |
| `signing` | `PLINTH_UNIFIED_UPDATE_PRIVATE_KEY` | C signing seed. Only preparation and native signing steps map it to the process variable `PLINTH_UPDATE_PRIVATE_KEY`. |
| `signing` | `SIGN_AND_NOTARIZE_*` or `APPLE_*` | Optional macOS signing and notarization. Without a configured provider the bundle is ad hoc signed. |
| `signing` | `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Optional PFX and password for Authenticode. |
| `release` | Secrets `R2_ACCESS_KEY_ID`, `R2_SECRET_ACCESS_KEY` and variables `CLOUDFLARE_ACCOUNT_ID`, `R2_BUCKET` | Optional mirror. Give R2 Object Read & Write access only to the release bucket. Use the same destination for recovery. |
| `language-packs`, `website` | Variable `PLINTH_RELEASE_APP_CLIENT_ID` | Client ID of the organization’s private dispatch App for immediate sync. |
| `website` | Variable `PLINTH_SITE_REPO` | `DEEIX-AI/plinth-website` |

### Official language packs

For each stable release, test the candidate with the previous public catalog and its original language ZIPs in isolated storage. Check that the browser offers the latest build at or below the desktop version. Install a pack and restart with it selected. Existing translations should still appear. Missing messages and messages with changed arguments should use built-in English. When the matching pack is available, update in place and check that the language stays selected.

Keep `cargo xtask plugin check <zip>` and `cargo xtask plugin pack` strict for new translations. Check the public message baseline in `DEEIX-AI/plinth-extensions` before publishing new packs. Desktop users can keep the previous packs while translations catch up. The release job dispatches Catalog after public verification and promotion to main. Drafts, prereleases and tag replays skip this step. No desktop version change is needed for a translation-only revision.

For immediate sync, restrict the `language-packs` environment to protected `main` for immediate dispatch. For release branches or without an App, the hourly Catalog check picks up the latest public stable release. Check the separate Catalog run and its generated index. It compares the public Fluent export from the published tag with the prepared translations. Changed messages require a translation update before retrying. A failed dispatch or Catalog run leaves the desktop release intact. After correcting the problem, retry for the same published tag, for example

```sh
gh workflow run catalog.yml --repo DEEIX-AI/plinth-extensions --ref main -f release_tag=v0.1.3
```

### Verify extension catalogs for 0.1.5

1. Confirm that the 0.1.4 catalog contains all 12 language packs before advancing the translation baseline. Check that Book is listed and Markdown Callouts is withheld until 0.1.5. Before tagging, compare the final desktop message export with the baseline in [plinth-extensions](https://github.com/DEEIX-AI/plinth-extensions/blob/main/docs/catalog.md). Check the generated ZIPs with `cargo xtask plugin check <zip>` on the release candidate. Keep optional packages and local examples out of application bundles.
2. After the stable release is verified, check the official Catalog run and [official index](https://github.com/DEEIX-AI/plinth-extensions/blob/main/index.json). A normal merge keeps the previous index. A new package must meet its `minPlinth` requirement. Check that earlier language builds remain available to 0.1.3 and 0.1.4.
3. The 0.1.5 desktop reads [plinth-registry](https://github.com/DEEIX-AI/plinth-registry). Its separate Catalog workflow runs hourly, on main changes or on demand. Verify that `official.rev` points to the published official index revision and compare the expected IDs, versions and digests in the combined `index.json`. A successful official release alone does not verify this second step.
4. With isolated desktop storage, refresh the catalog and test installation, disable, update and removal. For a template package, check one insertion and undo from the palette and its optional sidebar. If the catalog is stale, inspect the [registry workflow](https://github.com/DEEIX-AI/plinth-registry/actions/workflows/catalog.yml) and its pinned revision before retrying sync. Leave generated indexes to their workflows.

### Enable website sync

1. In the website repository, keep `.github/workflows/sync-plinth-release.yml` on `main` and allow Actions to push to `main`. It needs no secrets: it reads public Plinth data with its own token and pushes with `GITHUB_TOKEN`.
2. In this repository, open the `website` environment (a release run creates it if missing). Under **Selected branches and tags**, allow exactly the branch `main` and no tags.
3. Install a private DEEIX-AI GitHub App only on `plinth-website` and `plinth-extensions` with Actions read/write and no webhook. Configure two [OIDC policies](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/creating-a-workload-federation-policy-for-a-github-app) for `DEEIX-AI/plinth`, branch `main`, event `workflow_dispatch`, one each for `release.yml` and `release-sync-website.yml`. GitHub currently offers this in public preview.
4. Set the variables above after the website accepts `expected_sha`. Each job requests a token for one repository. A policy trusts the entire workflow and can authorize the full installation, so protect both workflow files. No App private key or personal token is needed. Verify the next stable release in both target repositories.

Do **not** change shipped platform identifiers (`io.github.loosand.plinth`, `iCloud.io.github.loosand.plinth`, Windows MSI `UpgradeCode` `613AD7CC-CBDD-5750-8C4F-4BEA3E98D506`) or the pinned update keys without a coordinated migration plan.

Preparation checks C against the pinned public key. Each native job builds with its public configuration and verifies the packaged verifier and feed URLs before staging. Publication verifies the new packages and byte-for-byte continuity of the legacy responses. Preserve an encrypted backup and keep the recovery password separately.

### Local Apple signing

For Developer ID signing, provide a base64-encoded P12 in `APPLE_CERTIFICATE` or set `APPLE_CERTIFICATE_PATH` locally. The file takes precedence for identity detection, app signing and DMG signing. Keep it outside the build directory. Set `APPLE_CERTIFICATE_PASSWORD` if the P12 needs one. Notarization uses `APPLE_ID` and `APPLE_PASSWORD`.

For local iCloud builds, pass a base64-encoded `APPLE_PROVISIONING_PROFILE` to the `app` phase. Only the outer app receives the profile and iCloud entitlements. Run `node --test release/tests/macos-signing.test.mjs` to exercise both paths offline. The tests use stand-ins for the keychain, signing and notarization tools. Verify the final signed DMG separately with `release/macos/verify.sh` and `APPLE_TEAM_ID` set to the expected team.

### File managers and default apps

Plinth remains available in **Open With**. Users choose the default Markdown app through the operating system. Installing Plinth no longer adds separate file or folder commands to Explorer, Dolphin or Nemo by default.

- **Windows Setup** offers separate file and folder checkboxes. For silent installs, pass `/FILEMENU=1` or `/FOLDERMENU=1` before `/D=…`. Pass `0` to disable either choice. Omitted switches keep previous explicit choices. The old `/MARKDOWN` switch is retired. `/FILETYPES` still controls additional Open With listings.
- **Windows MSI** offers the same choices in the feature tree. For example, `ADDLOCAL=Main,FileMenu` installs the app with only the file command. Use `FolderMenu` for folders and their backgrounds, and `REMOVE=FileMenu,FolderMenu` to disable both on an installed copy. The former `MarkdownAssociation` feature is retired. Both installers request bottom placement for enabled commands. Explorer controls final ordering.
- **macOS** advertises Markdown, text and folders as alternate document types. Test dragging those items onto the Dock icon. Other data types may no longer be accepted there. The existing Finder service remains under **System Settings → Keyboard → Keyboard Shortcuts → Services**.
- **Linux** deb, RPM and Arch packages include optional templates. Run `/usr/share/plinth/file-manager/configure enable dolphin files` as the desktop user. Choose `dolphin` or `nemo` and `files`, `folders` or `all`. Run `/usr/share/plinth/file-manager/configure disable dolphin all` before uninstalling to remove that user's Dolphin links. Otherwise the links become inactive and work again on reinstall. AppImage installs no menus.

### Windows MSI migration ([#312](https://github.com/DEEIX-AI/plinth/issues/312))

The old family `00FDC6A5-D527-59AE-B4A5-E051B25222F3` is Winc's. Plinth now uses UUIDv5(DNS, `io.github.loosand.plinth`) for both channels. Keep the old family **detect-only**. The installer adds only known Plinth product codes to the normal major upgrade, before feature migration and transactional removal. Unknown builds and Winc stay installed.

- The allowlist in `windows/installer.wxs` comes from the MSI `Property` table of the [published x64 installers](https://github.com/DEEIX-AI/plinth/releases) for 0.0.1–0.0.8 and 0.1.0-beta.2–4. Beta.1 had no published MSI. Verify the release SHA-256, `ProductName`, `Manufacturer`, `UpgradeCode` and `ProductCode` before adding any other historical package. Rebuilding a tag generates a different product code.
- Ship the installer and updater guard together in fresh releases for both channels, preferably stable first. Keep the MSI marker, signed feeds and install path unchanged. New MSI clients skip the old packages on both channels. Roll back by shipping a corrected build under the new family. Never repoint a feed to a shared-family MSI.
- Run `windows/verify.ps1` on a clean Windows runner. Before rollout, also check both install orders with Winget Winc and the new MSI on Windows 11. Upgrade each app and uninstall each independently. Check both Start menu entries, executables and installed versions. Test silent updates from 0.0.8 and beta.4 in a custom directory with optional file associations enabled.
- Old packages can still remove each other. If an app is already missing, install the fixed Plinth MSI first, then reinstall Winc if needed. Until a fixed MSI ships, use the Plinth portable ZIP in a separate directory. For unpublished Plinth builds, remove the old Plinth entry manually before migrating.

## Artifacts & Failure Recovery

- **Built assets (`Plinth-<version>-`)**: `macos-arm64.dmg`, `macos-x64.dmg`, `linux-x64.{AppImage,deb,rpm}`, `linux-arm64.{AppImage,deb,rpm}`, `windows-x64{-setup.exe,.msi,-portable.zip}`, `windows-arm64{-setup.exe,.msi,-portable.zip}`, stable Arch packages (`plinth-<version>-1-{x86_64,aarch64}.pkg.tar.zst`), six C feeds, six frozen A feeds for stable releases and `SHA256SUMS`. Expect 29 stable GitHub files and 17 non-feed files on R2. Prereleases have 21 files. GitHub-only releases never update R2.
- For a transient runner or upload failure, rerun failed jobs only while the release is absent or still a draft. Once public, preserve the installation assets and use the scoped recovery steps below. [Rerun runner shortages](../.github/workflows/rerun-shortage.yml) already reruns CI and Release jobs that GitHub cancelled because no hosted runner picked them up, at most twice per run, and leaves every other failure alone.
- **Existing tag without release**: verify the public tag points to the intended commit, then run `gh workflow run release.yml -R DEEIX-AI/plinth --ref "refs/tags/$tag" -f "release_tag=$tag"`.
- **Source bug found after tagging**: bump `VERSION`, fix on `dev`, and request a fresh version rather than moving an already-built tag.

### Recover one channel after publication

Run the read-only check first. Resolve any GitHub asset or signature mismatch before attempting repairs. Use exactly one command for the affected channel. Both commands download and validate the published release again. Neither rebuilds packages, changes the release, moves a tag or updates the website repository.

```bash
# Beta branch only, using gh authenticated for the public repository
node release/distribution/verify-published.mjs --tag "$tag" --repair beta
# Missing mirror keys only. Export CLOUDFLARE_ACCOUNT_ID and R2_BUCKET first.
AWS_PROFILE=plinth-r2 node release/distribution/verify-published.mjs --tag "$tag" --repair r2
```

Beta recovery only writes `update-channels-c`. It compares the pinned branch head, rejects a newer release or conflicting same-version feed and uses a non-forced update. R2 recovery checks every public mirror file before writing and uses [conditional creation](https://developers.cloudflare.com/r2/api/s3/conditional-operations/) through `aws s3api put-object --if-none-match '*'`. Use an AWS CLI version with this option and R2 S3 credentials. After publication the workflow uses the same conditional S3 upload and verifies served bytes. Missing credentials, failed checks and the eight-minute timeout produce a warning and a job summary entry without blocking GitHub publication or website sync. Drafts and GitHub-only releases skip the mirror. If a key already exists or cached content remains stale, inspect the origin and wait for cache propagation. Run the full read-only check again after recovery.
