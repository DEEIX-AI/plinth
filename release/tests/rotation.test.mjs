import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

import { signingGroup, pinnedKeys, BETA_CHANNEL_BASE, STABLE_CHANNEL_BASE, releaseAssetUrl, updateChannels } from "../common/config.mjs";
import { frozenFile, releaseAssets, releasePlatforms } from "../common/collect-assets.mjs";
import { betaBranchHead, releaseNotes } from "../common/publish.mjs";
import { checkSigner, verificationKey, verifyFeed } from "../common/sign-updates.mjs";

test("new builds use only the stable address and the current production signer", () => {
  for (const version of ["0.1.0-rc.1", "0.2.0-beta.1"]) {
    assert.equal(signingGroup(version), "unified");
    assert.throws(() => checkSigner(version, pinnedKeys.unified), /Only stable/);
  }
  for (const version of ["0.1.0", "0.1.1"]) {
    assert.equal(signingGroup(version), "unified");
    checkSigner(version, pinnedKeys.unified);
    for (const wrong of [undefined, pinnedKeys.legacy, pinnedKeys.current]) {
      assert.throws(() => checkSigner(version, wrong), /incompatible/);
    }
    const channels = updateChannels(version);
    assert.ok(channels.includes("/unified-{feed}"));
    assert.equal(channels, `stable=${STABLE_CHANNEL_BASE}/unified-{feed}`);
    assert.doesNotMatch(channels, /stable-legacy|current-|\/update-channels\//);
  }
  const digest = createHash("sha256").update(Buffer.from(pinnedKeys.unified, "base64")).digest("hex");
  assert.equal(digest.slice(0, 16), "4ba253fc32ff358d");
});

test("the new public key never authenticates either historical group", () => {
  for (const [version, track] of [["0.0.11", "legacy"], ["0.1.0-beta.3", "legacy"], ["0.1.0-beta.7", "current"]]) {
    const feed = readFileSync(new URL(`./appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys[track])));
    assert.ok(!verifyFeed(feed, verificationKey(pinnedKeys.unified)));
  }
});

test("the six frozen A feeds keep the right platform, installer type and the original 0.0.11 target", () => {
  for (const platform of releasePlatforms) {
    const name = releaseAssets(platform, "0.0.11").find(asset => asset.feed).name;
    const feed = readFileSync(frozenFile(name));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys.legacy)));
    const xml = feed.toString();
    const versions = new Set([...xml.matchAll(/<sparkle:version>([^<]+)<\/sparkle:version>/g)].map(m => m[1]));
    assert.equal(versions.size, 1);
    const [version] = versions;
    assert.equal(version, "0.0.11");
    const expected = releaseAssets(platform, version).filter(asset => asset.update).map(asset => releaseAssetUrl(version, asset.name));
    assert.deepEqual([...xml.matchAll(/<enclosure url="([^"]+)"/g)].map(m => m[1]), expected);
  }
});

test("overlapping ref prefixes never mix B and C and beta.1 cannot select a signer", () => {
  const historical = { ref: "refs/heads/update-channels", object: { sha: "a".repeat(40) } };
  const unified = { ref: "refs/heads/update-channels-c", object: { sha: "c".repeat(40) } };
  const gh = () => JSON.stringify([unified, historical]);
  assert.equal(betaBranchHead({ gh, version: "0.1.0-beta.7" }), historical.object.sha);
  assert.equal(betaBranchHead({ gh, version: "0.1.0" }), unified.object.sha);
  assert.equal(betaBranchHead({ gh: () => JSON.stringify([historical]), version: "0.1.0" }), null);
  assert.throws(() => signingGroup("0.1.0-beta.1"), /Unverified/);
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
    const feed = readFileSync(new URL(`./appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys.legacy)));
    assert.ok(feed.includes(`<sparkle:version>${version}</sparkle:version>`));
    const repository = patch <= 5 ? "Loosand" : "DEEIX-AI";
    assert.ok(feed.includes(`https://github.com/${repository}/plinth/releases/download/v${version}/`));
    const channels = updateChannels(version).split(" ");
    assert.equal(channels[0], `stable=https://github.com/${repository}/plinth/releases/latest/download`);
    assert.equal(channels.includes(`stable=${STABLE_CHANNEL_BASE}`), patch >= 6);
    assert.equal(channels.length, patch === 8 ? 2 : 1);
  }
});

test("archived Beta fixtures retain the original key and address", () => {
  for (let patch = 2; patch <= 7; patch++) {
    const version = `0.1.0-beta.${patch}`;
    const beta = patch === 2 ? STABLE_CHANNEL_BASE.replace("latest/download", "download/beta") : BETA_CHANNEL_BASE;
    assert.equal(updateChannels(version), `beta=${beta} stable=${STABLE_CHANNEL_BASE}`);
    const group = patch <= 3 ? "legacy" : "current";
    assert.equal(signingGroup(version), group);
    const feed = readFileSync(new URL(`./appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys[group])));
    assert.ok(feed.includes(`<sparkle:version>${version}</sparkle:version>`));
  }
});
