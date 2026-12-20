#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { githubOnly, MIRROR_BASE } from "../common/config.mjs";
import { checkBytes, download, forAssets, withPublished } from "./published.mjs";
import { workspaceVersion } from "../common/version.mjs";
import { join } from "node:path";

// The API upload and the S3 recovery path must resolve the same explicit target.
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

// Recovery uses S3's conditional create, including when a stale CDN 404 hides an existing key.
export function createMissing({ name, tag, path }, run = execFileSync, env = process.env) {
  const { account, bucket } = mirrorTarget(env);
  const { type, cache } = metadata(name);
  run("aws", [
    "s3api", "put-object", "--region", "auto", "--endpoint-url", `https://${account}.r2.cloudflarestorage.com`,
    "--bucket", bucket, "--key", `${tag}/${name}`, "--body", path,
    "--content-type", type, "--cache-control", cache, "--if-none-match", "*",
  ], { timeout: 120_000 });
}

export async function verifyMirror({ assets, tag, directory, request }, {
  read = (asset) => download(request, `${MIRROR_BASE}/${tag}/${asset.name}`, asset.size, {
    optional: true, redirect: "manual", fallbackUrl: asset.url,
  }),
  create,
} = {}) {
  if (githubOnly(tag.slice(1))) throw new Error("GitHub-only releases cannot be mirrored");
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

// The initial workflow upload keeps its existing Cloudflare token. Use the authenticated
// origin for existence checks so a cached public 404 cannot trigger a replacement.
async function main() {
  const { values: { tag, dir } } = parseArgs({ options: { tag: { type: "string" }, dir: { type: "string" } } });
  if (!tag || !dir) throw new Error("Usage: node release/distribution/sync-r2.mjs --tag <tag> --dir <dir>");
  if (githubOnly(tag.slice(1))) throw new Error("GitHub-only releases cannot be mirrored");
  const token = process.env.CLOUDFLARE_API_TOKEN?.trim();
  if (!token) {
    console.log("CLOUDFLARE_API_TOKEN is not set; skipping Cloudflare R2 release sync.");
    return;
  }
  const version = workspaceVersion();
  const { account, bucket } = mirrorTarget();
  const url = (name) => `https://api.cloudflare.com/client/v4/accounts/${account}/r2/buckets/${bucket}/objects/${encodeURIComponent(tag)}/${encodeURIComponent(name)}`;
  const headers = { Authorization: `Bearer ${token}` };
  await withPublished({ version, tag, expectedSha: process.env.SOURCE_SHA, expectedDirectory: dir }, (release) => verifyMirror(release, {
    read: (asset) => download(fetch, url(asset.name), asset.size, { headers, optional: true, redirect: "error" }),
    async create({ name, path }) {
      const { type, cache } = metadata(name);
      const response = await fetch(url(name), {
        method: "PUT", redirect: "error", signal: AbortSignal.timeout(120_000),
        headers: { ...headers, "Content-Type": type, "Cache-Control": cache, "If-None-Match": "*" },
        body: readFileSync(path),
      });
      if (!response.ok) throw new Error(`R2: failed uploading ${name}: HTTP ${response.status}`);
    },
  }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => { console.error(error.message); process.exitCode = 1; });
}
