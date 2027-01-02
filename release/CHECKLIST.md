# Stable release checklist

Follow these steps in order for a stable release. The [release guide](README.md) explains why each check exists, the update channels and how to recover a published release. When a change automates a step, delete that step here in the same pull request.

The commands assume `gh` is signed in to an account that can run workflows in `DEEIX-AI/plinth`. [`release/cli.mjs`](cli.mjs) only drafts files, checks and fast-forwards `main`. The release workflow does the signing, tagging and publication.

## 1. Prepare the version on `dev`

1. Branch `chore/prepare-vX-Y-Z` from the latest `dev` and run:

   ```sh
   node release/cli.mjs prepare X.Y.Z
   ```

   It raises `VERSION` and drafts both [changelogs](../docs/changelog/en.md) from the commit subjects since the last tag.
2. Rewrite both changelog sections for readers, following the headings and tone in the [release guide](README.md#1-prepare-version-and-bilingual-changelogs). The Chinese file starts with English drafts.
3. [Check language pack compatibility](README.md#official-language-packs) with the previous public catalog and ZIPs before testing new translations.
4. Run `cargo fmt --all --check`, `node release/common/check-release.mjs` and `node --test release/tests/*.test.mjs`, commit `chore(release): prepare Plinth X.Y.Z`, open the pull request into `dev` and merge it after CI passes.

From here until publication, accept only fixes into this release. Hold new features, refactors and performance work for the next version.

## 2. Advance `main`

```sh
node release/cli.mjs ship          # checks only
node release/cli.mjs ship --yes    # fast-forwards main to the head of dev
```

`ship` checks that the version is unused, that `main` fast-forwards and that the commit has a successful full CI run (push, nightly or manual). If CI is missing because pushes to `dev` cancelled each other, run `gh workflow run ci.yml -R DEEIX-AI/plinth --ref dev`, wait for it, and run `ship` again.

Moving `main` starts **Release · Start from main**, which repeats the checks and dispatches **Release** on `main`.

## 3. Approve publication

The six platform builds take about 25 minutes. **Rerun runner shortages** reruns jobs that GitHub cancelled for lack of a macOS runner. When the builds pass, the run waits at **Publish release** for approval in the `release` environment.

1. Open the run from `gh run list -R DEEIX-AI/plinth --workflow release.yml --limit 1`. Check that every build passed and that the summary shows the expected version and commit.
2. Choose **Review deployments**, select `release` and approve. The workflow creates the tag, publishes the release, verifies the public downloads and queues the website sync.

To stop instead, reject the deployment. No tag or release exists yet, so fix the problem on `dev` and repeat from step 2 with the same version.

| Symptom | Action |
| --- | --- |
| **Start from main** fails with "already released" | `VERSION` was not raised. Raise it on `dev`, then advance `main` again. |
| **Start from main** fails with "Run full ci.yml" | Run full CI on that commit, then rerun **Release · Start from main** from the Actions page. |
| A macOS job is still cancelled after two automatic reruns | `gh run rerun <run-id> --failed -R DEEIX-AI/plinth` |
| A build or verification fails because of the source | Reject the deployment if it is waiting. Fix on `dev` and repeat from step 2. If the tag already exists, raise the version. |
| Anything fails after publication | Stop. Follow [recover one channel after publication](README.md#recover-one-channel-after-publication). Never rerun publication on a public release. |

## 4. Verify and record

```sh
node release/cli.mjs verify X.Y.Z
```

Check the **Verify public downloads** job summary for pending feed routes. A Cloudflare challenge on a hosted runner requires a successful workstation check before marking those routes verified. The command above runs the full public download check and prints a release record with the commit, run links and times. Save it with the maintainer's release notes and fill in the timeline, problems and device results.

## 5. Website, Scoop and devices

1. **Website.** Check **Sync Plinth release** in the website repository. If no run started, follow the [website sync and retry instructions](README.md#4-update-the-website-and-scoop). For a new site commit, confirm **Site checks** and deployment succeeded. Verify `/downloads`, `/zh/downloads` and `/wasm/SOURCE.txt` on the live site.
2. **Scoop.** Download `SHA256SUMS` from the release, then:

   ```sh
   node release/windows/scoop.mjs --version "X.Y.Z" --checksums /path/to/SHA256SUMS
   node release/windows/scoop.mjs --check
   ```

   Submit the updated [manifest](../bucket/plinth.json) through a pull request into `dev`.
3. **Upgrade on real devices.** Update from the previous stable release on each platform and record the version after restart, whether notes and drafts survived, and the results for cancellation and failed installation.
