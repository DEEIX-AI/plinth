import assert from "node:assert/strict";
import { createHash, generateKeyPairSync } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { releaseAssets, releasePlatforms } from "./collect-assets.mjs";
import { BETA_CHANNEL_BASE, MIRROR_BASE, STABLE_CHANNEL_BASE, releaseAssetUrl } from "./config.mjs";
import { api } from "./published.mjs";
import { betaBranchHead, existingDraft, formatChecksums } from "./publish.mjs";
import { signUpdates } from "./sign-updates.mjs";
import { createMissing } from "./sync-r2.mjs";
import { verifyPublished } from "./verify-published.mjs";

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const head = "1".repeat(40);
const refs = [{ ref: "refs/heads/update-channels", object: { sha: head } }];
const noWrites = { run: () => assert.fail("unexpected gh call"), create: () => assert.fail("unexpected R2 write") };

function fixture(t, version = "0.1.0-beta.7") {
  const tag = `v${version}`;
  const directory = mkdtempSync(join(tmpdir(), "plinth-test-release-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const files = new Map();
  for (const platform of releasePlatforms) {
    const specs = releaseAssets(platform, version);
    for (const asset of specs.filter((a) => !a.feed)) {
      mkdirSync(join(directory, asset.directory), { recursive: true });
      writeFileSync(join(directory, asset.directory, asset.name), asset.name);
      files.set(asset.name, Buffer.from(asset.name));
    }
    const feed = signUpdates({ platform, version, bundle: directory, key: privateKey });
    files.set(specs.find((a) => a.feed).name, Buffer.from(feed));
  }
  files.set("SHA256SUMS", Buffer.from(formatChecksums([...files].map(([name, bytes]) => ({ name, sha256: sha256(bytes) })))));
  const release = { tag_name: tag, draft: false, prerelease: version.includes("-"), assets: [] };
  const latest = release.prerelease ? { tag_name: "v0.0.11", draft: false, prerelease: false } : release;
  const published = release.prerelease ? [release, latest] : [release];
  const urls = new Map();
  for (const [name, bytes] of files) {
    const url = releaseAssetUrl(version, name);
    release.assets.push({ name, state: "uploaded", size: bytes.length, digest: `sha256:${sha256(bytes)}`, browser_download_url: url });
    urls.set(url, bytes);
    if (name.startsWith("appcast")) {
      for (const base of [STABLE_CHANNEL_BASE, BETA_CHANNEL_BASE, BETA_CHANNEL_BASE.replace("update-channels", head)]) {
        urls.set(`${base}/${name}`, bytes);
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
    verifyPublished({ version, tag, key: publicKey, request, ...overrides }, writers);
  return { check, release, published, urls, files, tag };
}

test("read-only audit checks client URLs, stable Arch packages and the active Beta feeds", async (t) => {
  for (const version of ["0.1.0-beta.7", "0.1.0"]) {
    const { check, urls, release, files } = fixture(t, version);
    assert.equal(files.size, release.prerelease ? 21 : 23);
    await check();
    urls.set(`${release.prerelease ? BETA_CHANNEL_BASE : STABLE_CHANNEL_BASE}/appcast-linux.xml`, Buffer.from("old"));
    await assert.rejects(check(), release.prerelease ? /Beta: length/ : /Stable: length/);
  }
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
  const { check, urls, published, tag } = fixture(t);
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
  urls.set(url, Buffer.from("<sparkle:version>0.1.0-beta.6</sparkle:version>"));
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
      assert.equal(args[args.indexOf("--if-none-match") + 1], "*");
      assert.equal(args[args.indexOf("--key") + 1], `${tag}/${first}`);
    });
    urls.set(url, readFileSync(item.path));
  } });
  assert.equal(paths.length, 1);
  assert.equal(existsSync(paths[0]), false);
  await check({ repair: "r2" });
});
