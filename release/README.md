# Releasing plinth

After **CI** succeeds for the exact `main` (or `release/*`) commit, run **Release Tag** on that
branch to verify release metadata, create the annotated tag `v<version>`, and start the Release
workflow on that tag. Release builds all native targets, verifies every artifact, and publishes the
GitHub Release automatically once every target succeeds (or leaves a draft when `--draft` is passed
to `publish.mjs`).

Commit an unused version in `VERSION` and add the matching entry to both bundled changelogs before
running Release Tag. To retry a failed build, rerun the Release workflow on the existing tag.

## Normal release runbook

### Prepare the release pull request

1. Land feature and fix pull requests in `dev` after their macOS, Linux, and Windows checks.
   Prepare the release against the current `main` and review its full diff. If the branches have
   diverged, reconcile their changes before choosing the release source. Preserve both histories
   until the candidate contains every change intended for this release.
2. Set `VERSION` to an unused version and add matching entries at the top of `CHANGELOG.md` and
   `CHANGELOG.zh-CN.md`. If the WASM source digest changed, run `bash scripts/build-web.sh` with
   the `wasm-bindgen` version in `Cargo.lock` and include the whole generated bundle and manifest.
3. Run the fast checks on the candidate before pushing it. Use the actual PR title and run the
   subject check against the branch that the PR targets.

   ```bash
   git fetch origin main dev
   GITHUB_BASE_REF=main bash scripts/check-commits.sh origin/main HEAD 'chore: prepare vX.Y.Z'
   git diff --check origin/main...HEAD
   cargo fmt --all --check
   cargo metadata --locked --no-deps --format-version 1 >/dev/null
   node release/common/check-release.mjs
   python3 scripts/wasm-assets.py check
   git ls-remote --tags origin "refs/tags/v$(node release/common/version.mjs)"
   ```

   The tag lookup must succeed and return no matches before preparing a new release.

4. Wait for both `CI` and `Commit messages` on the reviewed PR head, then promote it to `main`
   with a merge commit. If the branch also triggered CI on push, select the PR run with
   `gh run list --workflow ci.yml --event pull_request --commit <candidate-sha>`.

### Tag and watch the release

Copy the merged PR number and approved version into the commands below. Select the `push` CI run
whose `headSha` is the merge commit. The workflow also gates tag creation on that exact commit.

```bash
release_pr='<merged PR number>'
release_version='<approved X.Y.Z>'
release_sha=$(gh pr view "$release_pr" --json state,mergeCommit \
  --jq 'select(.state == "MERGED") | .mergeCommit.oid')
gh run list --workflow ci.yml --event push --branch main --commit "$release_sha" \
  --json databaseId,headSha,status,conclusion,url
```

Use the CI run ID from the output. The checks below stop the dispatch if `main` has moved or its
`VERSION` differs from the approved version.

```bash
ci_run='<CI run ID>'
ci_sha=$(gh run view "$ci_run" --json event,headBranch,headSha \
  --jq 'select(.event == "push" and .headBranch == "main") | .headSha')
source_version=$(gh api -H 'Accept: application/vnd.github.raw+json' \
  "repos/{owner}/{repo}/contents/VERSION?ref=$release_sha")
test -n "$release_sha" && test "$release_sha" = "$ci_sha" &&
  test -n "$release_version" && test "$release_version" = "$source_version" &&
  gh run watch "$ci_run" --exit-status &&
  test "$release_sha" = "$(gh api 'repos/{owner}/{repo}/branches/main' --jq .commit.sha)" &&
  gh workflow run release-tag.yml --ref main
```

The tag job starts the run on `v<version>`. Wait for that run's `Publish release` job. The two
macOS architectures, Linux x64, and Windows x64 build independently.

```bash
tag="v$release_version"
gh run list --workflow release.yml --branch "$tag" --commit "$release_sha" \
  --json databaseId,headSha,status,conclusion,url
release_run='<Release run ID>'
gh run watch "$release_run" --exit-status
gh release view "$tag" --json tagName,isDraft,isPrerelease,publishedAt,assets,url
```

### Verify the published release

Check the release URL, `publishedAt`, channel, and asset list after the workflow succeeds. A
normal stable release has nine packages, four appcasts, and `SHA256SUMS`. Confirm that
`gh api 'repos/{owner}/{repo}/releases/latest' --jq .tag_name` returns the new tag if it is the
highest stable version. Record the platform signing status on the release page from the packaging
logs.

### Recover a failed release

| Failure | Recovery |
| --- | --- |
| Candidate CI fails on source or test behavior | Fix the candidate and verify the new head. Inspect all failed platforms before pushing the correction. |
| A runner, download, or upload fails transiently | Run `gh run rerun <run-id> --failed`, then `gh run watch <run-id> --exit-status`. This reuses successful jobs and reruns dependent jobs. |
| The tag exists but no packaging run started | Verify that `gh api "repos/{owner}/{repo}/commits/refs%2Ftags%2F$tag" --jq .sha` returns the approved merge commit. Run `gh workflow run release.yml --ref main -f "release_tag=$tag"`. |
| Packaging reveals a source fix after a tag was created | Review a new candidate with a fresh version and tag. Keep the original tag attached to its original source. |
| The release is already public but a follow-on step failed | Check the published assets and the channel result before retrying. The publisher refuses to replace an already published release. |

[GitHub Actions job retry behavior](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)

## Versioning and channels

Plinth follows [Semantic Versioning 2.0.0](https://semver.org/) with a single `VERSION` file at the
repository root:

- **Core versions**:
  - `0.0.x` during early incubation, advancing to `0.1.0` at the first public milestone.
  - `0.x.y` before `1.0.0`: bump `MINOR` for new features or significant changes, `PATCH` for fixes.
  - `1.x.y` and above: bump `MAJOR` for breaking changes, `MINOR` for backwards-compatible features,
    and `PATCH` for backwards-compatible fixes.
- **Prereleases**: use `X.Y.Z-alpha.N`, `X.Y.Z-beta.N`, or `X.Y.Z-rc.N` with a positive integer
  suffix (`N >= 1`), always targeting the next stable version (`0.1.0-beta.1` -> `0.1.0-beta.2` ->
  `0.1.0`). The trailing integer is required because Windows MSI maps it to the 4th numeric field
  (`major.minor.patch.N`).
- **Branching & hotfixes**:
  - Prepare normal releases on `dev`. Review a pull request from `dev` to `main` and use a merge
    commit to bring the release into `main`. Run **Release Tag** after CI passes on that exact
    `main` commit.
  - For an urgent patch to an older stable line, branch `release/vX.Y.x` from the target stable
    tag. Apply the fix, update `VERSION` and the changelogs, then run **Release Tag** on that
    branch. Bring the fix back to `main` and `dev` as needed.
- **Update channels**:
  - **Stable builds** (`X.Y.Z`) read signed appcasts from
    `https://github.com/Loosand/plinth/releases/latest/download/appcast-*.xml`. Publishing a newer
    stable release marks it as GitHub `latest` (older hotfixes do not steal `latest` from a newer
    minor/major release).
  - **Beta builds** (`X.Y.Z-beta.N`, `alpha`, `rc`) read signed appcasts from
    `https://github.com/Loosand/plinth/releases/download/beta/appcast-*.xml`. When a beta release
    publishes, `publish.mjs` syncs its signed appcasts to the rolling `beta` prerelease tag. When a
    stable release succeeds and is the newest published version overall, `publish.mjs` also syncs
    the stable appcasts to `beta` so beta users graduate smoothly onto the stable release.

## Layout

| Path | Contents |
| --- | --- |
| `.github/workflows/release-tag.yml` | Manually tags the selected ref and starts the Release workflow |
| `.github/workflows/release.yml` | Entry point: prepare, the four platform builds, and the draft |
| `.github/workflows/release-arch-repo.yml` | Stages the signed Arch repository after a stable release is published |
| `.github/workflows/release-{prepare,macos,linux,windows}.yml` | Reusable jobs called by `release.yml` |
| `.github/actions/build-setup/` | Shared source check and toolchain setup; pins the release Rust version |
| `release/macos/` | `package.sh` (app, dmg, appcast), `verify.sh`, and Apple signing setup |
| `release/linux/` | `package.sh` (AppImage and deb), pinned packaging tools, desktop entry and AppRun |
| `release/linux/arch/` | Arch package recipe, repository staging and installer template |
| `release/windows/` | `package.ps1` (NSIS, MSI, portable zip), `sign.ps1`, `verify.ps1`, installer templates |
| `release/common/` | Shared by all platforms: version, build config, update signing, asset staging, publication |

## Version and source

The release version is the single line of the `VERSION` file at the repository root. Update it
on `dev` when preparing a version, then promote that change to `main` with the release PR.
The program reads the same file at compile time through the `plinth-version` crate.

The crates themselves carry no version: Cargo hashes a package's version into its build
artifacts, so a version in `Cargo.toml` would rebuild every crate from scratch on each release and
leave the old artifacts in `target`. `Cargo.lock` therefore does not change with the release
version. The Release workflow rejects a `Cargo.lock` that does not match `Cargo.toml`, a tag that
does not equal `v<version>`, a checkout that differs from the workflow's immutable commit, or a
tag that moved after the build began.

The Release workflow can also be dispatched manually. With `release_tag` set, a branch-context request
dispatches a new run on that existing tag. With no tag selected, a branch run builds downloadable
Actions artifacts and does not create a Release. An existing version tag is not recreated;
rerun the Release workflow on that tag to retry a failed build.

## Signing configuration

Store signing credentials as repository or organization **Actions secrets**.

| Secrets | Purpose |
| --- | --- |
| `PLINTH_UPDATE_PRIVATE_KEY` | Required: contents of a current Sparkle exported key file, base64 encoding a 32-byte Ed25519 seed |
| `SIGN_AND_NOTARIZE_SCRIPT_URL`, `SIGN_AND_NOTARIZE_BASE_URL`, `SIGN_AND_NOTARIZE_API_TOKEN`, `SIGN_AND_NOTARIZE_HELPER_URL` | Optional external Apple signing provider; configure all four together |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_PASSWORD` | Optional local Apple Developer ID provider; certificate is a base64-encoded P12 |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Optional Windows Authenticode provider; certificate is a base64-encoded PFX |

A complete external provider takes priority over local Apple credentials. Partial provider
configuration fails. With no Apple provider, packages are ad-hoc signed. Without a Windows
certificate, installers are unsigned. Updater signatures remain mandatory on every platform.

`PLINTH_UPDATE_PRIVATE_KEY` is a **Sparkle seed** that signs every update package and appcast. Store
it in this repository's Secrets; it is never shared with other projects. With the pinned Sparkle
tools, generate a dedicated Plinth key and export it using
`generate_keys --account io.github.loosand.plinth`, followed by
`generate_keys --account io.github.loosand.plinth -x <private-key-file>`. Use the exported file's contents as
the Secret; do not commit it. Older 96-byte Sparkle exports are rejected.
Keep this key across releases: an installed application trusts the public key embedded in its build.

The build derives `PLINTH_UPDATE_PUBLIC_KEY` from that seed and `PLINTH_UPDATE_CHANNELS` from the
version (see below). Neither needs a repository Variable.

## Artifacts and updates

| Platform | Release filenames, prefixed with `Plinth-<version>-` |
| --- | --- |
| macOS Apple silicon | `macos-arm64.dmg` |
| macOS Intel | `macos-x64.dmg` |
| Linux x86_64 | `linux-x64.AppImage`, `linux-x64.deb`, `linux-x64.rpm` |
| Windows x86_64 | `windows-x64-setup.exe`, `windows-x64.msi`, `windows-x64-portable.zip` |

All packages include the terminal helper. macOS containers use the same final app and retain the
macOS 11 minimum. Linux packages are built on Ubuntu 24.04; the deb declares glibc 2.39 or newer.
The rpm wraps the same binaries in a Fedora container: rpmbuild derives the glibc requirement, and
the window system libraries loaded at run time are required by soname, so it installs on Fedora 40
or newer, RHEL 10 and openSUSE Tumbleweed. Debian and RPM prerelease versions use `~` so the final
release sorts after its betas.
Stable `X.Y.Z` releases also include `plinth-<version>-1-x86_64.pkg.tar.zst` built from the same Linux
binaries. The Arch package uses pacman for updates.

Each release also has four signed appcasts for the in-app updater: `appcast-macos-arm64.xml`,
`appcast-macos-x86_64.xml`, `appcast-linux.xml`, and `appcast-windows.xml`. They list the dmg, the
AppImage, and the NSIS and MSI installers, each with its EdDSA signature; the deb, the rpm and the
portable zip are downloads only. Installs that cannot update themselves (deb, rpm, the Arch
package, the portable zip) still read their platform's appcast and only notify: the update button
opens the downloads page, or suggests `pacman -Syu` for the Arch package. `SHA256SUMS` covers the assets assembled before publication.

### Stable updates

Stable builds read signed appcasts from `https://github.com/Loosand/plinth/releases/latest/download`.
When publishing a stable release, set it as the latest release to make its appcasts available to
installed clients. Each appcast points to the installer under
`https://github.com/Loosand/plinth/releases/download/v<version>/<file name>`.

The app bundles [English](../CHANGELOG.md) and [Simplified Chinese](../CHANGELOG.zh-CN.md)
release notes. Add a `## <version> · <date>` heading and an entry in each language before tagging.
The in-app browser link points to the full GitHub release history.

Windows NSIS installations are per-user; MSI installations are per-machine and use the fixed
UpgradeCode `00FDC6A5-D527-59AE-B4A5-E051B25222F3`. Do not change it between releases. Each installer
writes `plinth-installation` beside the executable. The updater selects the matching NSIS/MSI
enclosure, verifies its signature, waits for the app to exit, installs silently, and restarts only
when requested. MSI updates request elevation when required. Portable Windows and deb installations
continue to use manual or package-manager updates.

### Optional Arch repository

The stable GitHub Release includes a standalone Arch package. To also distribute a signed pacman
repository, set the `PLINTH_ARCH_REPO_URL` Actions variable to the public HTTPS base serving
`install-arch.sh`, `plinth-arch.asc` and `x86_64/`. The **Release · Sign Arch repository** workflow
runs after a stable Release is published when that variable is set. Configure these Actions secrets.

| Name | Value |
| --- | --- |
| `PLINTH_ARCH_SIGNING_PRIVATE_KEY` | Passphrase-protected OpenPGP signing key exported with `gpg --armor --export-secret-keys <fingerprint>` |
| `PLINTH_ARCH_SIGNING_PASSPHRASE` | Passphrase for the Arch signing key |
| `PLINTH_ARCH_SIGNING_FINGERPRINT` | Full 40-digit uppercase fingerprint without spaces |

After signing succeeds, download `plinth-arch-repo-<tag>.zip` from the release's Assets and deploy its
contents at the configured HTTPS base. Deploy releases in version order. Upload the
versioned package and its signature before publishing the indexes and matching signatures together.
Use the generated installer and publish the full fingerprint on the download page after verifying
the first deployment.

For local signing, set the same fingerprint and repository URL, then run `bash release/linux/arch/prepare-repo.sh --tag
v1.2.3 --out target/plinth-arch-v1.2.3` on an Arch machine with the signing key and an authenticated `gh`.

Once the deployed repository is verified, link to its installer from the download page. Until then,
link users to the standalone Arch package in GitHub Releases.

## Verification and publication

Before uploading, macOS checks both container contents, architectures, minimum system versions,
signatures and notarization where configured. Linux checks the AppImage for bundled Wayland
libraries, inspects the deb, and installs the stable Arch package in a clean container. Windows checks
signatures and exercises NSIS/MSI installation and the update launcher using paths containing spaces.

The single publication job requires all four verified target artifacts. It refuses missing,
duplicate or unexpected assets, multiple drafts for the tag, and replacing an already published
Release. Retrying a draft replaces the same expected asset names. Once every target passes
verification, `publish.mjs` publishes the release (unless `--draft` is passed), marks `latest` only
for the highest published stable version, and updates the rolling `beta` appcast channel when
applicable. Include the signing status and known platform limitations in the public release notes.

Before promoting a release, install the public macOS Developer ID-signed and notarized DMG and the
Authenticode-signed Windows installer on clean systems. Exercise each advertised channel from download
through first launch, opening and saving a Markdown file, and updating from the last public version.
Confirm external-edit conflicts and unsaved-file recovery with a disposable example folder.
