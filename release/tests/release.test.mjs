import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { mkdirSync, copyFileSync, readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { releaseAssets, releasePlatforms } from "../common/collect-assets.mjs";
import { checkSigner, publicKey, signFeed, signedAppcast, verifyFeed, verificationKey, verifyStagedUpdates } from "../common/sign-updates.mjs";
import { checkRelease } from "../common/check-release.mjs";
import { betaBase, pinnedKeys, verifyBuild, STABLE_CHANNEL_BASE, channelBase, channelOf, msiVersion, updateChannels } from "../common/config.mjs";
import { requireReleaseCI, mainReleaseTag } from "../common/main-release.mjs";
import { shortageRerun } from "../common/rerun-shortage.mjs";
import { prepareDraft, verifySourceTag, buildReleasePayload, formatReleaseChangelog, publishDraft, releaseNotes, shouldMarkLatest, shouldSyncBetaChannel, syncBetaChannel } from "../common/publish.mjs";
import { compareSemver, isPrerelease, parseSemver, root } from "../common/version.mjs";
import { parsePortableChecksum, updateScoopManifest, validateScoopManifest } from "../windows/scoop.mjs";
import { extractAssetSizes, updateReleasesTs, wasmBindgenVersion } from "../web/sync.mjs";

test("main publication requires the approved version, commit and dispatch context", () => {
  const sha = "a".repeat(40);
  const candidate = {
    ref: "refs/heads/main", event: "workflow_dispatch", sha,
    version: "0.0.6", expectedVersion: "0.0.6", expectedSha: sha, existingTag: "",
  };
  assert.equal(mainReleaseTag(candidate), "v0.0.6");
  assert.equal(mainReleaseTag({ ...candidate, ref: "refs/heads/release/0.1.0-beta" }), "v0.0.6");
  assert.equal(mainReleaseTag({ ...candidate, expectedVersion: "", expectedSha: "" }), "");
  for (const mismatch of [
    { ref: "refs/heads/dev" }, { ref: "refs/tags/v0.0.6" }, { event: "push" },
    { existingTag: "v0.0.5" }, { expectedSha: "" }, { expectedSha: "b".repeat(40) },
    { expectedVersion: "" }, { expectedVersion: "0.0.7" },
  ]) {
    assert.throws(() => mainReleaseTag({ ...candidate, ...mismatch }), JSON.stringify(mismatch));
  }
});

test("stable publication needs one successful full CI run on the same source SHA", () => {
  const sha = "a".repeat(40);
  const repository = "owner/source";
  const repo = { full_name: repository };
  const success = { id: 42, head_sha: sha, event: "workflow_dispatch", path: ".github/workflows/ci.yml",
    repository: repo, head_repository: repo, status: "completed", conclusion: "success", html_url: "https://example.org/42" };
  const jobs = ["Changes", "lint (Linux)", "lint (Windows)", "test (macOS)", "test (Linux)", "test (Windows)", "CI"]
    .map((name) => ({ name, run_id: 42, head_sha: sha, status: "completed", conclusion: "success" }));
  const check = (runs, results = jobs) => requireReleaseCI({
    sha, repository, version: "0.1.0", read(endpoint) {
      assert.ok(endpoint.startsWith("repos/owner/source/actions/"));
      if (endpoint.includes("workflows/ci.yml/runs")) {
        assert.ok(endpoint.includes(`head_sha=${sha}`));
        return [{ workflow_runs: [] }, { workflow_runs: runs }];
      }
      assert.match(endpoint, /runs\/42\/jobs\?filter=latest/);
      return [{ jobs: results.slice(0, 4) }, { jobs: results.slice(4) }];
    },
  });
  assert.match(check([success]), /example.org\/42/);
  // Full CI on dev pushes and the nightly schedule counts like a manual run.
  for (const event of ["push", "schedule"]) assert.match(check([{ ...success, event }]), /example.org\/42/);
  // A cancelled newer run (a superseded push, a runner shortage) does not hide an older success.
  assert.match(check([{ ...success, id: 43, event: "push", conclusion: "cancelled" }, success]), /example.org\/42/);
  assert.throws(() => check([{ ...success, conclusion: "cancelled" }]), /Run full/);
  assert.match(check([success]), /Intel Mac.*not recorded/);
  const oldStep = { name: "Test Intel Mac platform bindings under Rosetta", status: "completed", conclusion: "success" };
  assert.match(check([success], jobs.map(job => ({ ...job, steps: [oldStep] }))), /Intel Mac.*not recorded/);
  for (const [conclusion, expected] of [["success", "passed"], ["skipped", "skipped"]]) {
    const step = { name: "Run Intel Mac platform tests with Rosetta", status: "completed", conclusion };
    const evidence = check([success], jobs.map(job => job.name === "test (macOS)" ? { ...job, steps: [step] } : job));
    assert.match(evidence, new RegExp("Intel Mac.*" + expected));
    const intelJob = { name: "test (macOS Intel)", run_id: 42, head_sha: sha, status: "completed", conclusion: "success", steps: [step] };
    const splitEvidence = check([success], [...jobs, intelJob]);
    assert.match(splitEvidence, new RegExp("Intel Mac.*" + expected));
  }
  const okIntel = { name: "test (macOS Intel)", run_id: 42, head_sha: sha, status: "completed", conclusion: "success" };
  for (const change of [{ conclusion: "failure" }, { conclusion: "skipped" }, { status: "queued" }, { run_id: 41 }, { head_sha: "b".repeat(40) }]) {
    assert.throws(() => check([success], [...jobs, { ...okIntel, ...change }]), /test \(macOS Intel\)/);
  }
  assert.throws(() => check([success], [...jobs, okIntel, okIntel]), /test \(macOS Intel\)/);
  for (const change of [
    { head_sha: "b".repeat(40) }, { event: "pull_request" }, { path: ".github/workflows/other.yml" },
    { head_repository: { full_name: "fork/source" } }, { repository: { full_name: "owner/public" } },
  ]) assert.throws(() => check([{ ...success, ...change }]), /Run full/);
  for (const change of [{ conclusion: "failure" }, { status: "in_progress", conclusion: null }]) {
    assert.throws(() => check([{ ...success, ...change }, success]), /CI for/);
  }
  // Advancing main starts an incomplete main push CI alongside release-start.yml; it must not
  // shadow an earlier completed success on dev, while failures or dev in-progress runs still block.
  const devSuccess = { ...success, event: "push", head_branch: "dev" };
  for (const status of ["queued", "in_progress"]) {
    assert.match(check([{ ...success, id: 44, event: "push", head_branch: "main", status, conclusion: null }, devSuccess]), /example.org\/42/);
  }
  assert.throws(() => check([{ ...success, id: 45, event: "push", head_branch: "main", status: "completed", conclusion: "failure" }, devSuccess]), /CI for/);
  assert.throws(() => check([{ ...success, id: 46, event: "push", head_branch: "dev", status: "in_progress", conclusion: null }, devSuccess]), /CI for/);
  assert.throws(() => check([{ ...success, id: 47, event: "push", head_branch: "main", status: "in_progress", conclusion: null }]), /CI for/);
  for (const change of [{ conclusion: "skipped" }, { status: "queued" }, { run_id: 41 }, { head_sha: "b".repeat(40) }]) {
    assert.throws(() => check([success], jobs.map((job, i) => i === 5 ? { ...job, ...change } : job)), /test \(Windows\)/);
  }
  assert.throws(() => check([success], jobs.slice(1)), /Changes/);
  assert.throws(() => check([success], [...jobs, jobs[0]]), /Changes/);
  for (const options of [{ version: "0.1.0-beta.7" }, { version: "0.1.0", draft: true }]) {
    assert.equal(requireReleaseCI({ ...options, read: () => assert.fail("unexpected API request") }), undefined);
  }
});

test("only runner shortages are rerun automatically, and only twice", () => {
  const shortage = [{ message: "The job was not acquired by Runner of type hosted even after multiple attempts" }];
  const notes = { 1: shortage, 2: [{ message: "Process completed with exit code 101." }] };
  const annotations = id => notes[id] ?? [];
  const macos = { id: 1, name: "test (macOS)", conclusion: "cancelled" };
  const summary = { id: 9, name: "CI", conclusion: "failure" };
  const passed = { id: 3, name: "test (Linux)", conclusion: "success" };
  const skipped = { id: 4, name: "Publish release", conclusion: "skipped" };
  const decide = (jobs, attempt = 1) => shortageRerun({ attempt, jobs, annotations });
  assert.equal(decide([macos, summary, passed, skipped]).rerun, true);
  assert.equal(decide([macos, passed], 2).rerun, true);
  assert.match(decide([macos], 3).reason, /limit/);
  assert.equal(decide([passed, skipped]).rerun, false);
  assert.equal(decide([summary]).rerun, false);
  for (const real of [
    { id: 2, name: "test (Windows)", conclusion: "failure" },
    { id: 2, name: "test (Windows)", conclusion: "cancelled" },
    { id: 5, name: "macOS / Build macos-arm64", conclusion: "timed_out" },
  ]) {
    const decision = decide([macos, real, summary]);
    assert.equal(decision.rerun, false);
    assert.match(decision.reason, new RegExp(real.name.replace(/[()]/g, "\\$&")));
  }
});

test("parseSemver parses stable, prerelease, and build metadata", () => {
  assert.deepEqual(parseSemver("0.0.2"), {
    major: 0,
    minor: 0,
    patch: 2,
    prerelease: [],
    build: null,
  });
  assert.deepEqual(parseSemver("0.1.0-beta.12+abc.1"), {
    major: 0,
    minor: 1,
    patch: 0,
    prerelease: ["beta", 12],
    build: "abc.1",
  });
  assert.equal(isPrerelease("0.1.0-beta.1"), true);
  assert.equal(isPrerelease("0.1.0"), false);
  assert.throws(() => parseSemver("01.0.0"));
  assert.throws(() => parseSemver("0.1.0-beta.01"));
  assert.throws(() => parseSemver("v0.1.0"));
});

test("compareSemver follows SemVer 2.0 precedence", () => {
  assert.equal(compareSemver("0.0.2", "0.1.0-beta.1"), -1);
  assert.equal(compareSemver("0.1.0-alpha.1", "0.1.0-beta.1"), -1);
  assert.equal(compareSemver("0.1.0-beta.2", "0.1.0-beta.10"), -1);
  assert.equal(compareSemver("0.1.0-beta.10", "0.1.0-rc.1"), -1);
  assert.equal(compareSemver("0.1.0-rc.1", "0.1.0"), -1);
  assert.equal(compareSemver("0.1.0+build.1", "0.1.0+build.2"), 0);
  assert.equal(compareSemver("0.2.0", "0.1.1"), 1);
  assert.equal(compareSemver("0.1.0-1", "0.1.0-beta"), -1);
  assert.equal(compareSemver("0.1.0-beta", "0.1.0-beta.1"), -1);
});

test("channelOf, channelBase, and msiVersion resolve expected values", () => {
  assert.equal(channelOf("0.1.0"), "stable");
  assert.equal(channelOf("0.1.0-beta.3"), "beta");
  assert.equal(
    channelBase("0.1.0"),
    "https://github.com/DEEIX-AI/plinth/releases/latest/download",
  );
  assert.equal(
    channelBase("0.1.0-beta.3"),
    "https://raw.githubusercontent.com/DEEIX-AI/plinth/update-channels/beta",
  );
  assert.equal(msiVersion("0.1.0"), "0.1.0");
  assert.equal(msiVersion("0.1.0-beta.3"), "0.1.0.3");
  assert.equal(
    updateChannels("0.1.0"),
    `stable=${STABLE_CHANNEL_BASE}/unified-{feed} beta=${betaBase("0.1.0")}`,
  );
  assert.equal(
    updateChannels("0.1.0-beta.8"),
    `beta=${betaBase("0.1.0-beta.8")} stable=${STABLE_CHANNEL_BASE}/unified-{feed}`,
  );
});

test("release notes read both packaged archives and point to the tagged translation", () => {
  const version = readFileSync(join(root, "VERSION"), "utf8").trim();
  const archive = (lang) => readFileSync(join(root, `docs/changelog/${lang}.md`), "utf8");
  const headings = (lang) => archive(lang).match(/^## .+$/gm);
  assert.deepEqual(headings("zh-CN"), headings("en"));
  assert.ok(releaseNotes(version, { directory: root }).includes(`/blob/v${version}/docs/changelog/zh-CN.md`));
  const body = releaseNotes(version, { directory: root, embedZhChangelog: true });
  for (const lang of ["en", "zh-CN"]) {
    assert.ok(body.includes(formatReleaseChangelog(archive(lang), version)));
  }
});

test("checkRelease validates version, prerelease format, and categorized changelogs", () => {
  const dir = mkdtempSync(join(tmpdir(), "plinth-release-check-"));
  try {
    mkdirSync(join(dir, "docs/changelog"), { recursive: true });
    writeFileSync(join(dir, "VERSION"), "0.1.0-rc.1\n");
    writeFileSync(
      join(dir, "docs/changelog/en.md"),
      "## 0.1.0-rc.1 · 2026-12-05\n\n### ✨ Feature\n\n- Beta 1.\n",
    );
    writeFileSync(
      join(dir, "docs/changelog/zh-CN.md"),
      "## 0.1.0-rc.1 · 2026-12-05\n\n### ✨ 新功能\n\n- 测试版 1。\n",
    );

    const ok = checkRelease({ directory: dir });
    assert.equal(ok.version, "0.1.0-rc.1");
    assert.equal(ok.channel, "beta");
    assert.equal(ok.msiVersion, "0.1.0.1");
    assert.throws(() => checkRelease({ version: "0.1.0+build.1", requireChangelog: false }), /build metadata/);
    assert.throws(() => checkSigner("0.1.0-beta.7+build.1", pinnedKeys.unified), /build metadata/);

    assert.throws(
      () => checkRelease({ directory: dir, version: "0.1.0-beta", requireChangelog: false }),
      /prerelease version must match/,
    );
    assert.throws(
      () => checkRelease({ directory: dir, version: "0.1.0-beta.0", requireChangelog: false }),
      /suffix must be >= 1/,
    );
    assert.throws(
      () => checkRelease({ directory: dir, version: "0.1.0", requireChangelog: true }),
      /docs\/changelog\/en\.md is missing heading/,
    );

    writeFileSync(join(dir, "docs/changelog/en.md"), "## 0.1.0-rc.1 · 2026-12-05\n\n- Uncategorized.\n");
    assert.throws(
      () => checkRelease({ directory: dir }),
      /must include at least one category heading/,
    );

    writeFileSync(
      join(dir, "docs/changelog/en.md"),
      "## 0.1.0-rc.1 · 2026-12-05\n\n### What's new\n\n- Wrong heading.\n",
    );
    assert.throws(
      () => checkRelease({ directory: dir }),
      /unrecognized category/,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("formatReleaseChangelog and releaseNotes compose GitHub release bodies cleanly", () => {
  const sample = [
    "## 0.2.0 · 2026-12-10",
    "",
    "### ✨ Feature",
    "",
    "- Add grouped release notes ([#148](https://github.com/DEEIX-AI/plinth/issues/148))",
    "",
    "[Release downloads and installation notes](https://github.com/DEEIX-AI/plinth/releases/tag/v0.2.0)",
    "",
    "## 0.1.0 · 2026-12-01",
    "",
    "### 🐛 Fixed",
    "",
    "- Earlier item",
  ].join("\n");

  const section = formatReleaseChangelog(sample, "0.2.0");
  assert.match(section, /^### ✨ Feature/);
  assert.doesNotMatch(section, /Release downloads and installation notes/);
  assert.doesNotMatch(section, /Earlier item/);

  const body = releaseNotes("0.2.0", { changelog: sample });
  assert.ok(body.indexOf("### ✨ Feature") < body.indexOf("### ⏬ Download"));
  assert.match(body, /Plinth-0\.2\.0-macos-arm64\.dmg/);
  assert.match(body, /Plinth-0\.2\.0-linux-arm64\.AppImage/);
  assert.match(body, /plinth-0\.2\.0-1-aarch64\.pkg\.tar\.zst/);
  assert.match(body, /Plinth-0\.2\.0-windows-arm64-setup\.exe/);
  assert.match(body, /Plinth-0\.2\.0-windows-arm64\.msi/);
  assert.match(body, /Plinth-0\.2\.0-windows-arm64-portable\.zip/);
  assert.match(body, /SHA256SUMS/);
  assert.ok(body.includes("https://github.com/DEEIX-AI/plinth/security"));
  assert.ok(body.includes("mailto:contact@plinthwrite.com"));
  assert.match(body, /https:\/\/github\.com\/DEEIX-AI\/plinth\/blob\/v0\.2\.0\/docs\/changelog\/zh-CN\.md/);

  const zhSample = [
    "## 0.2.0 · 2026-12-10",
    "",
    "### ✨ 新功能",
    "",
    "- 新增分组发布日志",
  ].join("\n");
  const sourceRef = "a".repeat(40);
  const embeddedBody = releaseNotes("0.2.0", {
    sourceRef,
    changelog: sample,
    zhChangelog: zhSample,
    embedZhChangelog: true,
  });
  assert.match(embeddedBody, /<details>\n<summary>简体中文更新日志<\/summary>/);
  assert.match(embeddedBody, /新增分组发布日志/);
  assert.ok(body.includes("https://github.com/DEEIX-AI/plinth/archive/v0.2.0.tar.gz"));
  assert.ok(embeddedBody.includes(`https://github.com/DEEIX-AI/plinth/archive/${sourceRef}.tar.gz`));
  for (const notes of [body, embeddedBody]) {
    assert.match(notes, /GPL-3.0-or-later/);
    assert.doesNotMatch(notes, /proprietary|release-stub/i);
  }
  assert.doesNotMatch(embeddedBody, /blob\/v0\.2\.0\/docs\/changelog\/zh-CN\.md/);
});

test("all historical versions in checked-in changelogs pass categorized validation", () => {
  for (const version of ["0.0.1", "0.0.2", "0.0.3", "0.0.4", "0.0.5", "0.0.6", "0.0.7", "0.0.8"]) {
    checkRelease({ directory: root, version });
  }
});

test("shouldMarkLatest and shouldSyncBetaChannel handle beta, graduation, and hotfixes", () => {
  const rel = (tag_name, prerelease = tag_name.includes("-"), draft = false) => ({
    tag_name,
    prerelease,
    draft,
  });

  // The beta.1 tag has no verified signer.
  assert.equal(shouldMarkLatest("0.1.0-beta.1", [rel("v0.0.2")]), false);
  assert.equal(shouldSyncBetaChannel("0.1.0-beta.1", [rel("v0.0.2")]), false);

  // 2. Stable 0.1.0 graduating 0.1.0-beta.2 when beta channel exists -> makeLatest=true, syncBeta=true
  const withBeta = [rel("v0.0.2"), rel("v0.1.0-beta.2"), rel("beta", true)];
  assert.equal(shouldMarkLatest("0.1.0", withBeta), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", withBeta), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", [rel("v0.0.8"), rel("v0.1.0-beta.2")]), true);

  // 3. Seed the dedicated C Beta endpoint even on its first stable release.
  assert.equal(shouldMarkLatest("0.1.0", [rel("v0.0.2")]), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", [rel("v0.0.2")]), true);

  // 4. Hotfix 0.1.1 when 0.2.0 is already published -> makeLatest=false, syncBeta=false
  const after020 = [rel("v0.1.0"), rel("v0.2.0"), rel("beta", true)];
  assert.equal(shouldMarkLatest("0.1.1", after020), false);
  assert.equal(shouldSyncBetaChannel("0.1.1", after020), false);

  // 5. Hotfix 0.1.1 when 0.1.0 is latest stable AND 0.2.0-beta.1 is published -> makeLatest=true, syncBeta=false
  const during020Beta = [rel("v0.1.0"), rel("v0.2.0-beta.1"), rel("beta", true)];
  assert.equal(shouldMarkLatest("0.1.1", during020Beta), true);
  assert.equal(shouldSyncBetaChannel("0.1.1", during020Beta), false);
});

test("checked-in Scoop manifest passes validation", () => {
  const manifest = JSON.parse(readFileSync(join(root, "bucket", "plinth.json"), "utf8"));
  validateScoopManifest(manifest);
  const cli = join(root, "release/windows/scoop.mjs");
  const output = execFileSync(process.execPath, [cli, "--check"], { cwd: tmpdir(), encoding: "utf8" });
  assert.ok(output.includes(`version=${manifest.version}`));
  const guide = readFileSync(join(root, "release/README.md"), "utf8");
  assert.ok(guide.includes('node release/windows/scoop.mjs --version "$version" --checksums /path/to/SHA256SUMS`'));
  assert.ok(guide.includes("(../bucket/plinth.json)"));
});

test("Scoop generation and validation agree on license and required architectures", t => {
  const dir = mkdtempSync(join(tmpdir(), "plinth-scoop-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const manifestPath = join(dir, "plinth.json");
  copyFileSync(join(root, "bucket/plinth.json"), manifestPath);
  const sha256 = "a".repeat(64);
  for (const version of ["0.0.11", "0.0.12", "0.1.0"]) {
    const manifest = updateScoopManifest({ version, sha256, arm64Sha256: "b".repeat(64), manifestPath });
    assert.equal(manifest.license, version === "0.0.11" ? "Proprietary" : "GPL-3.0-or-later");
    assert.throws(() => validateScoopManifest({ ...manifest, license: "Apache-2.0" }), /license/);
    delete manifest.architecture.arm64;
    assert.throws(() => validateScoopManifest(manifest), /arm64/);
    const original = readFileSync(manifestPath);
    assert.throws(() => updateScoopManifest({ version, sha256, manifestPath }), /arm64/);
    assert.throws(() => execFileSync(process.execPath, [join(root, "release/windows/scoop.mjs"),
      "--version", version, "--sha256", sha256, "--manifest", manifestPath], { stdio: "pipe" }), /arm64/);
    assert.deepEqual(readFileSync(manifestPath), original);
  }
});

test("parsePortableChecksum and updateScoopManifest validate and update version and digest", () => {
  const digest = "a".repeat(64);
  const armDigest = "c".repeat(64);
  const checksums = [
    `${"b".repeat(64)}  Plinth-0.1.0-windows-x64.msi`,
    `${digest}  Plinth-0.1.0-windows-x64-portable.zip`,
    `${armDigest}  Plinth-0.1.0-windows-arm64-portable.zip`,
  ].join("\n");
  assert.equal(parsePortableChecksum(checksums, "0.1.0"), digest);
  assert.equal(parsePortableChecksum(checksums, "0.1.0", "arm64"), armDigest);
  assert.throws(() => parsePortableChecksum(checksums, "0.2.0"), /missing Plinth-0\.2\.0-windows-x64-portable\.zip/);
  assert.throws(() => parsePortableChecksum("not-a-hash  file.zip", "0.1.0"), /Invalid SHA256SUMS line/);

  const dir = mkdtempSync(join(tmpdir(), "plinth-scoop-manifest-"));
  try {
    const manifestPath = join(dir, "plinth.json");
    writeFileSync(manifestPath, readFileSync(join(root, "bucket", "plinth.json"), "utf8"));
    const updated = updateScoopManifest({ version: "0.1.0", sha256: digest, arm64Sha256: armDigest, manifestPath });
    assert.equal(updated.version, "0.1.0");
    assert.equal(updated.license, "GPL-3.0-or-later");
    assert.equal(
      updated.architecture["64bit"].url,
      "https://github.com/DEEIX-AI/plinth/releases/download/v0.1.0/Plinth-0.1.0-windows-x64-portable.zip",
    );
    assert.equal(updated.architecture["64bit"].hash, digest);
    assert.equal(
      updated.architecture.arm64.url,
      "https://github.com/DEEIX-AI/plinth/releases/download/v0.1.0/Plinth-0.1.0-windows-arm64-portable.zip",
    );
    assert.equal(updated.architecture.arm64.hash, armDigest);
    assert.equal(
      updated.autoupdate.architecture.arm64.url,
      "https://github.com/DEEIX-AI/plinth/releases/download/v$version/Plinth-$version-windows-arm64-portable.zip",
    );
    validateScoopManifest(JSON.parse(readFileSync(manifestPath, "utf8")));

    assert.equal(updateScoopManifest({ version: "0.0.10", sha256: digest, manifestPath }).license, "Apache-2.0");
    const legacy = updateScoopManifest({ version: "0.0.8", sha256: digest, manifestPath });
    assert.equal(legacy.license, "Apache-2.0");
    assert.equal(legacy.architecture.arm64, undefined);
    assert.equal(legacy.autoupdate.architecture.arm64, undefined);

    // Older releases can still have a single portable archive.
    const scoopCli = join(root, "release", "windows", "scoop.mjs");
    const checksums010 = join(dir, "SHA256SUMS-0.1.0");
    writeFileSync(checksums010, `${checksums}\n`);
    execFileSync(process.execPath, [scoopCli, "--version", "0.1.0", "--checksums", checksums010, "--manifest", manifestPath]);
    const fromChecksums = JSON.parse(readFileSync(manifestPath, "utf8"));
    assert.equal(fromChecksums.architecture["64bit"].hash, digest);
    assert.equal(fromChecksums.architecture.arm64.hash, armDigest);

    const checksums010MissingArm = join(dir, "SHA256SUMS-0.1.0-no-arm");
    writeFileSync(checksums010MissingArm, `${digest}  Plinth-0.1.0-windows-x64-portable.zip\n`);
    assert.throws(
      () => execFileSync(process.execPath, [scoopCli, "--version", "0.1.0", "--checksums", checksums010MissingArm, "--manifest", manifestPath], { stdio: "pipe" }),
      /missing Plinth-0\.1\.0-windows-arm64-portable\.zip/,
    );

    assert.throws(
      () => execFileSync(process.execPath, [scoopCli, "--version", "0.1.0", "--checksums", checksums010, "--arm64-sha256", armDigest, "--manifest", manifestPath], { stdio: "pipe" }),
      /Do not combine --arm64-sha256 with --checksums/,
    );

    const checksums008 = join(dir, "SHA256SUMS-0.0.8");
    writeFileSync(checksums008, `${digest}  Plinth-0.0.8-windows-x64-portable.zip\n`);
    execFileSync(process.execPath, [scoopCli, "--version", "0.0.8", "--checksums", checksums008, "--manifest", manifestPath]);
    const legacyFromChecksums = JSON.parse(readFileSync(manifestPath, "utf8"));
    assert.equal(legacyFromChecksums.architecture.arm64, undefined);

    const packagePs1 = readFileSync(join(root, "release", "windows", "package.ps1"), "utf8");
    const installerNsi = readFileSync(join(root, "release", "windows", "installer.nsi"), "utf8");
    assert.match(packagePs1, /\/DTARGET=\$Target/);
    assert.match(installerNsi, /-Target "\$\{TARGET\}" -FilePath "%1"/);

    assert.throws(
      () => updateScoopManifest({ version: "0.1.0-beta.1", sha256: digest, manifestPath }),
      /stable X\.Y\.Z/,
    );
    assert.throws(
      () => updateScoopManifest({ version: "0.1.0", sha256: "bad", manifestPath }),
      /64-char lowercase hex/,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("publishing fails closed on misspelled or conflicting dry-run flags", () => {
  for (const args of [["--dryrun"], ["--dry-run", "--draft"]]) {
    const run = spawnSync(process.execPath, [join(root, "release/common/publish.mjs"), ...args],
      { encoding: "utf8", env: {} });
    assert.equal(run.status, 1);
    assert.match(run.stderr, /Unknown option|cannot combine/i);
  }
});

test("sync-website helpers parse wasm-bindgen, extract asset sizes, and update releases.ts", () => {
  const lockVersion = wasmBindgenVersion(readFileSync(join(root, "Cargo.lock"), "utf8"));
  assert.match(lockVersion, /^\d+\.\d+\.\d+$/);
  assert.throws(() => wasmBindgenVersion('[[package]]\nname = "other"\nversion = "1.0.0"\n'), /wasm-bindgen/);

  const assets = [
    { name: "Plinth-0.1.0-macos-arm64.dmg", size: 9500001 },
    { name: "Plinth-0.1.0-macos-x64.dmg", size: 10500002 },
    { name: "Plinth-0.1.0-linux-x64.AppImage", size: 9400003 },
    { name: "Plinth-0.1.0-linux-x64.deb", size: 7000004 },
    { name: "Plinth-0.1.0-linux-x64.rpm", size: 7000005 },
    { name: "plinth-0.1.0-1-x86_64.pkg.tar.zst", size: 8900006 },
    { name: "Plinth-0.1.0-linux-arm64.AppImage", size: 9100003 },
    { name: "Plinth-0.1.0-linux-arm64.deb", size: 6800004 },
    { name: "Plinth-0.1.0-linux-arm64.rpm", size: 6800005 },
    { name: "plinth-0.1.0-1-aarch64.pkg.tar.zst", size: 8600006 },
    { name: "Plinth-0.1.0-windows-x64-setup.exe", size: 6300007 },
    { name: "Plinth-0.1.0-windows-x64.msi", size: 8900008 },
    { name: "Plinth-0.1.0-windows-x64-portable.zip", size: 8400009 },
    { name: "Plinth-0.1.0-windows-arm64-setup.exe", size: 6100007 },
    { name: "Plinth-0.1.0-windows-arm64.msi", size: 8700008 },
    { name: "Plinth-0.1.0-windows-arm64-portable.zip", size: 8200009 },
    { name: "SHA256SUMS", size: 2048 },
  ];
  const stale = [{ ...assets[0], name: assets[0].name.replace("0.1.0", "0.0.11") }, ...assets.slice(1)];
  assert.throws(() => extractAssetSizes(stale, "0.1.0"), /Missing required release asset/);
  assert.throws(() => extractAssetSizes([...assets, assets[0]], "0.1.0"), /Duplicate/);
  const sizes = extractAssetSizes(assets, "0.1.0");
  assert.equal(sizes["macos-arm64"], 9500001);
  assert.equal(sizes["linux-arch"], 8900006);
  assert.equal(sizes["linux-arm64-arch"], 8600006);
  assert.equal(sizes["windows-arm64-zip"], 8200009);
  assert.equal(sizes.sha256, 2048);
  assert.throws(() => extractAssetSizes(assets.slice(0, 16), "0.1.0"), /Missing required release asset/);

  const sampleReleasesTs = [
    'const GITHUB_RAW_BASE = "https://example.invalid";',
    'const FALLBACK_VERSION = "0.0.8";',
    'const FALLBACK_PUBLISHED_AT = "2026-12-12T16:19:39Z";',
    "",
    "const FALLBACK_SIZES: Partial<Record<AssetKey, number>> = {",
    '  "macos-arm64": 1,',
    "  sha256: 2,",
    "};",
    "",
    "export function keepFooter() {}",
  ].join("\n");

  const updated = updateReleasesTs(sampleReleasesTs, {
    version: "0.1.0",
    publishedAt: "2026-12-20T01:02:03Z",
    sizes,
  });
  assert.match(updated, /const FALLBACK_VERSION = "0\.1\.0";/);
  assert.match(updated, /const FALLBACK_PUBLISHED_AT = "2026-12-20T01:02:03Z";/);
  assert.match(updated, /"linux-arm64-appimage": 9100003,/);
  assert.match(updated, /"windows-zip": 8400009,/);
  assert.match(updated, /"windows-arm64-zip": 8200009,/);
  assert.match(updated, /sha256: 2048,/);
  for (const version of ["0.1.1-beta.1", "v0.1.1"]) {
    assert.throws(() => updateReleasesTs(updated, { version, publishedAt: "2026-12-20T01:02:03Z", sizes }), /stable SemVer/);
  }
  assert.throws(() => updateReleasesTs(updated, {
    version: "0.0.11", publishedAt: "2026-12-20T01:02:03Z", sizes,
  }), /downgrade/);
  assert.throws(() => updateReleasesTs(updated, {
    version: "0.1.0", publishedAt: '"; alert(1)', sizes,
  }), /timestamp/);
  assert.match(updated, /export function keepFooter\(\) \{\}/);
  assert.throws(
    () => updateReleasesTs("export const empty = true;", { version: "0.1.0", publishedAt: "2026-12-20T00:00:00Z", sizes }),
    /FALLBACK_VERSION/,
  );
});

test("Windows shell launcher forwards desktop commands and converts absolute WSL paths", { skip: process.platform === "win32" }, (t) => {
  const dir = mkdtempSync(join(tmpdir(), "plinth launcher-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(join(dir, "bin"));
  const launcher = join(dir, "bin", "plinth");
  copyFileSync(join(root, "release/windows/plinth"), launcher);
  writeFileSync(join(dir, "plinth.exe"), '#!/bin/sh\nprintf "%s\\n" "$@"\n', { mode: 0o755 });
  writeFileSync(join(dir, "wslpath"), '#!/bin/sh\n[ "$1" = -w ] || exit 1\nprintf "C:%s\\n" "$2"\n', { mode: 0o755 });
  const args = (...words) => execFileSync("sh", [launcher, ...words], {
    encoding: "utf8", env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, WSL_DISTRO_NAME: "Test" },
  }).trimEnd().split("\n");
  assert.deepEqual(args("open", "/My Notes/a.md"), ["--launcher", "open", "C:/My Notes/a.md"]);
  assert.deepEqual(args("mv", "--dry-run", "old.md", "/My Notes/new.md"),
    ["--launcher", "mv", "--dry-run", "old.md", "C:/My Notes/new.md"]);
  assert.deepEqual(args("workspaces", "My Notes"), ["--launcher", "workspaces", "My Notes"]);
});

test("Plinth keeps an independent MSI family and only detects the shared legacy family", () => {
  const source = readFileSync(join(root, "release/windows/installer.wxs"), "utf8");
  const product = source.match(/<Product\b[^>]*\bUpgradeCode="([^"]+)"/)?.[1];
  assert.equal(product, "613AD7CC-CBDD-5750-8C4F-4BEA3E98D506");

  const upgrades = [...source.matchAll(/<Upgrade\s+Id="([^"]+)">([\s\S]*?)<\/Upgrade>/g)];
  assert.equal(upgrades.length, 1);
  const [, family, rules] = upgrades[0];
  assert.equal(family, "00FDC6A5-D527-59AE-B4A5-E051B25222F3");
  const rows = rules.match(/<UpgradeVersion\b[^>]*>/g);
  assert.equal(rows.length, 1);
  assert.match(rows[0], /\bOnlyDetect="yes"/);
  assert.match(rows[0], /\bMigrateFeatures="no"/);
  assert.doesNotMatch(rows[0], /\bProperty="WIX_UPGRADE_DETECTED"/);
  assert.doesNotMatch(
    source,
    /<Package\b[^>]*\bPlatform="x64"/,
    "installer.wxs must not hardcode Platform=x64 so candle -arch controls x64 vs arm64",
  );
});

test("optional MSI context menus resolve commands and icons without cross-feature file references", () => {
  const source = readFileSync(join(root, "release/windows/installer.wxs"), "utf8");
  const components = new Map(Array.from(source.matchAll(/<Component Id="([^"]+)"[^>]*>([\s\S]*?)<\/Component>/g),
    ([, id, body]) => [id, body]));
  for (const [id, argument, count] of [["FileMenu", "%1", 1], ["FolderMenu", "%V", 2]]) {
    const menu = components.get(id);
    assert.ok(menu, id);
    assert.doesNotMatch(menu, /\[[#$!]/, id + " cannot reference a file or component from Main (ICE69)");
    const values = Array.from(menu.matchAll(/\bValue="([^"]+)"/g), match => match[1]);
    for (const value of ["[INSTALLFOLDER]plinth.exe,0", `&quot;[INSTALLFOLDER]plinth.exe&quot; &quot;${argument}&quot;`]) {
      assert.equal(values.filter(item => item === value).length, count, id + " " + value);
    }
  }
});

test("Linux glibc baseline is pinned to 2.28 for x86_64 and aarch64", () => {
  const env = readFileSync(join(root, "release/linux/baseline.env"), "utf8");
  assert.match(env, /^GLIBC_FLOOR=2\.28$/m);
  assert.match(env, /^BASELINE_IMAGE_x86_64=quay\.io\/pypa\/manylinux_2_28_x86_64@sha256:[0-9a-f]{64}$/m);
  assert.match(env, /^BASELINE_IMAGE_aarch64=quay\.io\/pypa\/manylinux_2_28_aarch64@sha256:[0-9a-f]{64}$/m);

  const pkgbuild = readFileSync(join(root, "release/linux/arch/PKGBUILD"), "utf8");
  assert.match(pkgbuild, /^arch=\('x86_64' 'aarch64'\)$/m);
  assert.match(pkgbuild, /glibc>=2\.28/);

  const spec = readFileSync(join(root, "release/linux/rpm/plinth.spec"), "utf8");
  assert.match(spec, /^ExclusiveArch:\s+x86_64 aarch64$/m);

  const debScript = readFileSync(join(root, "release/linux/package.sh"), "utf8");
  assert.match(debScript, /libc6 \(>= \$GLIBC_FLOOR\)/);

  const linuxWorkflow = readFileSync(join(root, ".github/workflows/release-linux.yml"), "utf8");
  assert.match(linuxWorkflow, /cache-key:\s*\$\{\{\s*env\.TARGET\s*\}\}-\$\{\{\s*hashFiles\('release\/linux\/baseline\.env'\)\s*\}\}/);
});

test("Linux deb and rpm packaging avoid bash tilde expansion in prerelease versions", () => {
  for (const relPath of ["release/linux/package.sh", "release/linux/rpm/package.sh"]) {
    const script = readFileSync(join(root, relPath), "utf8");
    assert.doesNotMatch(
      script,
      /\$\{[^}]*\/\/-\/~}/,
      `${relPath} must not use \${var//-/~} because Bash 4+/5+ expands ~ to $HOME`,
    );
    assert.match(
      script,
      /tr '-' '~'/,
      `${relPath} must normalize SemVer prerelease hyphens to ~ with tr`,
    );
  }
});

test("release drafts are bound to the source commit, never an archive placeholder", () => {
  const sha = "a".repeat(40);
  for (const version of ["0.1.0-beta.8", "0.1.0"]) {
    const inputs = { tag: `v${version}`, version, body: "notes" };
    const draft = buildReleasePayload({ ...inputs, sha });
    assert.equal(draft.target_commitish, sha);
    assert.equal(draft.prerelease, isPrerelease(version));
    assert.equal(draft.draft, true);
    assert.throws(() => buildReleasePayload({ ...inputs, sha: "release-stub" }), /commit/);
  }
});

test("draft creation and resume require GitHub to return the correct tag and source", () => {
  const sha = "a".repeat(40);
  const repository = "DEEIX-AI/plinth";
  const tag = "v0.1.0";
  const body = `GPL-3.0-or-later · [Source](https://github.com/${repository}/archive/${sha}.tar.gz)`;
  const options = { sha, repository, tag, version: "0.1.0", body };
  const draft = { id: 42, tag_name: tag, draft: true, body, target_commitish: sha };
  for (const release of [undefined, { ...draft, target_commitish: "release-stub" }]) {
    const gh = (args, input) => {
      assert.equal(args[2], release ? "PATCH" : "POST");
      assert.equal(JSON.parse(input).target_commitish, sha);
      assert.equal(JSON.parse(input).body, body);
      return JSON.stringify(draft);
    };
    assert.deepEqual(prepareDraft({ ...options, gh, release }), draft);
    for (const bad of [{ body: "" }, { target_commitish: "b".repeat(40) }, { draft: false }, { tag_name: "v0.0.8" }]) {
      assert.throws(() => prepareDraft({ ...options, release, gh: () => JSON.stringify({ ...draft, ...bad }) }), /draft|source/);
    }
  }
  const gh = () => assert.fail("must not edit a published release");
  assert.throws(() => prepareDraft({ ...options, gh, release: { ...draft, body: "", draft: false } }), /expected a draft/);
});

test("publishing a reused draft explicitly sets the channel and checks GitHub's response", () => {
  const stable = { tag_name: "v0.0.8", prerelease: false, draft: false };
  const beta = { tag_name: "v0.1.0-beta.6", prerelease: true, draft: false };
  const publish = (returned, latest = stable, version = "0.1.0-beta.6") => {
    const gh = (args, input) => {
      if (args[1] === "--method") {
        assert.deepEqual(args, ["api", "--method", "PATCH", "repos/owner/repo/releases/123", "--input", "-"]);
        const expectedBeta = version !== "0.1.0";
        assert.deepEqual(JSON.parse(input), { draft: false, prerelease: expectedBeta, make_latest: String(!expectedBeta) });
        return JSON.stringify(returned);
      }
      assert.deepEqual(args, ["api", "repos/owner/repo/releases/latest"]);
      return JSON.stringify(latest);
    };
    return publishDraft({ gh, repository: "owner/repo", id: 123, version, publishedReleases: [stable] });
  };
  assert.deepEqual(publish(beta), beta);
  assert.throws(() => publish({ ...beta, prerelease: false }), /Unexpected release state/);
  assert.throws(() => publish({ ...beta, draft: true }), /Unexpected release state/);
  assert.throws(() => publish({ ...beta, tag_name: "v0.1.0-beta.5" }), /Unexpected release state/);
  assert.throws(() => publish(beta, beta), /stable channel/);
  const final = { ...stable, tag_name: "v0.1.0" };
  assert.deepEqual(publish(final, final, "0.1.0"), final);
  assert.throws(() => publish(final, stable, "0.1.0"), /stable channel/);
});

test("archived keys are read-only and cannot select a signer or writable channel", () => {
  for (const version of ["0.0.11", "0.1.0-beta.2", "0.1.0-beta.3", "0.1.0-beta.4", "0.1.0-beta.7"]) {
    assert.equal(shouldSyncBetaChannel(version, []), false);
    for (const key of Object.values(pinnedKeys)) assert.throws(() => checkSigner(version, key), /read-only/);
    assert.throws(() => syncBetaChannel({ version }), /read-only/);
  }
  for (const [file, rejected] of [["0.1.0-beta.3", pinnedKeys.current], ["0.1.0-beta.4", pinnedKeys.legacy]]) {
    const feed = readFileSync(new URL(`./appcasts/${file}.xml`, import.meta.url));
    assert.equal(verifyFeed(feed, verificationKey(rejected)), false);
  }
});

test("publication rejects unsigned bytes, wrong keys, substituted feeds and damaged installers", (t) => {
  const directory = mkdtempSync(join(tmpdir(), "plinth-update-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const { privateKey, publicKey: key } = generateKeyPairSync("ed25519");
  const version = "0.2.0-beta.1";
  for (const platform of releasePlatforms) {
    const specs = releaseAssets(platform, version);
    const packages = specs.filter(spec => spec.update);
    for (const spec of packages) {
      mkdirSync(join(directory, spec.directory), { recursive: true });
      writeFileSync(join(directory, spec.directory, spec.name), spec.name);
      copyFileSync(join(directory, spec.directory, spec.name), join(directory, spec.name));
    }
    const feed = signedAppcast({ platform, version, bundle: directory, key: privateKey });
    const expectedArch = { "macos-arm64": "arm64", "linux-arm64": "aarch64", "windows-arm64": "aarch64" }[platform] ?? "x86_64";
    assert.match(feed, new RegExp(`arch="${expectedArch}"`), `${platform} appcast must declare arch=${expectedArch}`);
    const path = join(directory, specs.find(spec => spec.feed).name);
    const verify = () => verifyStagedUpdates({ platform, version, key, directory });
    writeFileSync(path, feed);
    verify();
    assert.throws(() => verifyStagedUpdates({ platform, version, directory, key: verificationKey(pinnedKeys.current) }), /signature/);
    for (const altered of [feed + "unsigned", feed.replace("<!-- sparkle-", "extra<!-- sparkle-")]) {
      writeFileSync(path, altered);
      assert.throws(verify, /signature/);
    }
    const xml = feed.split("<!-- sparkle-signatures:")[0];
    for (const spec of packages) {
      assert.ok(xml.includes(`url="https://github.com/DEEIX-AI/plinth/releases/download/v${version}/${spec.name}"`));
    }
    writeFileSync(path, signFeed(xml.replace("github.com", "example.org"), privateKey));
    assert.throws(verify, /contents/);
    writeFileSync(path, feed);
    for (const { name } of packages) {
      writeFileSync(join(directory, name), "damaged");
      assert.throws(verify, /payload/);
      writeFileSync(join(directory, name), name);
    }
  }
});

test("repository license is ASCII GPLv3 and NOTICE preserves third-party texts", () => {
  const license = readFileSync(join(root, "LICENSE"), "utf8");
  assert.equal(/[^\x09\x0a\x0d\x20-\x7e]/.test(license), false, "LICENSE must stay pure ASCII for WiX RTF");
  assert.match(license, /GNU GENERAL PUBLIC LICENSE\s+Version 3, 29 June 2007/);
  assert.match(license, /END OF TERMS AND CONDITIONS/);
  assert.doesNotMatch(license, /This product is licensed under the Apache License|TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION/);

  const notice = readFileSync(join(root, "NOTICE"), "utf8");
  assert.match(notice, /GPL-3.0-or-later/);
  assert.match(notice, /d39271e3341c4b79a7cb2645ad6fc85c3ada9bcb/);
  for (const file of ["Cargo.toml", "release/linux/arch/PKGBUILD", "release/linux/rpm/plinth.spec"]) {
    assert.match(readFileSync(join(root, file), "utf8"), /GPL-3.0-or-later/, file);
  }
  assert.match(notice, /cpui-icons/);
  assert.match(notice, /Chenyme and DEEIX AI/);
  assert.match(notice, /MIT License/);
  assert.match(notice, /Apache License\s+Version 2\.0, January 2004/);
});

test("all platform release workflows and packagers bundle plinth-pty helper", () => {
  const xtaskMain = readFileSync(join(root, "xtask/src/main.rs"), "utf8");
  const xtaskDmg = readFileSync(join(root, "xtask/src/dmg.rs"), "utf8");
  assert.match(xtaskMain, /release\/build\.sh/);
  assert.match(xtaskMain, /"-p",\s*"plinth",\s*"-p",\s*"plinth-pty"/);
  assert.match(xtaskDmg, /MacOS\/plinth-pty/);
  assert.match(xtaskDmg, /\.arg\(&helper\)/);

  const macosWorkflow = readFileSync(join(root, ".github/workflows/release-macos.yml"), "utf8");
  const macosVerify = readFileSync(join(root, "release/macos/verify.sh"), "utf8");
  assert.match(macosWorkflow, /bash release\/build\.sh --target "\$TARGET" -p plinth -p plinth-pty/);
  assert.match(macosVerify, /Contents\/MacOS\/plinth-pty/);

  const linuxWorkflow = readFileSync(join(root, ".github/workflows/release-linux.yml"), "utf8");
  const linuxPackage = readFileSync(join(root, "release/linux/package.sh"), "utf8");
  const archPkgbuild = readFileSync(join(root, "release/linux/arch/PKGBUILD"), "utf8");
  const archPackage = readFileSync(join(root, "release/linux/arch/package.sh"), "utf8");
  const rpmPackage = readFileSync(join(root, "release/linux/rpm/package.sh"), "utf8");
  const rpmSpec = readFileSync(join(root, "release/linux/rpm/plinth.spec"), "utf8");
  assert.match(linuxWorkflow, /baseline\.sh bash release\/build\.sh --target "\$TARGET" -p plinth -p plinth-pty/);
  assert.match(linuxWorkflow, /verify-baseline\.sh "target\/\$TARGET\/release\/plinth" "target\/\$TARGET\/release\/plinth-pty"/);
  assert.match(linuxWorkflow, /grep -q \.\/usr\/bin\/plinth-pty/);
  assert.match(linuxPackage, /\$release\/plinth-pty/);
  assert.match(linuxPackage, /--executable "\$appdir\/usr\/bin\/plinth-pty"/);
  assert.match(archPkgbuild, /\/usr\/bin\/plinth-pty/);
  assert.match(archPackage, /test -x \/usr\/bin\/plinth-pty/);
  assert.match(rpmPackage, /test -x \/usr\/bin\/plinth-pty/);
  assert.match(rpmSpec, /%\{_bindir\}\/plinth-pty/);

  const windowsWorkflow = readFileSync(join(root, ".github/workflows/release-windows.yml"), "utf8");
  const windowsConpty = readFileSync(join(root, "release/windows/conpty.ps1"), "utf8");
  const windowsPackage = readFileSync(join(root, "release/windows/package.ps1"), "utf8");
  const windowsSign = readFileSync(join(root, "release/windows/sign.ps1"), "utf8");
  const windowsNsi = readFileSync(join(root, "release/windows/installer.nsi"), "utf8");
  const windowsWxs = readFileSync(join(root, "release/windows/installer.wxs"), "utf8");
  const windowsVerify = readFileSync(join(root, "release/windows/verify.ps1"), "utf8");
  assert.match(windowsWorkflow, /bash release\/build\.sh --target "\$TARGET" -p plinth -p plinth-pty/);
  assert.match(windowsWorkflow, /conpty\.ps1 -Destination "target\/\$env:TARGET\/release" -Target \$env:TARGET/);
  assert.match(windowsConpty, /win-x64\/native\/conpty\.dll/);
  assert.match(windowsConpty, /win-arm64\/native\/conpty\.dll/);
  for (const script of [windowsPackage, windowsNsi, windowsWxs, windowsVerify]) {
    assert.match(script, /plinth-pty\.exe/);
    assert.match(script, /conpty\.dll/);
    assert.match(script, /OpenConsole\.exe/);
  }
  assert.match(windowsSign, /plinth-pty\.exe/);
});

test("Windows installer verification passes and checks PLINTH_UPDATE_SHA256", () => {
  const updateScript = readFileSync(
    join(root, "crates/plinth-app/src/updates/installer/update.ps1"),
    "utf8",
  );
  const windowsVerify = readFileSync(join(root, "release/windows/verify.ps1"), "utf8");
  assert.match(updateScript, /PLINTH_UPDATE_SHA256/);
  assert.match(windowsVerify, /\$env:PLINTH_UPDATE_SHA256\s*=\s*\(Get-FileHash/);
  assert.match(windowsVerify, /\$env:PLINTH_UPDATE_SHA256\s*=\s*'0'\s*\*\s*64/);
});

test("the native build gate checks the installed key, signed-feed flags and next check addresses", () => {
  const version = "0.1.0";
  const executable = Buffer.from(`${updateChannels(version)}\0${pinnedKeys.unified}`);
  verifyBuild({ version, bytes: executable });
  for (const old of ["0.0.11", "0.1.0-beta.7"]) {
    const swapped = Buffer.from(`${updateChannels(old)}\0${pinnedKeys.unified}`);
    assert.throws(() => verifyBuild({ version, bytes: swapped }), /configuration/);
    if (old.includes("beta")) {
      assert.throws(() => verifyBuild({ version, bytes: Buffer.concat([executable, swapped]) }), /configuration/);
    }
  }
  for (const arch of ["arm64", "x86_64"]) {
    const file = `appcast-macos-${arch}.xml`;
    const stable = `${STABLE_CHANNEL_BASE}/unified-${file}`;
    const beta = `${betaBase(version)}/${file}`;
    const plist = {
      CFBundleIdentifier: "io.github.loosand.plinth", CFBundleShortVersionString: version, CFBundleVersion: version,
      SUPublicEDKey: pinnedKeys.unified, SURequireSignedFeed: true, SUVerifyUpdateBeforeExtraction: true,
      SUFeedURL: stable, PlinthUpdateFeeds: [stable],
      PlinthUpdateBetaFeeds: [beta],
    };
    const verify = overrides => verifyBuild({ version, arch, bytes: Buffer.from(JSON.stringify({ ...plist, ...overrides })) });
    verify({});
    for (const override of [
      { SUPublicEDKey: pinnedKeys.legacy }, { SURequireSignedFeed: false }, { SUVerifyUpdateBeforeExtraction: false },
      { SUFeedURL: beta }, { PlinthUpdateFeeds: [beta] }, { PlinthUpdateBetaFeeds: [stable] },
      { CFBundleVersion: "0.0.11" }, { CFBundleIdentifier: "other" },
    ]) assert.throws(() => verify(override), /Unexpected/);
  }
});

test("the public tag must identify the exact source even for a resumed release", () => {
  const sha = "f".repeat(40);
  const options = { repository: "DEEIX-AI/plinth", sha, tag: "v0.1.0" };
  const gh = args => {
    assert.deepEqual(args, ["api", "repos/DEEIX-AI/plinth/commits/refs%2Ftags%2Fv0.1.0"]);
    return JSON.stringify({ sha });
  };
  verifySourceTag({ gh, ...options });
  assert.throws(() => verifySourceTag({ gh, ...options, sha: "e".repeat(40) }), /does not match/);
  assert.throws(() => verifySourceTag({ gh, ...options, repository: "fork/plinth" }), /public source/);
});

test("a release never includes an executable with an extra historical A key", () => {
  const bytes = Buffer.from([updateChannels("0.1.0"), pinnedKeys.unified, pinnedKeys.legacy].join("\0"));
  assert.throws(() => verifyBuild({ version: "0.1.0", bytes }), /configuration/);
});

test("desktop releases keep direct GitHub fallback within each signed channel", () => {
  for (const version of ["0.1.7", "0.1.7-beta.1"]) {
    const stable = "stable=https://dl.plinthwrite.com/stable stable-github=https://github.com/DEEIX-AI/plinth/releases/latest/download/unified-{feed}";
    const beta = "beta=https://dl.plinthwrite.com/beta beta-github=https://raw.githubusercontent.com/DEEIX-AI/plinth/update-channels-c/beta";
    const prerelease = version.includes("-");
    const channels = prerelease ? `${beta} ${stable}` : `${stable} ${beta}`;
    assert.equal(updateChannels(version), channels);
    verifyBuild({ version, bytes: Buffer.from(`${channels}\0${pinnedKeys.unified}`) });
    const file = "appcast-macos-arm64.xml";
    const plist = {
      CFBundleIdentifier: "io.github.loosand.plinth", CFBundleShortVersionString: version, CFBundleVersion: version,
      SUPublicEDKey: pinnedKeys.unified, SURequireSignedFeed: true, SUVerifyUpdateBeforeExtraction: true,
      SUFeedURL: `${channelBase(version)}/${file}`,
      PlinthUpdateFeeds: [`https://dl.plinthwrite.com/stable/${file}`, `${STABLE_CHANNEL_BASE}/unified-${file}`],
      PlinthUpdateBetaFeeds: [`https://dl.plinthwrite.com/beta/${file}`, `${betaBase(version)}/${file}`],
    };
    verifyBuild({ version, arch: "arm64", bytes: JSON.stringify(plist) });
  }
});
