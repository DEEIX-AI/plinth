import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, verify } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import test from "node:test";

import { allReleaseAssets, buildPlan, collectReleaseAssets, releaseAssets, releasePlatforms } from "../common/collect-assets.mjs";
import { betaBase, betaBranch, FROZEN_BETA_BASE, MIRROR_BASE, pinnedKeys, releaseAssetUrl, signingGroup, STABLE_CHANNEL_BASE, updateChannels } from "../common/config.mjs";
import { api } from "../distribution/published.mjs";
import { betaBranchHead, existingDraft, formatChecksums, inspectRelease, shouldSyncBetaChannel, syncBetaChannel } from "../common/publish.mjs";
import { publicKey, signFeed, signedAppcast, verificationKey, verifyFeed } from "../common/sign-updates.mjs";
import { extractAssetSizes, prepareWebsite, websiteRelease } from "../web/sync.mjs";
import { createMissing, mirrorRequest, readMirrorObject, requireMirrorCredentials, verifyMirror } from "../distribution/sync-r2.mjs";
import { verifyPublished } from "../distribution/verify-published.mjs";

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const head = "1".repeat(40);
const commit = "a".repeat(40);
const refs = [{ ref: "refs/heads/update-channels", object: { sha: head } }];
const noWrites = { run: () => assert.fail("unexpected gh call"), create: () => assert.fail("unexpected R2 write") };

function fixture(t, version = "0.2.0-beta.1", signers = {}) {
  const tag = `v${version}`;
  const directory = mkdtempSync(join(tmpdir(), "plinth-test-release-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const keys = {};
  const files = new Map();
  const out = join(directory, "out");
  const track = signingGroup(version);
  const { privateKey } = signers[track] ?? generateKeyPairSync("ed25519");
  keys[track] = publicKey(privateKey);
  for (const platform of releasePlatforms) {
    const plan = buildPlan(platform, version);
    const bundle = join(directory, plan.artifact);
    for (const asset of releaseAssets(platform, version).filter(a => a.update || plan[a.directory])) {
      mkdirSync(join(bundle, asset.directory), { recursive: true });
      const payload = asset.update
        ? JSON.stringify({ version, key: keys[track], channels: updateChannels(version), name: asset.name })
        : asset.sourceName;
      writeFileSync(join(bundle, asset.directory, asset.sourceName), payload);
    }
    const feed = releaseAssets(platform, version).find(asset => asset.feed);
    mkdirSync(join(bundle, feed.directory), { recursive: true });
    writeFileSync(join(bundle, feed.directory, feed.sourceName),
      signedAppcast({ platform, version, bundle, key: privateKey }));
    for (const path of collectReleaseAssets({ platform, version, bundle, out })) {
      files.set(basename(path), readFileSync(path));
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
        if (track === "unified") {
          urls.set(`${MIRROR_BASE}/beta/${betaFile}`, bytes);
          if (!release.prerelease) urls.set(`${MIRROR_BASE}/stable/${betaFile}`, bytes);
        }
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

test("download host must serve signed active feeds without redirects", async (t) => {
  const { check, urls } = fixture(t, "0.2.0");
  await check();
  const beta = `${MIRROR_BASE}/beta/appcast-linux.xml`;
  const expected = urls.get(beta);
  urls.set(beta, Buffer.from("stale"));
  await assert.rejects(check(), /Feed mirror .*beta.*length/);
  await check({ skipR2: true }, { ...noWrites, waitForCache: () => urls.set(beta, expected) });
  urls.set(`${MIRROR_BASE}/stable/appcast-windows.xml`, 302);
  await assert.rejects(check(), /HTTP 302/);
  await assert.rejects(check({ skipR2: true }), /HTTP 302/);
});

test("only hosted feed checks may defer a confirmed Cloudflare challenge", async t => {
  const { check, request, urls } = fixture(t, "0.2.0");
  const stable = `${MIRROR_BASE}/stable/appcast-linux.xml`;
  const beta = `${MIRROR_BASE}/beta/appcast-windows.xml`;
  const pending = [];
  const hosted = { ...noWrites, reportChallenges: urls => pending.push(...urls) };
  const blocked = new Set([stable]);
  const audit = {
    skipR2: true,
    request: (url, options) => {
      if (!blocked.has(url)) return request(url, options);
      return new Response(null, { status: 403, headers: { "cf-mitigated": "challenge" } });
    },
  };
  await assert.rejects(check(audit), /HTTP 403/);
  await check(audit, hosted);
  assert.deepEqual(pending, [stable]);

  // A challenge on one route must not hide another broken route or a blocked upstream.
  urls.set(beta, 403);
  await assert.rejects(check(audit, hosted), /HTTP 403/);
  urls.set(beta, Buffer.from("stale"));
  await assert.rejects(check(audit, hosted), /Feed mirror .*beta.*length/);
  blocked.clear();
  await assert.rejects(check(audit, { ...hosted, waitForCache: () => blocked.add(beta) }), /HTTP 403/);
  blocked.add(stable);
  await check(audit, hosted);
  assert.deepEqual(pending, [stable, stable, beta]);
  blocked.add(`${STABLE_CHANNEL_BASE}/unified-appcast-linux.xml`);
  await assert.rejects(check(audit, hosted), /HTTP 403/);
});

test("read-only audit checks client URLs, stable Arch packages and the active Beta feeds", async (t) => {
  for (const version of ["0.1.0-beta.7", "0.0.11", "0.1.0", "0.1.1"]) {
    const { check, urls, release, files } = fixture(t, version);
    assert.equal(files.size, release.prerelease ? 21 : version === "0.0.11" ? 23 : 29);
    await check();
    urls.set(`${release.prerelease ? FROZEN_BETA_BASE : STABLE_CHANNEL_BASE}/appcast-linux.xml`, Buffer.from("old"));
    await assert.rejects(check(), release.prerelease ? /Beta: length/ : /Stable: length/);
  }
});

test("public source must match the tag before auditing, mirroring or repairing an open release", async t => {
  for (const version of ["0.1.0", "0.1.0-beta.8", "0.0.12"]) {
    const { check, release, urls, tag, published } = fixture(t, version);
    const valid = release.body;
    for (const repair of [undefined, "r2", "beta"]) {
      release.body = valid.replace(commit, tag);
      await assert.rejects(check({ repair }), repair === "beta" && version === "0.0.12" ? /read-only/ : /source archive/);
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
    if (release.prerelease) await assert.rejects(websiteRelease(tag, { request: newer }), /superseded/);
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
  const { check, published, tag, request } = fixture(t);
  const replacement = structuredClone(published[0]);
  replacement.assets[0].digest = "sha256:" + "0".repeat(64);
  published[0] = replacement;
  await assert.rejects(websiteRelease(tag, { request }), /changed during verification/);
  for (const repair of [undefined, "beta", "r2"]) {
    await assert.rejects(check({ repair }), /changed during verification/);
  }
});

test("Beta repair only fast-forwards stale appcasts and refuses a newer release or head", async (t) => {
  const current = generateKeyPairSync("ed25519");
  const version = "0.2.0-beta.1";
  const { check, urls, published, tag } = fixture(t, version, { unified: current });
  const writes = [];
  const run = (args, input) => {
    if (args[1].includes("matching-refs")) return JSON.stringify([...refs, { ref: "refs/heads/update-channels-c", object: { sha: head } }]);
    assert.ok(args[3].includes("/git/"));
    writes.push({ endpoint: args[3], body: JSON.parse(input) });
    return JSON.stringify({ sha: "2".repeat(40) });
  };
  const repair = () => check({ repair: "beta" }, { ...noWrites, run });
  await repair();
  assert.equal(writes.length, 0);
  published.push({ tag_name: "v0.2.0-beta.2", draft: false, prerelease: true });
  await assert.rejects(repair(), /roll back/);
  published.pop();
  const url = `${betaBase(version).replace("update-channels-c", head)}/appcast-linux.xml`;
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
  assert.ok(writes.at(-1).endpoint.endsWith("/refs/heads/update-channels-c"));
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

test("C clients keep verifying each upgrade across the download host transition", async t => {
  const unified = generateKeyPairSync("ed25519");
  const first = fixture(t, "0.1.0", { unified });
  const releases = [first, ...["0.1.1", "0.1.6", "0.1.7", "0.1.8"].map(version => fixture(t, version, { unified }))];
  for (const platform of releasePlatforms) {
    const file = releaseAssets(platform, "0.1.0").find(asset => asset.feed).sourceName;
    let url = `${STABLE_CHANNEL_BASE}/unified-${file}`;
    for (const release of releases) {
      const feed = release.urls.get(url);
      assert.ok(verifyFeed(feed, unified.publicKey));
      const items = [...feed.toString().matchAll(/<enclosure url="([^"]+)" length="(\d+)" [^>]*sparkle:edSignature="([^"]+)"/g)];
      assert.equal(items.length, platform.startsWith("windows") ? 2 : 1);
      for (const [, download, length, signature] of items) {
        const bytes = release.urls.get(download);
        assert.equal(bytes.length, Number(length));
        assert.ok(verify(null, bytes, unified.publicKey, Buffer.from(signature, "base64")));
        const payload = JSON.parse(bytes);
        assert.equal("v" + payload.version, release.tag);
        assert.equal(payload.key, first.keys.unified);
        const base = payload.channels.split(" ")[0].slice("stable=".length);
        url = base.includes("{feed}") ? base.replace("{feed}", file) : `${base}/${file}`;
      }
    }
  }
});

test("Stable carries the A migration from 0.1.5 onward while Beta only follows C", async t => {
  for (const version of ["0.1.4", "0.1.5", "0.1.6", "0.1.6-beta.1"]) {
    const { check, files, urls, release } = fixture(t, version);
    const legacy = "appcast-windows.xml";
    const active = release.prerelease ? legacy : `unified-${legacy}`;
    assert.equal(files.size, release.prerelease ? 21 : 29);
    assert.deepEqual(urls.get(`${betaBase(version)}/${legacy}`), files.get(active));
    assert.ok(files.get(active).includes(`<sparkle:version>${version}</sparkle:version>`));
    if (!release.prerelease) {
      const target = version === "0.1.4" ? "0.0.11" : "0.1.4";
      assert.ok(files.get(legacy).includes(`<sparkle:version>${target}</sparkle:version>`), version);
    }
    await check();
  }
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
  const sizes = extractAssetSizes(release.assets.toReversed(), version);
  assert.equal(sizes.sha256, files.get("SHA256SUMS").length);
  const maintenance = fixture(t, "0.0.11");
  await assert.rejects(maintenance.check({ repair: "beta" }), /read-only/);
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

test("release sync reports missing S3 credentials before any downloads", () => {
  const target = { CLOUDFLARE_ACCOUNT_ID: "a".repeat(32), R2_BUCKET: "example" };
  for (const keys of [{}, { AWS_ACCESS_KEY_ID: "example" }, { AWS_SECRET_ACCESS_KEY: "example", AWS_ACCESS_KEY_ID: " " }]) {
    assert.throws(() => requireMirrorCredentials({ ...target, ...keys }), /R2_ACCESS_KEY_ID and R2_SECRET_ACCESS_KEY/);
  }
  requireMirrorCredentials({ ...target, AWS_ACCESS_KEY_ID: "example", AWS_SECRET_ACCESS_KEY: "example" });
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
  assert.equal(shouldSyncBetaChannel("0.1.0-beta.7", published), false);
  assert.equal(shouldSyncBetaChannel("0.1.0", published), true);
  for (const url of urls.keys()) {
    if (url.startsWith(betaBase(version)) || url.startsWith(FROZEN_BETA_BASE) || url.startsWith(MIRROR_BASE)) urls.delete(url);
  }
  await check();
  for (const repair of ["beta", "r2"]) await assert.rejects(check({ repair }), /GitHub-only/);
  assert.throws(() => syncBetaChannel({ version, gh: noWrites.run }), /GitHub-only/);
  await assert.rejects(verifyMirror({ tag, assets: [] }, noWrites), /GitHub-only/);
  await assert.rejects(websiteRelease(tag, { request }), /GitHub-only/);
});

test("read-only CLI audits both frozen entries from a newer checkout", async t => {
  for (const version of ["0.0.11", "0.1.0-beta.7"]) {
    const { tag, keys, request, urls, published } = fixture(t, version);
    const latest = { tag_name: "v0.1.0", draft: false, prerelease: false };
    published.push(latest);
    const audit = options => verifyPublished({
      tag, keys, skipR2: true,
      request: (url, init) => url === `${api}/releases/latest` ? Response.json(latest) : request(url, init),
      ...options,
    }, noWrites);
    await audit();
    for (const opts of [{ expectedSha: commit }, { expectedDirectory: "release-assets" }, { tag: "v0.0.10" }]) {
      await assert.rejects(audit(opts), /VERSION/);
    }
    await assert.rejects(audit({ repair: "r2", skipR2: false }), /VERSION|read-only/);
    const base = version === "0.0.11" ? STABLE_CHANNEL_BASE : FROZEN_BETA_BASE;
    urls.set(`${base}/appcast-linux.xml`, Buffer.from("wrong bytes"));
    await assert.rejects(audit(), /length/);
  }
});

test("an explicit archive version cannot enable mirror writes", async t => {
  for (const version of ["0.0.11", "0.1.0-beta.7"]) {
    const { check, urls, tag } = fixture(t, version);
    urls.set(`${MIRROR_BASE}/${tag}/SHA256SUMS`, 404);
    await assert.rejects(check({ repair: "r2" }), /read-only/);
  }
});

test("the 0.0.11 archive audit follows the new live A feeds without changing archived assets", async t => {
  const archive = fixture(t, "0.0.11");
  const latest = fixture(t, "0.1.5");
  archive.published.push(latest.release);
  const request = (url, init) => url === `${api}/releases/latest` || url.startsWith(`${STABLE_CHANNEL_BASE}/`)
    ? latest.request(url, init) : archive.request(url, init);
  await archive.check({ request });
  const name = "appcast-linux.xml";
  latest.urls.set(`${STABLE_CHANNEL_BASE}/${name}`, fixture(t, "0.1.4").files.get(name));
  await assert.rejects(archive.check({ request }), /invalid migration feed|exceeds/);
});

test("historical B can be audited but never repaired or promoted", async t => {
  const { check, out, keys, published } = fixture(t, "0.1.0-beta.7");
  await check();
  await assert.rejects(check({ repair: "beta" }), /read-only/);
  assert.equal(shouldSyncBetaChannel("0.1.0-beta.7", []), false);
  assert.throws(() => syncBetaChannel({ version: "0.1.0-beta.7", directory: out, keys, gh: noWrites.run }), /read-only/);
});

test("stable hotfixes can refresh downloads without reverting a newer browser editor", async t => {
  const { tag, request, published } = fixture(t, "0.1.1");
  published.push({ tag_name: "v0.2.0-beta.1", draft: true, prerelease: true });
  assert.equal((await websiteRelease(tag, { request })).syncEditor, true);
  published.at(-1).draft = false;
  assert.equal((await websiteRelease(tag, { request })).syncEditor, false);
});

test("a newer release prevents a delayed Beta website build from overwriting the editor", async t => {
  const { request, tag, published } = fixture(t, "0.2.0-beta.1");
  published.push({ tag_name: "v0.2.0-beta.2", draft: false, prerelease: true });
  await assert.rejects(websiteRelease(tag, { request, expectedSha: commit }), /superseded/);
});

test("a signed feed from another platform must fail before the first Beta write", t => {
  const version = "0.1.1";
  const { out, keys } = fixture(t, version);
  for (const platform of ["linux", "windows"]) {
    const name = "unified-appcast-" + platform + ".xml";
    writeFileSync(join(out, name), readFileSync(join(out, "unified-appcast-macos-arm64.xml")));
    assert.throws(() => syncBetaChannel({ version, directory: out, keys, gh: noWrites.run }), /contents|payload signature/);
  }
});

test("a GitHub redirect is a website fallback, never proof of R2 storage", async t => {
  const { check, request, tag, release } = fixture(t, "0.1.0");
  const file = release.assets.find(a => a.name.endsWith(".dmg"));
  const mirror = `${MIRROR_BASE}/${tag}/${file.name}`;
  const redirect = target => async (url, options) => {
    if (url !== mirror || options.redirect !== "manual") return request(url, options);
    return new Response(null, { status: 302, headers: { location: target, "X-Plinth-Origin": "github-fallback" } });
  };
  await assert.rejects(check({ request: redirect(file.browser_download_url) }), /R2: missing/);
  await assert.rejects(check({ request: redirect("https://example.invalid/file"), repair: "r2" }), /HTTP 302/);
});

test("a published Beta accidentally selected as Latest cannot reach the website", async t => {
  const { request, tag, release } = fixture(t);
  const bad = (url, options) => url === `${api}/releases/latest` ? Response.json(release) : request(url, options);
  await assert.rejects(websiteRelease(tag, { request: bad }), /unexpected releases\/latest/);
});

test("website metadata cannot advance past a release missing from the website host", async t => {
  const { request, tag, release } = fixture(t, "0.1.0");
  const bad = (url, options) => url.startsWith(MIRROR_BASE) ? new Response(null, { status: 404 }) : request(url, options);
  await assert.rejects(websiteRelease(tag, { request: bad, checkDownloads: true }), /website download/i);
  assert.equal(release.prerelease, false);
});

function siteFixture(t, version) {
  const { request, tag, published, release } = fixture(t, version);
  release.published_at = "2026-12-20T07:31:20Z";
  const site = mkdtempSync(join(tmpdir(), "plinth-site-"));
  t.after(() => rmSync(site, { recursive: true, force: true }));
  const bundle = join(site, "bundle");
  const browser = join(site, "public/wasm");
  const metadata = join(site, "src/lib/releases.ts");
  for (const path of [bundle, browser, join(site, "src/lib"), join(site, "content")]) mkdirSync(path, { recursive: true });
  for (const name of ["plinth_web.js", "plinth_web.d.ts", "plinth_web_bg.wasm", "plinth_web_bg.wasm.d.ts", "LICENSE", "NOTICE"]) {
    writeFileSync(join(bundle, name), `example ${name}`);
  }
  for (const [locale, category] of [["en", "Feature"], ["zh-CN", "新功能"]]) {
    writeFileSync(join(bundle, `changelog.${locale}.md`), `## ${version} · 2026-12-20\n\n### ✨ ${category}\n\n- Example\n`);
  }
  const before = 'const FALLBACK_VERSION = "0.0.8";\nconst FALLBACK_PUBLISHED_AT = "2026-01-01T00:00:00Z";\nconst FALLBACK_SIZES: Partial<Record<AssetKey, number>> = {\n};\n';
  writeFileSync(metadata, before);
  const run = (bad = {}) => prepareWebsite({ site, bundle, tag, expectedSha: commit, request: (url, options) => {
    if (options.method !== "HEAD") return request(url, options);
    assert.equal(options.redirect, "manual");
    const asset = release.assets.find(a => url === `${MIRROR_BASE}/${tag}/${a.name}${a.name === "SHA256SUMS" ? "" : "?src=site"}`);
    assert.ok(asset && !asset.name.endsWith(".xml"));
    return asset.name === "SHA256SUMS"
      ? new Response(null, { status: 302, headers: { location: bad.target ?? asset.browser_download_url, "x-plinth-origin": "github-fallback" } })
      : new Response(null, { headers: { "content-length": bad.size ?? asset.size } });
  } });
  return { run, before, metadata, browser, bundle, published };
}

test("website retries only touch generated files and retain newer editor or stable downloads", async t => {
  const stable = siteFixture(t, "0.1.0");
  const beta = siteFixture(t, "0.2.0-beta.1");
  const files = await stable.run();
  assert.equal(files.length, 10);
  for (const locale of ["en", "zh-CN"]) {
    const name = `changelog.${locale}.md`;
    assert.ok(files.includes(`content/${name}`));
    assert.deepEqual(readFileSync(join(stable.browser, "../../content", name)), readFileSync(join(stable.bundle, name)));
  }
  assert.ok(files.includes("src/lib/releases.ts"));
  assert.ok(files.includes("public/wasm/SOURCE.txt"));
  const first = readFileSync(stable.metadata);
  assert.ok(first.includes('FALLBACK_VERSION = "0.1.0"'));
  assert.ok(first.includes('"windows-arm64-zip"'));
  assert.deepEqual(await stable.run(), files);
  assert.deepEqual(readFileSync(stable.metadata), first);
  assert.equal((await beta.run()).length, 7);
  assert.equal(readFileSync(beta.metadata, "utf8"), beta.before);
  assert.ok(readFileSync(join(beta.browser, "SOURCE.txt"), "utf8").includes(commit));
  stable.published.push({ tag_name: "v0.2.0-beta.1", draft: false, prerelease: true });
  writeFileSync(join(stable.browser, "plinth_web.js"), "new editor");
  assert.deepEqual(await stable.run(), ["src/lib/releases.ts", "content/changelog.en.md", "content/changelog.zh-CN.md"]);
  assert.equal(readFileSync(join(stable.browser, "plinth_web.js"), "utf8"), "new editor");
});

test("website fallback and editor stay intact on incomplete or mismatched release notes", async t => {
  const { run, metadata, before, bundle, browser } = siteFixture(t, "0.1.0");
  const zh = join(bundle, "changelog.zh-CN.md");
  writeFileSync(zh, "## 0.0.8 · 2026-12-20\n\n### ✨ 新功能\n\n- Old");
  await assert.rejects(run(), /changelog.zh-CN.md/);
  writeFileSync(zh, readFileSync(join(bundle, "changelog.en.md")));
  await assert.rejects(run(), /unrecognized category/);
  assert.equal(readFileSync(metadata, "utf8"), before);
  assert.ok(!existsSync(join(browser, "SOURCE.txt")));
  assert.ok(!existsSync(join(browser, "../../content/changelog.en.md")));
});

test("a stale Beta job cannot replace a newer site without a SOURCE.txt marker", async t => {
  const { run, metadata, before, browser } = siteFixture(t, "0.2.0-beta.1");
  writeFileSync(metadata, before.replace("0.0.8", "0.2.0"));
  await assert.rejects(run(), /fallback downgrade/);
  assert.ok(!existsSync(join(browser, "SOURCE.txt")));
});

test("bad routes, newer installed editors and incomplete bundles leave the site untouched", async t => {
  const { run, metadata, before, browser, bundle } = siteFixture(t, "0.1.0");
  await assert.rejects(run({ target: "https://example.com/wrong" }), /website download/);
  await assert.rejects(run({ size: "0" }), /website download/);
  const source = join(browser, "SOURCE.txt");
  writeFileSync(source, "Plinth v0.2.0 (GPL-3.0-or-later)");
  await assert.rejects(run(), /editor downgrade/);
  rmSync(source);
  writeFileSync(join(bundle, "NOTICE"), "");
  await assert.rejects(run(), /Empty browser artifact/);
  assert.equal(readFileSync(metadata, "utf8"), before);
  assert.equal(existsSync(join(browser, "plinth_web.js")), false);
});

test("a linked artifact cannot copy unrelated runner files to the website", { skip: process.platform === "win32" }, async t => {
  const { run, metadata, before, browser, bundle } = siteFixture(t, "0.1.0");
  const notice = join(bundle, "NOTICE");
  rmSync(notice);
  symlinkSync(metadata, notice);
  await assert.rejects(run(), /Unexpected website file/);
  assert.equal(readFileSync(metadata, "utf8"), before);
  assert.equal(existsSync(join(browser, "NOTICE")), false);
});

test("generated website files cannot write through symlinks", { skip: process.platform === "win32" }, async t => {
  const { run, metadata, before, browser } = siteFixture(t, "0.1.0");
  symlinkSync(metadata, join(browser, "NOTICE"));
  await assert.rejects(run(), /Unexpected website file/);
  assert.equal(readFileSync(metadata, "utf8"), before);
  assert.equal(existsSync(join(browser, "plinth_web.js")), false);
});

test("a website editor built with site changes keeps their description on the next release", async t => {
  const { run, browser } = siteFixture(t, "0.1.0");
  const source = join(browser, "SOURCE.txt");
  const notes = "\nWebsite changes for v0.0.9, 2026-12-01\nThe website adds a demo workspace.\nSee site-demo/.\n";
  writeFileSync(source, `Plinth v0.0.9 (GPL-3.0-or-later)\nhttps://example.org/old.tar.gz\n${notes}`);
  await run();
  const text = readFileSync(source, "utf8");
  assert.ok(text.startsWith("Plinth v0.1.0 (GPL-3.0-or-later)\n"));
  assert.ok(text.includes(commit));
  assert.ok(text.includes("\nWebsite changes for v0.1.0, 2026-12-20\nThe website adds a demo workspace.\nSee site-demo/.\n"));
  assert.doesNotMatch(text, /old\.tar\.gz|v0\.0\.9/);
  writeFileSync(source, "Plinth v0.0.9 (GPL-3.0-or-later)\nhttps://example.org/old.tar.gz\n");
  await run();
  assert.equal(readFileSync(source, "utf8").split("\n").filter(Boolean).length, 2);
});

test("mirror authenticates only upstream metadata and rejects redirects", async () => {
  const capture = (url, options) => options;
  const request = mirrorRequest("fixture", capture);
  const options = { signal: AbortSignal.timeout(5000) };
  const metadata = await request(api + "/releases/tags/v0.1.3", options);
  assert.equal(metadata.headers.get("authorization"), "Bearer fixture");
  assert.equal(metadata.redirect, "error");
  assert.equal(metadata.signal, options.signal);
  for (const url of [MIRROR_BASE + "/file", "https://github.com/releases/download/file",
    api + "-other/releases", api + "/../other/releases", "https://api.github.com.example.org/"]) {
    assert.equal(await request(url, options), options);
  }
  assert.equal(await mirrorRequest("", capture)(api + "/releases", options), options);
});

test("publisher reads the target bucket and only treats NoSuchKey as absent", t => {
  const directory = mkdtempSync(join(tmpdir(), "r2-read-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const env = { CLOUDFLARE_ACCOUNT_ID: "a".repeat(32), R2_BUCKET: "example" };
  const read = run => readMirrorObject({ tag: "v0.1.3", directory }, { name: "SHA256SUMS" }, run, env);
  const fail = code => () => {
    throw Object.assign(new Error(code), { stderr: Buffer.from(`An error occurred (${code}) when calling the GetObject operation`) });
  };
  assert.equal(read(fail("NoSuchKey")), null);
  for (const code of ["AccessDenied", "NoSuchBucket", "404", "Timeout"]) assert.throws(() => read(fail(code)));
  const bytes = read((command, args) => {
    assert.equal(command, "aws");
    assert.equal(args[1], "get-object");
    assert.equal(args[args.indexOf("--bucket") + 1], "example");
    assert.equal(args[args.indexOf("--key") + 1], "v0.1.3/SHA256SUMS");
    writeFileSync(args.at(-1), "content");
  });
  assert.equal(bytes.toString(), "content");
});

test("only a confirmed challenge allows a size-checked GitHub fallback during website sync", async t => {
  const { tag, request, release } = fixture(t, "0.1.0");
  const check = (marked, wrongSize) => websiteRelease(tag, {
    checkDownloads: true,
    request: (url, options) => {
      if (url.startsWith(MIRROR_BASE)) return new Response(null, {
        status: 403, headers: marked ? { "cf-mitigated": "challenge" } : {},
      });
      const file = release.assets.find(a => a.browser_download_url === url);
      if (!file) return request(url, options);
      assert.equal(options.method, "HEAD");
      return new Response(null, { headers: { "content-length": String(wrongSize ? 0 : file.size) } });
    },
  });
  await assert.rejects(check(false, false), /website download/);
  await assert.rejects(check(true, true), /GitHub download/);
  await check(true, false);
});
