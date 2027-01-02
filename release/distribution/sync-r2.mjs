#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { githubOnly, MIRROR_BASE } from "../common/config.mjs";
import { isFrozenTag } from "../common/update-history.mjs";
import { api, checkBytes, download, forAssets, withPublished } from "./published.mjs";
import { workspaceVersion } from "../common/version.mjs";
import { join } from "node:path";

// Both release uploads and manual recovery require an explicit target.
export function mirrorTarget(env = process.env) {
  const account = env.CLOUDFLARE_ACCOUNT_ID?.trim();
  const bucket = env.R2_BUCKET?.trim();
  if (!/^[a-f0-9]{32}$/.test(account ?? "")) throw new Error("Set CLOUDFLARE_ACCOUNT_ID to the R2 account ID");
  if (!/^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/.test(bucket ?? "")) throw new Error("Set R2_BUCKET to a valid bucket name");
  return { account, bucket };
}

const MIME_BY_SUFFIX = [
  [".dmg", "application/x-apple-diskimage"],
  [".AppImage", "application/octet-stream"],
  [".deb", "application/vnd.debian.binary-package"],
  [".rpm", "application/x-rpm"],
  [".pkg.tar.zst", "application/zstd"],
  ["-setup.exe", "application/vnd.microsoft.portable-executable"],
  [".msi", "application/x-msi"],
  ["-portable.zip", "application/zip"],
];

function contentTypeFor(name) {
  if (name === "SHA256SUMS") return "text/plain; charset=utf-8";
  for (const [suffix, mime] of MIME_BY_SUFFIX) {
    if (name.endsWith(suffix)) return mime;
  }
  return null;
}

function metadata(name) {
  const type = contentTypeFor(name);
  if (!type) throw new Error(`R2: unknown asset type ${name}`);
  const cache = name === "SHA256SUMS" ? "public, max-age=300" : "public, max-age=31536000, immutable";
  return { type, cache };
}

// Use S3's conditional create, including when a stale CDN 404 hides an existing key.
export function createMissing({ name, tag, path }, run = execFileSync, env = process.env) {
  const { account, bucket } = mirrorTarget(env);
  const { type, cache } = metadata(name);
  run("aws", [
    "s3api", "put-object", "--region", "auto", "--endpoint-url", `https://${account}.r2.cloudflarestorage.com`,
    "--bucket", bucket, "--key", `${tag}/${name}`, "--body", path,
    "--content-type", type, "--cache-control", cache, "--if-none-match", "*",
  ], { timeout: 120_000 });
}

// Publisher reads use the same bucket as conditional writes. The public CDN
// can challenge a hosted runner and remains an independent delivery check.
export function readMirrorObject({ tag, directory }, asset, run = execFileSync, env = process.env) {
  const { account, bucket } = mirrorTarget(env);
  const path = join(directory, ".r2-" + asset.name);
  try {
    run("aws", [
      "s3api", "get-object", "--region", "auto", "--endpoint-url", `https://${account}.r2.cloudflarestorage.com`,
      "--bucket", bucket, "--key", `${tag}/${asset.name}`, path,
    ], { timeout: 60_000, stdio: "pipe" });
  } catch (error) {
    if (!error.signal && /\(NoSuchKey\) when calling the GetObject operation/.test(String(error.stderr))) return null;
    throw error;
  }
  return readFileSync(path);
}

export async function verifyMirror({ assets, tag, directory, request }, {
  read = (asset) => download(request, `${MIRROR_BASE}/${tag}/${asset.name}`, asset.size, {
    optional: true, redirect: "manual", fallbackUrl: asset.url,
  }),
  create,
} = {}) {
  if (githubOnly(tag.slice(1))) throw new Error("GitHub-only releases cannot be mirrored");
  if (create && isFrozenTag(tag)) throw new Error("Frozen releases are read-only");
  const missing = new Set();
  const files = assets.filter((asset) => !asset.feed);
  // Finish the entire comparison before the first write. Never replace conflicting bytes.
  await forAssets(files, async (asset) => {
    const bytes = await read(asset);
    if (bytes === null) missing.add(asset);
    else checkBytes(asset, bytes, "R2");
  });
  if (missing.size && !create) throw new Error(`R2: missing ${[...missing].map((a) => a.name).join(", ")}`);
  for (const asset of files) {
    if (!missing.has(asset)) continue;
    const path = join(directory, asset.name);
    checkBytes(asset, readFileSync(path), "Verified download");
    await create({ tag, name: asset.name, path });
    const bytes = await read(asset);
    if (bytes === null) throw new Error(`R2: ${asset.name} still missing after upload`);
    checkBytes(asset, bytes, "R2");
  }
  console.log(`R2 ${tag}: verified ${files.length} files, created ${missing.size}`);
}

// CI must not silently fall back to a runner profile. Manual recovery may use AWS_PROFILE.
export function requireMirrorCredentials(env = process.env) {
  mirrorTarget(env);
  if (!env.AWS_ACCESS_KEY_ID?.trim() || !env.AWS_SECRET_ACCESS_KEY?.trim()) {
    throw new Error("Set both R2_ACCESS_KEY_ID and R2_SECRET_ACCESS_KEY in the release environment");
  }
}

// Keep the credential out of download, mirror and redirected requests.
export function mirrorRequest(token, request = fetch) {
  return (url, options) => {
    const target = new URL(url);
    if (!token || !target.href.startsWith(api + "/")) return request(url, options);
    const headers = new Headers(options?.headers);
    headers.set("authorization", "Bearer " + token);
    return request(url, { ...options, headers, redirect: "error" });
  };
}

async function main() {
  const { values: { tag, dir } } = parseArgs({ options: { tag: { type: "string" }, dir: { type: "string" } } });
  if (!tag || !dir) throw new Error("Usage: node release/distribution/sync-r2.mjs --tag <tag> --dir <dir>");
  if (githubOnly(tag.slice(1))) throw new Error("GitHub-only releases cannot be mirrored");
  requireMirrorCredentials();
  await withPublished({
    request: mirrorRequest(process.env.GITHUB_API_TOKEN),
    version: workspaceVersion(), tag, expectedSha: process.env.SOURCE_SHA, expectedDirectory: dir,
  }, release => verifyMirror(release, {
    read: asset => readMirrorObject(release, asset),
    create: createMissing,
  }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => { console.error(error.message); process.exitCode = 1; });
}
