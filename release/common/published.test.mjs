import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, verify } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import test from "node:test";

import { allReleaseAssets, buildPlan, collectReleaseAssets, releaseAssets, releasePlatforms } from "./collect-assets.mjs";
import { betaBase, betaBranch, BETA_CHANNEL_BASE, MIRROR_BASE, STABLE_CHANNEL_BASE, releaseAssetUrl, updateChannels } from "./config.mjs";
import { api } from "./published.mjs";
import { betaBranchHead, existingDraft, formatChecksums, inspectRelease, shouldSyncBetaChannel, syncBetaChannel } from "./publish.mjs";
import { signUpdates } from "./sign-updates.mjs";
import { migrationFeeds } from "./migration-bridge.mjs";
import { pinnedKeys, updateTracks } from "./update-compat.mjs";
import { publicKey, signFeed, verificationKey, verifyFeed } from "./update-signing.mjs";
import { extractAssetSizes, websiteRelease } from "./sync-website.mjs";
import { createMissing, verifyMirror } from "./sync-r2.mjs";
import { verifyPublished } from "./verify-published.mjs";

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const head = "1".repeat(40);
const commit = "a".repeat(40);
const refs = [{ ref: "refs/heads/update-channels", object: { sha: head } }];
const noWrites = { run: () => assert.fail("unexpected gh call"), create: () => assert.fail("unexpected R2 write") };

function fixture(t, version = "0.1.0-beta.7", signers = {}) {
  const tag = `v${version}`;
  const directory = mkdtempSync(join(tmpdir(), "plinth-test-release-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const keys = {};
  const files = new Map();
  const out = join(directory, "out");
  for (const track of updateTracks(version)) {
    const { privateKey } = signers[track] ?? generateKeyPairSync("ed25519");
    keys[track] = publicKey(privateKey);
    for (const platform of releasePlatforms) {
      const plan = buildPlan(platform, version, track);
      const bundle = join(directory, plan.artifact);
      for (const asset of releaseAssets(platform, version, track).filter(a => a.update || plan[a.directory])) {
        mkdirSync(join(bundle, asset.directory), { recursive: true });
        const payload = asset.update
          ? JSON.stringify({ version, key: keys[track], channels: updateChannels(version, track), name: asset.name })
          : asset.sourceName;
        writeFileSync(join(bundle, asset.directory, asset.sourceName), payload);
      }
      signUpdates({ platform, version, track, bundle, key: privateKey });
      for (const path of collectReleaseAssets({ platform, version, track, bundle, out })) {
        files.set(basename(path), readFileSync(path));
      }
    }
  }
  files.set("SHA256SUMS", Buffer.from(formatChecksums([...files].map(([name, bytes]) => ({ name, sha256: sha256(bytes) })))));
  const release = { tag_name: tag, draft: false, prerelease: version.includes("-"), assets: [] };
  const latest = release.prerelease ? { tag_name: "v0.0.11", draft: false, prerelease: false } : release;
  const published = release.prerelease ? [release, latest] : [release];
  const urls = new Map();
  if (!["0.0.11", "0.1.0-beta.7"].includes(version)) {
    release.target_commitish = commit;
    release.body = `GPL-3.0-or-later · [Source](https://github.com/DEEIX-AI/plinth/archive/${commit}.tar.gz)`;
    urls.set(`${api}/commits/refs%2Ftags%2F${tag}`, JSON.stringify({ sha: commit }));
  }
  for (const [name, bytes] of files) {
    const url = releaseAssetUrl(version, name);
    release.assets.push({ name, state: "uploaded", size: bytes.length, digest: `sha256:${sha256(bytes)}`, browser_download_url: url });
    urls.set(url, bytes);
    if (name.endsWith(".xml")) {
      if (!release.prerelease) urls.set(`${STABLE_CHANNEL_BASE}/${name}`, bytes);
      if (release.prerelease || name.startsWith("unified-")) {
        const betaFile = name.replace(/^unified-/, "");
        for (const base of [betaBase(version), betaBase(version).replace(betaBranch(version), head)]) {
          urls.set(`${base}/${betaFile}`, bytes);
        }
      }
    } else urls.set(`${MIRROR_BASE}/${tag}/${name}`, bytes);
  }
  const request = async (url, options) => {
    assert.equal(options.method, undefined);
    if (url === `${api}/releases/tags/${tag}`) return Response.json(release);
    if (url === `${api}/releases?per_page=100&page=1`) return Response.json(published);
    if (url === `${api}/releases/latest`) return Response.json(latest);
    assert.ok(urls.has(url), url);
    const value = urls.get(url);
    return typeof value === "number" ? new Response("", { status: value }) : new Response(value);
  };
  const check = (overrides = {}, writers = noWrites) =>
    verifyPublished({ version, tag, keys, request, ...overrides }, writers);
  return { check, release, published, urls, files, tag, keys, out, request };
}

test("read-only audit checks client URLs, stable Arch packages and the active Beta feeds", async (t) => {
  for (const version of ["0.1.0-beta.7", "0.0.11", "0.1.0", "0.1.1"]) {
    const { check, urls, release, files } = fixture(t, version);
    assert.equal(files.size, release.prerelease ? 21 : version === "0.0.11" ? 23 : 29);
    await check();
    urls.set(`${release.prerelease ? BETA_CHANNEL_BASE : STABLE_CHANNEL_BASE}/appcast-linux.xml`, Buffer.from("old"));
    await assert.rejects(check(), release.prerelease ? /Beta: length/ : /Stable: length/);
  }
});

test("public source must match the tag before auditing, mirroring or repairing an open release", async t => {
  for (const version of ["0.1.0", "0.1.0-beta.8", "0.0.12"]) {
    const { check, release, urls, tag, published } = fixture(t, version);
    const valid = release.body;
    for (const repair of [undefined, "r2", "beta"]) {
      release.body = valid.replace(commit, tag);
      await assert.rejects(check({ repair }), /source archive/);
    }
    release.body = valid;
    await assert.rejects(check({ expectedSha: head }), /source commit/);
    release.target_commitish = head;
    await assert.rejects(check(), /source commit/);
    release.target_commitish = commit;
    urls.set(`${api}/commits/refs%2Ftags%2F${tag}`, JSON.stringify({ sha: head }));
    await assert.rejects(check(), /source commit/);
    urls.set(`${api}/commits/refs%2Ftags%2F${tag}`, JSON.stringify({ sha: commit }));
    published[0] = { ...release, body: "" };
    await assert.rejects(check({ repair: "r2" }), /source archive/);
  }
});

test("website sync pins its build, rejects archive tags and cannot roll back the stable fallback", async t => {
  for (const version of ["0.1.0", "0.1.0-beta.8"]) {
    const { tag, request, urls, release } = fixture(t, version);
    const source = await websiteRelease(tag, { request });
    assert.equal(source.sourceSha, commit);
    assert.ok(release.body.includes(source.archive));
    await assert.rejects(websiteRelease(tag, { request, expectedSha: head }), /source commit/);
    const newer = (url, options) => url === `${api}/releases/latest`
      ? Response.json({ tag_name: "v0.1.1", prerelease: false, draft: false }) : request(url, options);
    if (release.prerelease) await websiteRelease(tag, { request: newer });
    else await assert.rejects(websiteRelease(tag, { request: newer }), /latest stable/);
    urls.set(`${api}/commits/refs%2Ftags%2F${tag}`, JSON.stringify({ sha: head }));
    await assert.rejects(websiteRelease(tag, { request, expectedSha: commit }), /source commit/);
  }
  const { request, urls, tag } = fixture(t, "0.0.11");
  urls.set(`${api}/commits/refs%2Ftags%2F${tag}`, JSON.stringify({ sha: head }));
  await assert.rejects(websiteRelease(tag, { request }), /source archive/);
  await assert.rejects(websiteRelease("main", { request }), /Invalid website release tag/);
});

test("recovery refuses bad tags, published drafts, duplicate or missing files and unavailable downloads", async (t) => {
  const { check, release, urls, tag } = fixture(t);
  assert.throws(() => existingDraft([release], tag), /already published/);
  await assert.rejects(check({ tag: "v0.0.1", repair: "beta" }), /VERSION/);
  await assert.rejects(check({ repair: "all" }), /must name/);
  release.draft = true;
  await assert.rejects(check({ repair: "r2" }), /expected published/);
  release.draft = false;
  const asset = release.assets.pop();
  await assert.rejects(check(), /asset count/);
  release.assets.push(release.assets[0]);
  await assert.rejects(check(), /invalid asset SHA256SUMS/);
  release.assets.pop();
  release.assets.push(asset);
  urls.set(asset.browser_download_url, 403);
  await assert.rejects(check({ repair: "beta" }), /HTTP 403/);
  urls.set(asset.browser_download_url, Buffer.alloc(asset.size + 1));
  await assert.rejects(check({ repair: "r2" }), /exceeds/);
  urls.set(asset.browser_download_url, Buffer.alloc(asset.size));
  await assert.rejects(check({ repair: "beta" }), /SHA-256 mismatch/);
  asset.digest = `sha256:${sha256(Buffer.alloc(asset.size))}`;
  await assert.rejects(check({ repair: "r2" }), /SHA256SUMS differs/);
});

test("the optional original build is checked before channel access or recovery", async (t) => {
  const { check, files } = fixture(t);
  const expectedDirectory = mkdtempSync(join(tmpdir(), "plinth-build-"));
  t.after(() => rmSync(expectedDirectory, { recursive: true, force: true }));
  for (const [name, bytes] of files) writeFileSync(join(expectedDirectory, name), bytes);
  await check({ expectedDirectory });
  writeFileSync(join(expectedDirectory, "SHA256SUMS"), "stale");
  await assert.rejects(check({ expectedDirectory, repair: "r2" }), /Build: length/);
});

test("matching public digests cannot authorize an invalid update signature", async (t) => {
  const { check, release, urls } = fixture(t);
  const feed = release.assets.find((asset) => asset.name.endsWith(".xml"));
  const corrupt = Buffer.alloc(feed.size);
  urls.set(feed.browser_download_url, corrupt);
  feed.digest = `sha256:${sha256(corrupt)}`;
  await assert.rejects(check({ repair: "beta" }), /invalid update signature/);
});

test("a prerelease accidentally promoted to latest blocks verification", async (t) => {
  const { check, published, tag } = fixture(t);
  published[1].tag_name = tag;
  for (const repair of [undefined, "beta", "r2"]) {
    await assert.rejects(check({ repair }), /Stable: unexpected/);
  }
});

test("later release metadata cannot silently replace the verified asset set", async (t) => {
  const { check, published } = fixture(t);
  const replacement = structuredClone(published[0]);
  replacement.assets[0].digest = "sha256:" + "0".repeat(64);
  published[0] = replacement;
  for (const repair of [undefined, "beta", "r2"]) {
    await assert.rejects(check({ repair }), /changed during verification/);
  }
});

test("Beta repair only fast-forwards stale appcasts and refuses a newer release or head", async (t) => {
  const current = generateKeyPairSync("ed25519");
  const { check, urls, published, tag } = fixture(t, "0.1.0-beta.7", { current });
  const writes = [];
  const run = (args, input) => {
    if (args[1].includes("matching-refs")) return JSON.stringify(refs);
    assert.ok(args[3].includes("/git/"));
    writes.push({ endpoint: args[3], body: JSON.parse(input) });
    return JSON.stringify({ sha: "2".repeat(40) });
  };
  const repair = () => check({ repair: "beta" }, { ...noWrites, run });
  await repair();
  assert.equal(writes.length, 0);
  published.push({ tag_name: "v0.1.0-beta.8", draft: false, prerelease: true });
  await assert.rejects(repair(), /roll back/);
  published.pop();
  const url = `${BETA_CHANNEL_BASE.replace("update-channels", head)}/appcast-linux.xml`;
  urls.set(url, Buffer.from("<sparkle:version>0.2.0</sparkle:version>"));
  await assert.rejects(repair(), /refusing to replace/);
  urls.set(url, 403);
  await assert.rejects(repair(), /HTTP 403/);
  assert.equal(writes.length, 0);
  const old = "<sparkle:version>0.1.0-beta.6</sparkle:version>";
  urls.set(url, Buffer.from(old));
  await assert.rejects(repair(), /refusing to replace/);
  urls.set(url, Buffer.from(signFeed(old, generateKeyPairSync("ed25519").privateKey)));
  await assert.rejects(repair(), /refusing to replace/);
  assert.equal(writes.length, 0);
  urls.set(url, Buffer.from(signFeed(old, current.privateKey)));
  await repair();
  assert.equal(writes.filter((w) => w.endpoint.endsWith("/blobs")).length, 6);
  assert.deepEqual(writes.at(-2).body.parents, [head]);
  assert.ok(writes.at(-1).endpoint.endsWith("/refs/heads/update-channels"));
  assert.equal(writes.at(-1).body.force, undefined);
  assert.ok(writes.at(-2).body.message.includes(tag));
  assert.throws(() => betaBranchHead({ gh: () => { throw new Error("denied"); } }), /denied/);
});

test("R2 checks all files before creating only missing keys and verifies served bytes afterwards", async (t) => {
  const { check, urls, tag, files } = fixture(t);
  const first = [...files.keys()][0];
  const url = `${MIRROR_BASE}/${tag}/${first}`;
  urls.set(url, 404);
  await assert.rejects(check(), /R2: missing/);
  const sums = `${MIRROR_BASE}/${tag}/SHA256SUMS`;
  urls.set(sums, Buffer.from("wrong"));
  await assert.rejects(check({ repair: "r2" }), /R2: length/);
  urls.set(sums, 403);
  await assert.rejects(check({ repair: "r2" }), /HTTP 403/);
  urls.set(sums, files.get("SHA256SUMS"));
  await assert.rejects(check({ repair: "r2" }, { ...noWrites, create: () => {} }), /still missing/);
  const paths = [];
  await check({ repair: "r2" }, { ...noWrites, create(item) {
    assert.equal(item.name, first);
    paths.push(item.path);
    createMissing(item, (cmd, args) => {
      assert.equal(cmd, "aws");
      assert.equal(args[args.indexOf("--endpoint-url") + 1], `https://${"a".repeat(32)}.r2.cloudflarestorage.com`);
      assert.equal(args[args.indexOf("--bucket") + 1], "test-recovery");
      assert.equal(args[args.indexOf("--if-none-match") + 1], "*");
      assert.equal(args[args.indexOf("--key") + 1], `${tag}/${first}`);
    }, { CLOUDFLARE_ACCOUNT_ID: "a".repeat(32), R2_BUCKET: "test-recovery" });
    urls.set(url, readFileSync(item.path));
  } });
  assert.equal(paths.length, 1);
  assert.equal(existsSync(paths[0]), false);
  await check({ repair: "r2" });
});

test("both historical groups reach C and verify the next release after restart", async t => {
  const signers = Object.fromEntries(["legacy", "current", "unified"].map(track => [track, generateKeyPairSync("ed25519")]));
  const keys = Object.fromEntries(Object.entries(signers).map(([name, signer]) => [name, publicKey(signer.privateKey)]));
  const first = fixture(t, "0.1.0", signers);
  const next = fixture(t, "0.1.1", signers);
  await first.check();
  await next.check();
  for (const from of ["legacy", "current"]) {
    const options = { from, directory: first.out, key: signers[from].privateKey };
    const feeds = migrationFeeds(options, keys);
    assert.equal(feeds.size, 4);
    const folder = mkdtempSync(join(tmpdir(), "plinth-bridge-"));
    t.after(() => rmSync(folder, { recursive: true, force: true }));
    const audit = () => migrationFeeds({ from, directory: first.out, verify: folder }, keys);
    assert.throws(audit, /four migration feeds/);
    for (const [name, feed] of feeds) writeFileSync(join(folder, name), feed);
    assert.deepEqual(audit(), feeds);
    const wrong = from === "current" ? "legacy" : "current";
    assert.throws(() => migrationFeeds({ from: wrong, directory: first.out, verify: folder }, keys), /signature/);
    writeFileSync(join(folder, "appcast-linux.xml"), feeds.get("appcast-linux-arm64.xml"));
    assert.throws(audit, /signature|Unexpected/);
    writeFileSync(join(folder, "appcast-macos-arm64.xml"), "invalid");
    assert.throws(audit, /four migration feeds/);
    assert.throws(() => migrationFeeds({ ...options, key: signers.unified.privateKey }, keys), /historical/);
    assert.throws(() => migrationFeeds({ ...options, directory: next.out }, keys), /ENOENT|Invalid|Unexpected/);
    for (const platform of releasePlatforms) {
      const specs = releaseAssets(platform, "0.1.0");
      const file = specs.find(asset => asset.feed).sourceName;
      const mac = platform.startsWith("macos");
      const manual = first.urls.get(`${STABLE_CHANNEL_BASE}/unified-${file}`);
      assert.ok(!verifyFeed(manual, signers[from].publicKey));
      assert.equal(feeds.has(file), !mac);
      let feed = mac ? manual : feeds.get(file);
      let key = mac ? signers.unified.publicKey : signers[from].publicKey;
      for (const release of [first, next]) {
        assert.ok(verifyFeed(feed, key));
        const items = [...feed.toString().matchAll(/<enclosure url="([^"]+)" length="(\d+)" [^>]*sparkle:edSignature="([^"]+)"/g)];
        assert.equal(items.length, platform.startsWith("windows") ? 2 : 1);
        let stable;
        for (const [, download, length, signature] of items) {
          const bytes = release.urls.get(download);
          assert.equal(bytes.length, Number(length));
          assert.ok(verify(null, bytes, key, Buffer.from(signature, "base64")));
          const installed = JSON.parse(bytes);
          assert.equal(installed.key, keys.unified);
          assert.equal(installed.version, release.tag.slice(1));
          stable = installed.channels.split(" ")[0].slice("stable=".length).replace("{feed}", file);
          assert.equal(stable, `${STABLE_CHANNEL_BASE}/unified-${file}`);
        }
        key = signers.unified.publicKey;
        feed = next.urls.get(stable);
        assert.ok(!verifyFeed(feed, signers[from].publicKey));
      }
    }
  }
  const options = { from: "legacy", directory: first.out, key: signers.legacy.privateKey };
  const file = join(first.out, "Plinth-0.1.0-windows-x64.msi");
  writeFileSync(file, "bad");
  assert.throws(() => migrationFeeds(options, keys), /payload signature/);
});

test("C releases reject wrong keys, misrouted feeds and modified frozen responses", async t => {
  const version = "0.1.0";
  const { check, urls, files, release, out, tag, keys } = fixture(t, version);
  for (const old of [pinnedKeys.legacy, pinnedKeys.current]) {
    await assert.rejects(check({ keys: { unified: old } }), /invalid update signature/);
  }
  const file = "appcast-windows-arm64.xml";
  const legacy = files.get(file);
  const unified = files.get(`unified-${file}`);
  urls.set(`${STABLE_CHANNEL_BASE}/unified-${file}`, legacy);
  await assert.rejects(check({ repair: "beta" }), /length|exceeds/);
  urls.set(`${STABLE_CHANNEL_BASE}/unified-${file}`, unified);
  urls.set(`${betaBase(version)}/${file}`, legacy);
  await assert.rejects(check(), /length|exceeds/);
  writeFileSync(join(out, file), unified);
  await assert.rejects(inspectRelease({ directory: out, version, tag }, keys), /frozen/);
  const sizes = extractAssetSizes(release.assets.toReversed().map(a => ({ name: a.name, size: a.name.includes("-legacy") ? 1 : 2 })));
  assert.ok(Object.values(sizes).every(size => size === 2));
  const maintenance = fixture(t, "0.0.11");
  await assert.rejects(maintenance.check({ repair: "beta" }), /roll back/);
});

test("repair copies only C signatures to the dedicated Beta branch", async (t) => {
  const { check, keys, urls } = fixture(t, "0.1.0");
  urls.set(`${betaBase("0.1.0").replace("update-channels-c", head)}/appcast-linux.xml`, 404);
  let blobs = 0;
  const run = (args, input) => {
    if (args[1].includes("matching-refs")) return JSON.stringify([...refs, { ref: "refs/heads/update-channels-c", object: { sha: head } }]);
    if (args[1] === "--method" && args[2] === "PATCH") assert.ok(args[3].endsWith("/heads/update-channels-c"));
    const body = JSON.parse(input);
    if (args[3].endsWith("/blobs")) {
      const xml = Buffer.from(body.content, "base64");
      assert.ok(verifyFeed(xml, verificationKey(keys.unified)));
      assert.ok(!verifyFeed(xml, verificationKey(pinnedKeys.current)));
      blobs++;
    }
    if (args[3].endsWith("/trees")) {
      const expected = allReleaseAssets("0.1.0").filter(a => a.track === "unified" && a.feed);
      assert.deepEqual(body.tree.map(a => a.path), expected.map(a => `beta/${a.sourceName}`));
    }
    return JSON.stringify({ sha: "2".repeat(40) });
  };
  await check({ repair: "beta" }, { ...noWrites, run });
  assert.equal(blobs, 6);
});

test("R2 recovery cannot write to a fallback account or bucket", () => {
  const item = { name: "SHA256SUMS", tag: "v0.1.0", path: "unused" };
  const id = "a".repeat(32);
  for (const config of [{}, { CLOUDFLARE_ACCOUNT_ID: id }, { R2_BUCKET: "example" },
    { CLOUDFLARE_ACCOUNT_ID: "other.host", R2_BUCKET: "example" },
    { CLOUDFLARE_ACCOUNT_ID: id, R2_BUCKET: "../other" }]) {
    assert.throws(() => createMissing(item, () => assert.fail("attempted a write"), config), /CLOUDFLARE_ACCOUNT_ID|R2_BUCKET/);
  }
});

test("GitHub-only RC cannot own or repair a channel or supersede its active Beta", async t => {
  const version = "0.1.0-rc.1";
  const { tag, check, published, urls, request } = fixture(t, version);
  assert.equal(shouldSyncBetaChannel(version, published), false);
  assert.equal(shouldSyncBetaChannel("0.1.0-beta.7", published), true);
  assert.equal(shouldSyncBetaChannel("0.1.0", published), true);
  for (const url of urls.keys()) {
    if (url.startsWith(betaBase(version)) || url.startsWith(BETA_CHANNEL_BASE) || url.startsWith(MIRROR_BASE)) urls.delete(url);
  }
  await check();
  for (const repair of ["beta", "r2"]) await assert.rejects(check({ repair }), /GitHub-only/);
  assert.throws(() => syncBetaChannel({ version, gh: noWrites.run }), /GitHub-only/);
  await assert.rejects(verifyMirror({ tag, assets: [] }, noWrites), /GitHub-only/);
  await assert.rejects(websiteRelease(tag, { request }), /GitHub-only/);
});
