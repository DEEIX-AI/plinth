// Re-read public bytes into a private temporary directory. No release uploads or draft edits here.
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { allReleaseAssets } from "../common/collect-assets.mjs";
import { PUBLIC_REPOSITORY, releaseAssetUrl } from "../common/config.mjs";
import { CHECKSUMS_FILE, checkSourceLink, inspectRelease, shouldMarkLatest, tagCommitPath } from "../common/publish.mjs";
import { predatesSourceLink } from "../common/update-history.mjs";
import { isPrerelease } from "../common/version.mjs";

export const api = `https://api.github.com/repos/${PUBLIC_REPOSITORY}`;

export async function publicJSON(path, request) {
  try {
    const response = await request(`${api}/${path}`, { signal: AbortSignal.timeout(30_000) });
    if (response.status !== 200) throw new Error(`HTTP ${response.status}`);
    return await response.json();
  } catch (error) {
    throw new Error(`GitHub ${path}: ${error.message}`, { cause: error });
  }
}

export async function publicReleases(request) {
  const list = [];
  for (let page = 1; ; page++) {
    const items = await publicJSON(`releases?per_page=100&page=${page}`, request);
    list.push(...items);
    if (items.length < 100) return list;
  }
}

export async function latestStable(published, request) {
  const latest = await publicJSON("releases/latest", request);
  if (latest.draft !== false || latest.prerelease !== false || !latest.tag_name?.startsWith("v")
      || isPrerelease(latest.tag_name.slice(1)) || !shouldMarkLatest(latest.tag_name.slice(1), published)) {
    throw new Error(`Stable: unexpected releases/latest ${latest.tag_name}`);
  }
  return latest;
}

// Bound parallel downloads and wait for all writers before removing the temporary directory.
export async function forAssets(assets, visit) {
  for (let start = 0; start < assets.length; start += 3) {
    const batch = await Promise.allSettled(assets.slice(start, start + 3).map(visit));
    const failure = batch.find((item) => item.status === "rejected");
    if (failure) throw failure.reason;
  }
}

// The website worker can serve a missing object by redirecting to its exact GitHub asset.
export function githubFallback(response, target) {
  return response.status === 302 && response.headers.get("x-plinth-origin") === "github-fallback"
    && response.headers.get("location") === target;
}

export function isCloudflareChallenge(response) {
  return response.status === 403 && response.headers.get("cf-mitigated") === "challenge";
}

// A 403, a timeout, and invalid bytes are never "missing".
export async function download(request, url, limit, options = {}) {
  try {
    return await readDownload(request, url, limit, options);
  } catch (error) {
    throw new Error(`${url}: ${error.message}`, { cause: error });
  }
}

async function readDownload(request, url, limit, { optional, fallbackUrl, allowChallenge, ...options }) {
  const response = await request(url, { signal: AbortSignal.timeout(120_000), ...options });
  if (allowChallenge && isCloudflareChallenge(response)) {
    await response.body?.cancel();
    return null;
  }
  if (optional && (response.status === 404 || (fallbackUrl && githubFallback(response, fallbackUrl)))) {
    await response.body?.cancel();
    return null;
  }
  if (response.status !== 200) throw new Error(`HTTP ${response.status}`);
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    if (size > limit) throw new Error(`exceeds ${limit} bytes`);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks, size);
}

export function validateMetadata(release, version) {
  const tag = `v${version}`;
  if (release.tag_name !== tag || release.draft !== false || release.prerelease !== isPrerelease(version)) {
    throw new Error(`GitHub: expected published ${tag} on the correct channel`);
  }
  const specs = allReleaseAssets(version);
  specs.push({ name: CHECKSUMS_FILE, feed: false });
  if (release.assets.length !== specs.length) throw new Error(`GitHub: unexpected asset count for ${tag}`);
  return specs.map(({ name, feed, sourceName, track }) => {
    const asset = release.assets.find((item) => item.name === name);
    const url = releaseAssetUrl(version, name);
    if (!asset || asset.state !== "uploaded" || asset.browser_download_url !== url
        || !Number.isSafeInteger(asset.size) || asset.size < 1 || asset.size > 512 * 1024 * 1024
        || !/^sha256:[a-f0-9]{64}$/.test(asset.digest)) {
      throw new Error(`GitHub: missing or invalid asset ${name}`);
    }
    return { name, feed, sourceName, track, url, size: asset.size, digest: asset.digest };
  });
}

export function checkBytes(asset, bytes, layer) {
  if (bytes.length !== asset.size || `sha256:${createHash("sha256").update(bytes).digest("hex")}` !== asset.digest) {
    throw new Error(`${layer}: length or SHA-256 mismatch for ${asset.name}`);
  }
}

export async function publishedRelease({ tag, version, request = fetch, expectedSha, requireSource = false }) {
  if (tag !== `v${version}`) throw new Error(`Expected v${version} from VERSION, got ${tag}`);
  const release = await publicJSON(`releases/tags/${encodeURIComponent(tag)}`, request);
  const assets = validateMetadata(release, version);
  if (!requireSource && expectedSha === undefined && predatesSourceLink(version)) return { release, assets };
  const { sha } = await publicJSON(tagCommitPath(tag), request);
  if (expectedSha !== undefined && sha !== expectedSha) {
    throw new Error(`GitHub: ${tag} does not match the approved source commit`);
  }
  checkSourceLink(release, sha);
  return { release, assets, sourceSha: sha };
}

export function checkActiveRelease({ tag, version, assets, sourceSha }, published) {
  const current = published.find((item) => !item.draft && item.tag_name === tag);
  if (!current) throw new Error(`GitHub: ${tag} missing from public releases`);
  const latest = validateMetadata(current, version);
  if (sourceSha) checkSourceLink(current, sourceSha);
  if (latest.some((asset, i) => asset.size !== assets[i].size || asset.digest !== assets[i].digest)) {
    throw new Error(`GitHub: assets for ${tag} changed during verification`);
  }
}

export async function withPublished({ tag, version, request = fetch, expectedDirectory, keys, expectedSha }, action) {
  const { assets, sourceSha } = await publishedRelease({ tag, version, request, expectedSha });
  const directory = mkdtempSync(join(tmpdir(), "plinth-published-"));
  try {
    await forAssets(assets, async (asset) => {
      const bytes = await download(request, asset.url, asset.size);
      checkBytes(asset, bytes, "GitHub");
      if (expectedDirectory) checkBytes(asset, readFileSync(join(expectedDirectory, asset.name)), "Build");
      writeFileSync(join(directory, asset.name), bytes, { flag: "wx", mode: 0o600 });
    });
    const { checksums } = await inspectRelease({ tag, version, directory }, keys);
    if (!checksums.equals(readFileSync(join(directory, CHECKSUMS_FILE)))) {
      throw new Error("GitHub: SHA256SUMS differs from the verified downloads");
    }
    const sums = assets.find((asset) => asset.name === CHECKSUMS_FILE);
    console.log(`GitHub ${tag}: ${assets.length} downloads, update signatures and SHA256SUMS verified (${sums.digest})`);
    return await action({ tag, version, assets, directory, request, keys, sourceSha });
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}
