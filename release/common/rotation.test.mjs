import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

import { checkUpdateCompatibility, pinnedKeys, updateTracks } from "./update-compat.mjs";
import { BETA_CHANNEL_BASE, STABLE_CHANNEL_BASE, releaseAssetUrl, updateChannels } from "./config.mjs";
import { frozenFile, releaseAssets, releasePlatforms } from "./collect-assets.mjs";
import { betaBranchHead, releaseNotes } from "./publish.mjs";
import { verificationKey, verifyFeed } from "./update-signing.mjs";

test("RC and future builds require only the independently backed-up signer", () => {
  for (const version of ["0.1.0-rc.1", "0.1.0", "0.1.1", "0.2.0-beta.1"]) {
    assert.deepEqual(updateTracks(version), ["unified"]);
    assert.deepEqual(checkUpdateCompatibility(version, { unified: pinnedKeys.unified }), ["unified"]);
    for (const wrong of [undefined, pinnedKeys.legacy, pinnedKeys.current]) {
      assert.throws(() => checkUpdateCompatibility(version, { unified: wrong }), /incompatible/);
    }
    const channels = updateChannels(version);
    assert.ok(channels.includes("/unified-{feed}"));
    assert.ok(channels.includes("/update-channels-c/beta"));
    assert.doesNotMatch(channels, /stable-legacy|current-|\/update-channels\//);
  }
  const digest = createHash("sha256").update(Buffer.from(pinnedKeys.unified, "base64")).digest("hex");
  assert.equal(digest.slice(0, 16), "4ba253fc32ff358d");
});

test("the new public key never authenticates either historical group", () => {
  for (const [version, track] of [["0.0.11", "legacy"], ["0.1.0-beta.3", "legacy"], ["0.1.0-beta.7", "current"]]) {
    const feed = readFileSync(new URL(`./fixtures/appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys[track])));
    assert.ok(!verifyFeed(feed, verificationKey(pinnedKeys.unified)));
  }
});

test("the six frozen A feeds keep the right platform, installer type and a consistent transition", () => {
  const targets = new Set();
  for (const platform of releasePlatforms) {
    const name = releaseAssets(platform, "0.0.11").find(asset => asset.feed).name;
    const feed = readFileSync(frozenFile(name));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys.legacy)));
    const xml = feed.toString();
    const versions = new Set([...xml.matchAll(/<sparkle:version>([^<]+)<\/sparkle:version>/g)].map(m => m[1]));
    assert.equal(versions.size, 1);
    const [version] = versions;
    if (platform.startsWith("macos")) assert.equal(version, "0.0.11");
    else targets.add(version);
    const expected = releaseAssets(platform, version).filter(asset => asset.update).map(asset => releaseAssetUrl(version, asset.name));
    assert.deepEqual([...xml.matchAll(/<enclosure url="([^"]+)"/g)].map(m => m[1]), expected);
  }
  assert.equal(targets.size, 1);
  assert.ok(targets.has("0.0.11") || targets.has("0.1.0"));
});

test("overlapping ref prefixes never mix B and C and beta.1 cannot select a signer", () => {
  const historical = { ref: "refs/heads/update-channels", object: { sha: "a".repeat(40) } };
  const unified = { ref: "refs/heads/update-channels-c", object: { sha: "c".repeat(40) } };
  const gh = () => JSON.stringify([unified, historical]);
  assert.equal(betaBranchHead({ gh, version: "0.1.0-beta.7" }), historical.object.sha);
  assert.equal(betaBranchHead({ gh, version: "0.1.0" }), unified.object.sha);
  assert.equal(betaBranchHead({ gh: () => JSON.stringify([historical]), version: "0.1.0" }), null);
  assert.throws(() => updateTracks("0.1.0-beta.1"), /Unverified/);
});

test("RC notes explain the one-time install and the inactive feeds", () => {
  const version = "0.1.0-rc.1";
  const changelog = "## " + version + " · 2026-12-20\n\n### ✨ Feature\n\n- Example.\n";
  const notes = releaseNotes(version, { changelog });
  assert.match(notes, /manual download/);
  assert.match(notes, /0\.0\.1[–-]0\.0\.5.*manual/i);
  assert.match(notes, /0\.0\.1[–-]0\.0\.5.*手动/);
  assert.match(notes, /覆盖安装一次/);
  assert.match(notes, /通道不可用/);
});

test("the same A verifier does not imply the same reachable Stable URL", () => {
  for (let patch = 1; patch <= 11; patch++) {
    const version = `0.0.${patch}`;
    const feed = readFileSync(new URL(`./fixtures/appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys.legacy)));
    const repository = patch <= 5 ? "Loosand" : "DEEIX-AI";
    assert.ok(feed.includes(`https://github.com/${repository}/plinth/releases/download/v${version}/`));
    const channels = updateChannels(version).split(" ");
    assert.equal(channels[0], `stable=https://github.com/${repository}/plinth/releases/latest/download`);
    assert.equal(channels.includes(`stable=${STABLE_CHANNEL_BASE}`), patch >= 6);
    assert.equal(channels.length, patch === 8 ? 2 : 1);
  }
});

test("B readers must use Beta for the bridge and A readers must use Stable", () => {
  for (let patch = 2; patch <= 7; patch++) {
    const version = `0.1.0-beta.${patch}`;
    const beta = patch === 2 ? STABLE_CHANNEL_BASE.replace("latest/download", "download/beta") : BETA_CHANNEL_BASE;
    assert.equal(updateChannels(version), `beta=${beta} stable=${STABLE_CHANNEL_BASE}`);
    assert.deepEqual(updateTracks(version), [patch <= 3 ? "legacy" : "current"]);
  }
});
