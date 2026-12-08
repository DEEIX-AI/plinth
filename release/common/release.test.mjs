import assert from "node:assert/strict";
import { readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { checkRelease } from "./check-release.mjs";
import { channelBase, channelOf, msiVersion } from "./config.mjs";
import { mainCIRun, mainReleaseTag } from "./main-release.mjs";
import { shouldMarkLatest, shouldSyncBetaChannel } from "./publish.mjs";
import { compareSemver, isPrerelease, parseSemver, root } from "./version.mjs";
import { parsePortableChecksum, updateScoopManifest, validateScoopManifest } from "../windows/scoop.mjs";

test("main publication requires the approved version, commit and dispatch context", () => {
  const sha = "a".repeat(40);
  const candidate = {
    ref: "refs/heads/main", event: "workflow_dispatch", sha,
    version: "0.0.6", expectedVersion: "0.0.6", expectedSha: sha, existingTag: "",
  };
  assert.equal(mainReleaseTag(candidate), "v0.0.6");
  assert.equal(mainReleaseTag({ ...candidate, expectedVersion: "", expectedSha: "" }), "");
  for (const mismatch of [
    { ref: "refs/heads/dev" }, { ref: "refs/tags/v0.0.6" }, { event: "push" },
    { existingTag: "v0.0.5" }, { expectedSha: "" }, { expectedSha: "b".repeat(40) },
    { expectedVersion: "" }, { expectedVersion: "0.0.7" },
  ]) {
    assert.throws(() => mainReleaseTag({ ...candidate, ...mismatch }), JSON.stringify(mismatch));
  }
});

test("main release selects the latest trusted CI run for the exact source commit", () => {
  const sha = "a".repeat(40);
  const success = { head_branch: "main", head_sha: sha, event: "push", status: "completed", conclusion: "success" };
  const unrelated = [
    { ...success, head_branch: "dev" },
    { ...success, head_sha: "b".repeat(40) },
    { ...success, event: "pull_request" },
  ];
  const failed = { ...success, conclusion: "failure" };
  const pending = { ...success, event: "workflow_dispatch", status: "in_progress", conclusion: null };
  assert.equal(mainCIRun(unrelated, sha), undefined);
  assert.equal(mainCIRun([...unrelated, pending, success], sha), pending);
  assert.equal(mainCIRun([...unrelated, failed, success], sha), failed);
  assert.equal(mainCIRun([...unrelated, success], sha), success);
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
    "https://github.com/DEEIX-AI/plinth/releases/download/beta",
  );
  assert.equal(msiVersion("0.1.0"), "0.1.0");
  assert.equal(msiVersion("0.1.0-beta.3"), "0.1.0.3");
});

test("checkRelease validates version, prerelease format, and changelogs", () => {
  const dir = mkdtempSync(join(tmpdir(), "plinth-release-check-"));
  try {
    writeFileSync(join(dir, "VERSION"), "0.1.0-beta.1\n");
    writeFileSync(join(dir, "CHANGELOG.md"), "## 0.1.0-beta.1 · 2026-12-05\n\n- Beta 1.\n");
    writeFileSync(join(dir, "CHANGELOG.zh-CN.md"), "## 0.1.0-beta.1 · 2026-12-05\n\n- 测试版 1。\n");

    const ok = checkRelease({ directory: dir });
    assert.equal(ok.version, "0.1.0-beta.1");
    assert.equal(ok.channel, "beta");
    assert.equal(ok.msiVersion, "0.1.0.1");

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
      /CHANGELOG\.md is missing heading/,
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("shouldMarkLatest and shouldSyncBetaChannel handle beta, graduation, and hotfixes", () => {
  const rel = (tag_name, prerelease = tag_name.includes("-"), draft = false) => ({
    tag_name,
    prerelease,
    draft,
  });

  // 1. First beta (0.1.0-beta.1) after 0.0.2 -> makeLatest=false, syncBeta=true
  assert.equal(shouldMarkLatest("0.1.0-beta.1", [rel("v0.0.2")]), false);
  assert.equal(shouldSyncBetaChannel("0.1.0-beta.1", [rel("v0.0.2")]), true);

  // 2. Stable 0.1.0 graduating 0.1.0-beta.2 when beta channel exists -> makeLatest=true, syncBeta=true
  const withBeta = [rel("v0.0.2"), rel("v0.1.0-beta.2"), rel("beta", true)];
  assert.equal(shouldMarkLatest("0.1.0", withBeta), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", withBeta), true);

  // 3. Stable 0.1.0 when no beta release exists yet -> makeLatest=true, syncBeta=false
  assert.equal(shouldMarkLatest("0.1.0", [rel("v0.0.2")]), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", [rel("v0.0.2")]), false);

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
});

test("parsePortableChecksum and updateScoopManifest validate and update version and digest", () => {
  const digest = "a".repeat(64);
  const checksums = [
    `${"b".repeat(64)}  Plinth-0.1.0-windows-x64.msi`,
    `${digest}  Plinth-0.1.0-windows-x64-portable.zip`,
  ].join("\n");
  assert.equal(parsePortableChecksum(checksums, "0.1.0"), digest);
  assert.throws(() => parsePortableChecksum(checksums, "0.2.0"), /missing Plinth-0\.2\.0-windows-x64-portable\.zip/);
  assert.throws(() => parsePortableChecksum("not-a-hash  file.zip", "0.1.0"), /Invalid SHA256SUMS line/);

  const dir = mkdtempSync(join(tmpdir(), "plinth-scoop-manifest-"));
  try {
    const manifestPath = join(dir, "plinth.json");
    writeFileSync(manifestPath, readFileSync(join(root, "bucket", "plinth.json"), "utf8"));
    const updated = updateScoopManifest({ version: "0.1.0", sha256: digest, manifestPath });
    assert.equal(updated.version, "0.1.0");
    assert.equal(
      updated.architecture["64bit"].url,
      "https://github.com/DEEIX-AI/plinth/releases/download/v0.1.0/Plinth-0.1.0-windows-x64-portable.zip",
    );
    assert.equal(updated.architecture["64bit"].hash, digest);
    validateScoopManifest(JSON.parse(readFileSync(manifestPath, "utf8")));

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
