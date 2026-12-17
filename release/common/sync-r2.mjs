#!/usr/bin/env node
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const DEFAULT_ACCOUNT_ID = "664554cbfd3ee14f04d0628163c80883";
const DEFAULT_BUCKET = "plinth-releases";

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

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--tag" && i + 1 < argv.length) {
      out.tag = argv[++i];
    } else if (arg === "--dir" && i + 1 < argv.length) {
      out.dir = argv[++i];
    }
  }
  return out;
}

async function main() {
  const { tag, dir } = parseArgs(process.argv.slice(2));
  if (!tag || !dir) {
    console.error("Usage: node release/common/sync-r2.mjs --tag <tag> --dir <dir>");
    process.exit(1);
  }

  const token = process.env.CLOUDFLARE_API_TOKEN?.trim();
  if (!token) {
    console.log("CLOUDFLARE_API_TOKEN is not set; skipping Cloudflare R2 release sync.");
    return;
  }

  const accountId = process.env.CLOUDFLARE_ACCOUNT_ID?.trim() || DEFAULT_ACCOUNT_ID;
  const bucket = process.env.R2_BUCKET?.trim() || DEFAULT_BUCKET;
  const files = readdirSync(dir).sort();

  for (const name of files) {
    if (name.startsWith("appcast-")) continue;
    const contentType = contentTypeFor(name);
    if (!contentType) {
      console.log(`Skipping ${name}`);
      continue;
    }

    const key = `${tag}/${name}`;
    const body = readFileSync(join(dir, name));
    const cacheControl =
      name === "SHA256SUMS"
        ? "public, max-age=300"
        : "public, max-age=31536000, immutable";
    const url = `https://api.cloudflare.com/client/v4/accounts/${accountId}/r2/buckets/${bucket}/objects/${encodeURIComponent(tag)}/${encodeURIComponent(name)}`;

    console.log(`Uploading ${key} (${body.length} bytes, ${contentType}) -> r2://${bucket}/${key}`);
    const response = await fetch(url, {
      method: "PUT",
      headers: {
        Authorization: `Bearer ${token}`,
        "Content-Type": contentType,
        "Cache-Control": cacheControl,
      },
      body,
    });

    if (!response.ok) {
      const text = await response.text();
      throw new Error(`Failed uploading ${key}: HTTP ${response.status} ${text}`);
    }
  }

  console.log(`Synced ${tag} release assets to Cloudflare R2 bucket ${bucket}.`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
