// Extract release metadata from Cargo.lock and GitHub Release payloads to sync plinth-site.
import { lstatSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { CHANGELOG, extractChangelogSection, validateChangelogSection } from "../common/check-release.mjs";
import { releaseAssets, releasePlatforms } from "../common/collect-assets.mjs";
import { githubOnly, MIRROR_BASE } from "../common/config.mjs";
import { checkActiveRelease, forAssets, githubFallback, latestStable, publicReleases, publishedRelease } from "../distribution/published.mjs";
import { CHECKSUMS_FILE, shouldSyncBetaChannel, sourceArchive } from "../common/publish.mjs";
import { compareSemver, root } from "../common/version.mjs";

// Only the website's display keys differ from the native release plan.
const displayNames = { nsis: "exe", portable: "zip" };

async function checkWebsiteDownloads(tag, assets, request) {
  const downloads = assets.filter(asset => !asset.feed);
  let redirects = 0;
  let challenged = 0;
  await forAssets(downloads, async asset => {
    const query = asset.name === CHECKSUMS_FILE ? "" : "?src=site";
    const url = `${MIRROR_BASE}/${tag}/${asset.name}${query}`;
    const response = await request(url, { method: "HEAD", redirect: "manual", signal: AbortSignal.timeout(30_000) });
    if (response.status === 403 && response.headers.get("cf-mitigated") === "challenge") {
      const origin = await request(asset.url, { method: "HEAD", signal: AbortSignal.timeout(30_000) });
      if (origin.status !== 200 || origin.headers.get("content-length") !== String(asset.size)) {
        throw new Error(`Unexpected GitHub download response for ${asset.name} (HTTP ${origin.status})`);
      }
      challenged++;
    } else if (githubFallback(response, asset.url)) {
      redirects++;
    } else if (response.status !== 200 || response.headers.get("content-length") !== String(asset.size)) {
      throw new Error(`Unexpected website download response for ${asset.name} (HTTP ${response.status})`);
    }
  });
  if (challenged) console.warn(`::warning::${challenged} download routes challenged. GitHub sizes verified, public mirror verification pending.`);
  console.log(`Website ${tag}: ${downloads.length - challenged} routes checked, ${redirects} GitHub redirects`);
}

// Run from the trusted workflow checkout, both before building and before staging.
export async function websiteRelease(tag, { expectedSha, request = fetch, checkDownloads = false } = {}) {
  if (!/^v[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[1-9][0-9]*)?$/.test(tag)) {
    throw new Error(`Invalid website release tag: ${tag}`);
  }
  const version = tag.slice(1);
  if (githubOnly(version)) throw new Error("GitHub-only releases cannot be synced to the website");
  const { release, sourceSha, assets } = await publishedRelease({
    tag, version, expectedSha, requireSource: true, request,
  });
  const published = await publicReleases(request);
  checkActiveRelease({ tag, version, sourceSha, assets }, published);
  const latest = await latestStable(published, request);
  if (!release.prerelease && latest.tag_name !== tag) {
    throw new Error(`Only the latest stable release can update the website fallback: ${tag}`);
  }
  const syncEditor = shouldSyncBetaChannel(version, [...published, latest]);
  if (release.prerelease && !syncEditor) throw new Error(`Website editor release superseded: ${tag}`);
  if (checkDownloads) await checkWebsiteDownloads(tag, assets, request);
  return { release, assets, sourceSha, archive: sourceArchive(sourceSha), syncEditor };
}

const browserFiles = ["plinth_web.js", "plinth_web.d.ts", "plinth_web_bg.wasm", "plinth_web_bg.wasm.d.ts", "LICENSE", "NOTICE"];

// Both checkouts and downloaded artifacts are data. Only use fixed paths and regular files.
function websiteFile(rootDir, file) {
  const base = resolve(rootDir);
  const target = join(base, file);
  for (let dir = dirname(target); ; dir = dirname(dir)) {
    if (!lstatSync(dir).isDirectory()) throw new Error(`Unexpected website directory: ${dir}`);
    if (dir === base) break;
  }
  const entry = lstatSync(target, { throwIfNoEntry: false });
  if (entry && !entry.isFile()) throw new Error(`Unexpected website file: ${file}`);
  return target;
}

export async function prepareWebsite({ site, bundle, tag, expectedSha, request = fetch }) {
  if (!expectedSha) throw new Error("Missing verified website source commit");
  const { release, assets, archive, syncEditor } = await websiteRelease(tag, { expectedSha, request, checkDownloads: true });
  const version = tag.slice(1);
  const files = new Map();
  const metadata = "src/lib/releases.ts";
  const source = readFileSync(websiteFile(site, metadata), "utf8");
  if (release.prerelease) {
    // Older website checkouts have no SOURCE.txt to guard against a delayed Beta run.
    checkFallbackVersion(source, version);
  } else {
    files.set(metadata, updateReleasesTs(source, {
      version, publishedAt: release.published_at, sizes: extractAssetSizes(assets, version),
    }));
    for (const [name, path] of [["changelog.en.md", CHANGELOG.en], ["changelog.zh-CN.md", CHANGELOG.zh]]) {
      const archive = readFileSync(websiteFile(bundle, name), "utf8");
      const section = extractChangelogSection(archive, version);
      if (!section) throw new Error(`Missing ${version} release notes in ${name}`);
      validateChangelogSection(path, version, section);
      files.set(`content/${name}`, archive);
    }
  }
  if (syncEditor) {
    const source = "public/wasm/SOURCE.txt";
    const previous = websiteFile(site, source);
    let notes = "";
    if (lstatSync(previous, { throwIfNoEntry: false })) {
      const text = readFileSync(previous, "utf8");
      const installed = /^Plinth v(\S+) /.exec(text)?.[1];
      if (!installed || compareSemver(installed, version) > 0) throw new Error("Refusing a website editor downgrade");
      notes = websiteNotes(text, tag, release.published_at);
    }
    for (const name of browserFiles) {
      const bytes = readFileSync(websiteFile(bundle, name));
      if (!bytes.length) throw new Error(`Empty browser artifact: ${name}`);
      files.set(`public/wasm/${name}`, bytes);
    }
    files.set(source, `Plinth ${tag} (GPL-3.0-or-later)\n${archive}\n${notes}`);
  }
  const writes = [...files].map(([file, bytes]) => [websiteFile(site, file), bytes]);
  for (const [path, bytes] of writes) writeFileSync(path, bytes);
  return [...files.keys()];
}

// The website may build the editor with its own changes and describe them below the source link.
// Keep that description and move its heading to the new release.
function websiteNotes(text, tag, publishedAt) {
  const notes = text.replace(/\r\n/g, "\n").split("\n").slice(2).join("\n");
  if (!notes.trim()) return "";
  const date = /^\d{4}-\d\d-\d\d/.exec(publishedAt ?? "")?.[0];
  return notes.replace(/^Website changes for v\S+, \d{4}-\d\d-\d\d$/m,
    heading => date ? `Website changes for ${tag}, ${date}` : heading);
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

export function extractAssetSizes(assets, version) {
  const byName = new Map(assets.map(asset => [asset.name, asset.size]));
  if (byName.size !== assets.length) throw new Error("Duplicate release asset");
  const sizes = {};
  function add(key, name) {
    const size = byName.get(name);
    if (!Number.isSafeInteger(size) || size <= 0) throw new Error(`Missing required release asset or invalid size: ${name}`);
    sizes[key] = size;
  }
  for (const platform of releasePlatforms) {
    for (const { directory, name, feed } of releaseAssets(platform, version)) {
      if (feed) continue;
      const key = directory === "dmg" ? platform
        : `${platform.replace(/-x64$/, "")}-${displayNames[directory] ?? directory}`;
      add(key, name);
    }
  }
  add("sha256", CHECKSUMS_FILE);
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
  const lines = Object.keys(sizes).map(key => {
    const prop = /^[a-zA-Z_$][a-zA-Z0-9_$]*$/.test(key) ? key : `"${key}"`;
    return `  ${prop}: ${sizes[key]},`;
  });
  return `const FALLBACK_SIZES: Partial<Record<AssetKey, number>> = {\n${lines.join("\n")}\n};`;
}

function checkFallbackVersion(source, version) {
  const versions = [...source.matchAll(/^const FALLBACK_VERSION = "([^"]*)";$/gm)];
  if (versions.length !== 1 || !/^\d+\.\d+\.\d+$/.test(versions[0][1])) {
    throw new Error("Expected one stable FALLBACK_VERSION in website metadata");
  }
  if (compareSemver(versions[0][1], version) > 0) throw new Error("Refusing a website fallback downgrade");
}

export function updateReleasesTs(source, { version, publishedAt, sizes }) {
  if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) {
    throw new Error(`Expected stable SemVer X.Y.Z version, got: ${version}`);
  }
  checkFallbackVersion(source, version);
  if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(publishedAt) || !Number.isFinite(Date.parse(publishedAt))) {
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values: args } = parseArgs({ options: {
      "wasm-bindgen-version": { type: "boolean" }, lockfile: { type: "string" },
    } });
    if (!args["wasm-bindgen-version"]) throw new Error("Specify --wasm-bindgen-version [--lockfile path]");
    console.log(wasmBindgenVersion(readFileSync(args.lockfile ?? join(root, "Cargo.lock"), "utf8")));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
