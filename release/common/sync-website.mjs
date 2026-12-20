// Extract release metadata from Cargo.lock and GitHub Release payloads to sync plinth-site.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { githubOnly } from "./config.mjs";
import { publicJSON, publishedRelease } from "./published.mjs";
import { sourceArchive } from "./publish.mjs";

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULT_LOCKFILE = join(REPO_ROOT, "Cargo.lock");

const STABLE_TAG_RE = /^v(\d+\.\d+\.\d+)$/;

const ASSET_MATCHERS = [
  ["macos-arm64", (name) => name.endsWith("-macos-arm64.dmg")],
  ["macos-x64", (name) => name.endsWith("-macos-x64.dmg")],
  ["linux-appimage", (name) => name.endsWith("-linux-x64.AppImage")],
  ["linux-deb", (name) => name.endsWith("-linux-x64.deb")],
  ["linux-rpm", (name) => name.endsWith("-linux-x64.rpm")],
  ["linux-arch", (name) => name.endsWith("-x86_64.pkg.tar.zst")],
  ["linux-arm64-appimage", (name) => name.endsWith("-linux-arm64.AppImage")],
  ["linux-arm64-deb", (name) => name.endsWith("-linux-arm64.deb")],
  ["linux-arm64-rpm", (name) => name.endsWith("-linux-arm64.rpm")],
  ["linux-arm64-arch", (name) => name.endsWith("-aarch64.pkg.tar.zst")],
  ["windows-exe", (name) => name.endsWith("-windows-x64-setup.exe")],
  ["windows-msi", (name) => name.endsWith("-windows-x64.msi")],
  ["windows-zip", (name) => name.endsWith("-windows-x64-portable.zip")],
  ["windows-arm64-exe", (name) => name.endsWith("-windows-arm64-setup.exe")],
  ["windows-arm64-msi", (name) => name.endsWith("-windows-arm64.msi")],
  ["windows-arm64-zip", (name) => name.endsWith("-windows-arm64-portable.zip")],
  ["sha256", (name) => name === "SHA256SUMS"],
];

export function isStableReleaseTag(tag) {
  return STABLE_TAG_RE.test(tag);
}

// Run from the trusted workflow checkout, both before building and before staging.
export async function websiteRelease(tag, { expectedSha, request = fetch } = {}) {
  if (!/^v[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[1-9][0-9]*)?$/.test(tag)) {
    throw new Error(`Invalid website release tag: ${tag}`);
  }
  if (githubOnly(tag.slice(1))) throw new Error("GitHub-only releases cannot be synced to the website");
  const { release, sourceSha } = await publishedRelease({
    tag, version: tag.slice(1), expectedSha, requireSource: true, request,
  });
  if (!release.prerelease) {
    const latest = await publicJSON("releases/latest", request);
    if (latest.tag_name !== tag || latest.draft || latest.prerelease) {
      throw new Error(`Only the latest stable release can update the website fallback: ${tag}`);
    }
  }
  return { release, sourceSha, archive: sourceArchive(sourceSha) };
}

export function wasmBindgenVersion(lockfileText) {
  const normalized = lockfileText.replace(/\r\n/g, "\n");
  for (const block of normalized.split("\n[[package]]\n")) {
    if (!/^name\s*=\s*"wasm-bindgen"$/m.test(block)) continue;
    const match = /^version\s*=\s*"([^"]+)"$/m.exec(block);
    if (match?.[1]) return match[1];
  }
  throw new Error('Could not find package "wasm-bindgen" version in Cargo.lock');
}

export function extractAssetSizes(assets) {
  if (!Array.isArray(assets)) {
    throw new Error("Expected release assets array");
  }
  const sizes = {};
  for (const [key, matches] of ASSET_MATCHERS) {
    const asset = assets.find((item) => typeof item?.name === "string" && matches(item.name));
    if (!asset) {
      throw new Error(`Missing required release asset for key "${key}"`);
    }
    if (typeof asset.size !== "number" || !Number.isFinite(asset.size) || asset.size <= 0) {
      throw new Error(`Invalid byte size for release asset "${asset.name}"`);
    }
    sizes[key] = asset.size;
  }
  return sizes;
}

function replaceSingle(text, pattern, replacement, label) {
  const flags = pattern.flags.includes("g") ? pattern.flags : `${pattern.flags}g`;
  const matches = [...text.matchAll(new RegExp(pattern.source, flags))];
  if (matches.length !== 1) {
    throw new Error(`Expected exactly 1 match for ${label}, found ${matches.length}`);
  }
  return text.replace(pattern, replacement);
}

function formatFallbackSizes(sizes) {
  const lines = ASSET_MATCHERS.map(([key]) => {
    const prop = /^[a-zA-Z_$][a-zA-Z0-9_$]*$/.test(key) ? key : `"${key}"`;
    return `  ${prop}: ${sizes[key]},`;
  });
  return `const FALLBACK_SIZES: Partial<Record<AssetKey, number>> = {\n${lines.join("\n")}\n};`;
}

export function updateReleasesTs(source, { version, publishedAt, sizes }) {
  if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) {
    throw new Error(`Expected stable SemVer X.Y.Z version, got: ${version}`);
  }
  if (!publishedAt || typeof publishedAt !== "string") {
    throw new Error(`Invalid publishedAt timestamp: ${publishedAt}`);
  }

  let updated = replaceSingle(
    source,
    /^const FALLBACK_VERSION = "[^"]*";$/m,
    `const FALLBACK_VERSION = "${version}";`,
    "FALLBACK_VERSION",
  );
  updated = replaceSingle(
    updated,
    /^const FALLBACK_PUBLISHED_AT = "[^"]*";$/m,
    `const FALLBACK_PUBLISHED_AT = "${publishedAt}";`,
    "FALLBACK_PUBLISHED_AT",
  );
  updated = replaceSingle(
    updated,
    /^const FALLBACK_SIZES: (?:Partial<Record<AssetKey, number>>|Record<AssetKey, number>) = \{[\s\S]*?\n\};$/m,
    formatFallbackSizes(sizes),
    "FALLBACK_SIZES",
  );
  return updated;
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--wasm-bindgen-version") {
      out.mode = "wasm-bindgen-version";
    } else if (arg === "--lockfile") {
      out.lockfile = argv[++i];
    } else if (arg === "--update-releases-ts") {
      out.mode = "update-releases-ts";
      out.releasesTs = argv[++i];
    } else if (arg === "--tag") {
      out.tag = argv[++i];
    } else if (arg === "--release-json") {
      out.releaseJson = argv[++i];
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return out;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const args = parseArgs(process.argv.slice(2));
    if (args.mode === "wasm-bindgen-version") {
      const lockfilePath = args.lockfile ?? DEFAULT_LOCKFILE;
      const version = wasmBindgenVersion(readFileSync(lockfilePath, "utf8"));
      process.stdout.write(`${version}\n`);
    } else if (args.mode === "update-releases-ts") {
      if (!args.releasesTs || !args.tag || !args.releaseJson) {
        throw new Error(
          "Usage: sync-website.mjs --update-releases-ts <file> --tag <vX.Y.Z> --release-json <path>",
        );
      }
      if (!isStableReleaseTag(args.tag)) {
        throw new Error(`Expected stable tag vX.Y.Z, got: ${args.tag}`);
      }
      const version = args.tag.slice(1);
      const release = JSON.parse(readFileSync(args.releaseJson, "utf8"));
      const publishedAt = release.publishedAt ?? release.published_at;
      const sizes = extractAssetSizes(release.assets);
      const nextContent = updateReleasesTs(readFileSync(args.releasesTs, "utf8"), {
        version,
        publishedAt,
        sizes,
      });
      writeFileSync(args.releasesTs, nextContent);
      console.log(`Updated ${args.releasesTs} fallback metadata for ${args.tag}`);
    } else {
      throw new Error("Specify --wasm-bindgen-version or --update-releases-ts");
    }
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
