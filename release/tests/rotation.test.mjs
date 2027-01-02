import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";

import { signingGroup, pinnedKeys, FROZEN_BETA_BASE, STABLE_CHANNEL_BASE, releaseAssetUrl, updateChannels } from "../common/config.mjs";
import { frozenFile } from "../common/update-history.mjs";
import { releaseAssets, releasePlatforms } from "../common/collect-assets.mjs";
import { betaBranchHead, releaseNotes } from "../common/publish.mjs";
import { checkSigner, verificationKey, verifyFeed } from "../common/sign-updates.mjs";

test("RC and future builds require only the independently backed-up signer", () => {
  for (const version of ["0.1.0-rc.1", "0.1.0", "0.1.1", "0.2.0-beta.1"]) {
    assert.equal(signingGroup(version), "unified");
    checkSigner(version, pinnedKeys.unified);
    for (const wrong of [undefined, pinnedKeys.legacy, pinnedKeys.current]) {
      assert.throws(() => checkSigner(version, wrong), /incompatible/);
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
    const feed = readFileSync(new URL(`./appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys[track])));
    assert.ok(!verifyFeed(feed, verificationKey(pinnedKeys.unified)));
  }
});

test("the six frozen A feeds keep the right platform, installer type and the original 0.0.11 target", () => {
  for (const platform of releasePlatforms) {
    const name = releaseAssets(platform, "0.0.11").find(asset => asset.feed).name;
    const feed = readFileSync(frozenFile(name, "0.1.4"));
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

test("the approved A feeds point to the original 0.1.4 packages or a Mac installation notice", () => {
  const approved = {
    "appcast-linux-arm64.xml": "b2bc860f71f44420ac430e2e3247d962f7b607fbb3c493809cf76949ff83ff1f",
    "appcast-linux.xml": "a70a20331f8a5589c149be7d1d0e1b97b492a1ac281c4dab5af699bd5f7596c0",
    "appcast-macos-arm64.xml": "0b4c242ccc7905b65c24abb2f3d645f20c2a89c3a39331933dd2af6147104dcd",
    "appcast-macos-x86_64.xml": "f0238164a9ed54e4588b5f04b0b6c40d2dbad2fd23548837f14b75adc69d5a57",
    "appcast-windows-arm64.xml": "f5163237ee8ed3d7c155153fbd46ec47cd7f21b9b2c30344eb0b9d40b8f47274",
    "appcast-windows.xml": "0fb7c54b8a3023c9583e0b09cc19ac9e55ff0cbe826cd98273e7a9c341695e22",
  };
  for (const platform of releasePlatforms) {
    const specs = releaseAssets(platform, "0.1.4");
    const name = specs.find(asset => asset.feed).sourceName;
    const feed = readFileSync(frozenFile(name, "0.1.5"));
    assert.equal(createHash("sha256").update(feed).digest("hex"), approved[name], name);
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys.legacy)));
    const xml = feed.toString();
    const packages = specs.filter(asset => asset.update);
    assert.deepEqual([...xml.matchAll(/<sparkle:version>([^<]+)</g)].map(m => m[1]), packages.map(() => "0.1.4"));
    if (platform.startsWith("macos-")) {
      assert.ok(xml.includes("<sparkle:informationalUpdate/>"));
      assert.ok(xml.includes("<link>https://github.com/DEEIX-AI/plinth/releases/tag/v0.1.4</link>"));
      assert.ok(xml.includes(packages[0].name));
      assert.doesNotMatch(xml, /<enclosure/);
    } else {
      assert.deepEqual([...xml.matchAll(/<enclosure url="([^"]+)"/g)].map(m => m[1]),
        packages.map(asset => releaseAssetUrl("0.1.4", asset.name)));
      if (platform.startsWith("windows-")) {
        assert.deepEqual([...xml.matchAll(/installer="([^"]+)"/g)].map(m => m[1]), ["nsis", "msi"]);
      }
    }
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
    const beta = patch === 2 ? STABLE_CHANNEL_BASE.replace("latest/download", "download/beta") : FROZEN_BETA_BASE;
    assert.equal(updateChannels(version), `beta=${beta} stable=${STABLE_CHANNEL_BASE}`);
    const group = patch <= 3 ? "legacy" : "current";
    assert.equal(signingGroup(version), group);
    const feed = readFileSync(new URL(`./appcasts/${version}.xml`, import.meta.url));
    assert.ok(verifyFeed(feed, verificationKey(pinnedKeys[group])));
    assert.ok(feed.includes(`<sparkle:version>${version}</sparkle:version>`));
  }
});
