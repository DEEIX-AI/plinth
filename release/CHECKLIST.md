# Stable release checklist

Follow these steps in order for a stable release. The [release guide](README.md) explains why each check exists, the update channels and how to recover a published release. When a change automates a step, delete that step here in the same pull request.

The commands assume `gh` is signed in to an account that can run workflows in `DEEIX-AI/plinth`.

```sh
export GH_REPO=DEEIX-AI/plinth
version=X.Y.Z   # the new version
```

## 1. Prepare the version on `dev`

1. Branch `chore/prepare-vX-Y-Z` from the latest `dev`.
2. Set `VERSION` to `$version`.
3. Add `## $version · YYYY-MM-DD` to [docs/changelog/en.md](../docs/changelog/en.md) and [docs/changelog/zh-CN.md](../docs/changelog/zh-CN.md). Follow the headings and tone in the [release guide](README.md#1-prepare-version-and-bilingual-changelogs).
4. Run the local checks:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo xtask test --all
   RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
   node release/common/check-release.mjs
   node --test release/tests/*.test.mjs
   git ls-remote --tags https://github.com/DEEIX-AI/plinth.git "refs/tags/v$version"   # must print nothing
   ```

5. Open the pull request into `dev` and merge it after CI passes.

From here until publication, accept only fixes into this release. Hold new features, refactors and performance work for the next version.

## 2. Run full CI on the release commit

1. Record the commit once the merge lands:

   ```sh
   git fetch origin dev && sha=$(git rev-parse origin/dev)
   ```

2. Check whether `$sha` already has a complete CI run. A successful push or nightly run counts; pull request and cancelled runs do not.

   ```sh
   SOURCE_SHA="$sha" node release/common/main-release.mjs
   ```

   If it reports that no run exists, start one on `dev` while its head is still `$sha`, wait, and run the check again:

   ```sh
   gh workflow run ci.yml --ref dev
   gh run list --workflow ci.yml --event workflow_dispatch --limit 1   # note the run ID
   gh run watch <run-id>
   ```

3. Confirm the reporting route, and record the Intel Mac line from the check above:

   ```sh
   gh api repos/DEEIX-AI/plinth/private-vulnerability-reporting --jq .enabled
   ```

## 3. Cut the release branch and grant signing access

1. Create the branch at the exact commit. The **Protect release branches** ruleset already blocks updates, force pushes and deletion for `release/*`, so a separate pin ruleset is not needed.

   ```sh
   gh api repos/DEEIX-AI/plinth/git/refs -f ref="refs/heads/release/$version" -f sha="$sha"
   ```

2. Allow only this branch in the `signing` and `release` environments:

   ```sh
   for env in signing release; do
     gh api -X POST "repos/DEEIX-AI/plinth/environments/$env/deployment-branch-policies" \
       -f name="release/$version" -f type=branch
   done
   ```

## 4. Run the release

```sh
gh workflow run release.yml --ref "release/$version" -f expected_sha="$sha" -f expected_version="$version"
gh run list --workflow release.yml --limit 1   # note the run ID
gh run watch <run-id>
```

A normal run takes about 25 minutes. Handle known failures as follows:

| Symptom | Cause | Action |
| --- | --- | --- |
| A macOS job is cancelled with "The job was not acquired by Runner of type hosted" | GitHub's macOS arm64 runners are at capacity | **Rerun runner shortages** reruns the failed jobs automatically, up to two times. After that, `gh run rerun <run-id> --failed`. |
| **Advance main** fails with HTTP 422 "Required status check \"release/verified\" is expected" after six attempts | The statuses are still not visible to the branch rules | Check the two statuses on `$sha`, then `gh run rerun <run-id> --failed`. |
| A build or verification fails because of the source | Code or packaging bug | Fix it on `dev` and restart from step 2. The release branch is locked, so cut `release/$version-<short-sha>` from the new commit. If the tag already exists, use a new version instead. |
| Anything else after publication | — | Stop. Follow [recover one channel after publication](README.md#recover-one-channel-after-publication). Never rerun publication on a public release. |

## 5. Verify the publication

```sh
gh release view "v$version" --json tagName,isDraft,isPrerelease,publishedAt,url
node release/distribution/verify-published.mjs --tag "v$version" --sha "$sha"
test "$(git ls-remote origin refs/heads/main | cut -f1)" = "$sha" && echo "main advanced"
```

Open the release page and check that the source link resolves to `$sha`.

## 6. Website, Scoop and cleanup

1. **Website.** Check the **Release · Sync website** run that the release queued. It currently fails at **Resolve published source** because the `website` environment does not exist. Until it is set up as described in [enable website sync](README.md#enable-website-sync), update the website by hand and check `/downloads`, `/zh/downloads` and `/wasm/SOURCE.txt`.
2. **Scoop.** Download `SHA256SUMS` from the release, then:

   ```sh
   node release/windows/scoop.mjs --version "$version" --checksums /path/to/SHA256SUMS
   node release/windows/scoop.mjs --check
   ```

   Submit the updated [manifest](../bucket/plinth.json) through a pull request into `dev`.
3. **Revoke signing access.** Remove the branch from both environments:

   ```sh
   for env in signing release; do
     id=$(gh api "repos/DEEIX-AI/plinth/environments/$env/deployment-branch-policies" \
       --jq ".branch_policies[] | select(.name == \"release/$version\") | .id")
     [ -n "$id" ] && gh api -X DELETE "repos/DEEIX-AI/plinth/environments/$env/deployment-branch-policies/$id"
   done
   ```

4. **Upgrade on real devices.** Update from the previous stable release on each platform and record the version after restart, whether notes and drafts survived, and the results for cancellation and failed installation.
5. **Record the release.** Keep the source SHA, the CI and release run links, the verification output, skipped checks, reruns and their causes, and the time from the prepare commit to publication.
