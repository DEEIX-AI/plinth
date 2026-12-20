// Default to a read-only client-side audit. Repairs target exactly one channel.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { BETA_CHANNEL_BASE, githubOnly, PUBLIC_REPOSITORY, STABLE_CHANNEL_BASE, UPDATE_CHANNELS_BRANCH } from "./config.mjs";
import { betaBranchHead, checkSourceLink, shouldMarkLatest, shouldSyncBetaChannel, syncBetaChannel } from "./publish.mjs";
import { checkBytes, download, publicJSON, validateMetadata, withPublished } from "./published.mjs";
import { createMissing, verifyMirror } from "./sync-r2.mjs";
import { pinnedKeys } from "./update-compat.mjs";
import { verificationKey, verifyFeed } from "./update-signing.mjs";
import { compareSemver, isPrerelease, workspaceVersion } from "./version.mjs";

function gh(args, input) {
  return execFileSync("gh", args, { input, encoding: "utf8", timeout: 60_000 });
}

async function releases(request) {
  const list = [];
  for (let page = 1; ; page++) {
    const items = await publicJSON(`releases?per_page=100&page=${page}`, request);
    list.push(...items);
    if (items.length < 100) return list;
  }
}

async function verifyFeeds({ assets, request }, channel, base) {
  const feeds = assets.filter(asset => asset.feed && (channel !== "Beta" || asset.track === "current"));
  for (const asset of feeds) {
    const file = channel === "Beta" ? asset.sourceName : asset.name;
    const bytes = await download(request, `${base}/${file}`, asset.size);
    checkBytes(asset, bytes, channel);
  }
  console.log(`${channel}: verified ${feeds.length} public appcasts`);
}

function checkActiveRelease({ tag, version, assets, sourceSha }, published) {
  const current = published.find((item) => !item.draft && item.tag_name === tag);
  if (!current) throw new Error(`GitHub: ${tag} missing from public releases`);
  const latest = validateMetadata(current, version);
  if (sourceSha) checkSourceLink(current, sourceSha);
  if (latest.some((asset, i) => asset.size !== assets[i].size || asset.digest !== assets[i].digest)) {
    throw new Error(`GitHub: assets for ${tag} changed during verification`);
  }
}

async function checkStable(release, published) {
  const { tag, request, version } = release;
  const latest = await publicJSON("releases/latest", request);
  if (latest.draft || latest.prerelease || !latest.tag_name.startsWith("v")
      || isPrerelease(latest.tag_name.slice(1)) || !shouldMarkLatest(latest.tag_name.slice(1), published)) {
    throw new Error(`Stable: unexpected releases/latest ${latest.tag_name}`);
  }
  if (shouldMarkLatest(version, published)) {
    if (latest.tag_name !== tag) throw new Error(`Stable: expected ${tag}, got ${latest.tag_name}`);
    await verifyFeeds(release, "Stable", STABLE_CHANNEL_BASE);
  } else {
    console.log(`Stable: latest is ${latest.tag_name}, ${tag} does not own this channel`);
  }
}

async function repairBeta(release, run) {
  const { directory, version, assets, request, keys = pinnedKeys } = release;
  const key = verificationKey(keys.current);
  const repository = PUBLIC_REPOSITORY;
  const betaBranchSha = betaBranchHead({ gh: run, repository });
  let changed = !betaBranchSha;
  // Read the exact parent commit. An old CDN response must never trigger a rollback.
  if (betaBranchSha) {
    for (const asset of assets.filter(item => item.feed && item.track === "current")) {
      const base = BETA_CHANNEL_BASE.replace(`/${UPDATE_CHANNELS_BRANCH}/`, `/${betaBranchSha}/`);
      const current = await download(request, `${base}/${asset.sourceName}`, 1024 * 1024, { optional: true });
      if (current?.equals(readFileSync(join(directory, asset.name)))) continue;
      if (current) {
        const versions = [...current.toString().matchAll(/<sparkle:version>([^<]+)<\/sparkle:version>/g)];
        if (!verifyFeed(current, key) || !versions.length || versions.some((match) => compareSemver(match[1], version) >= 0)) {
          throw new Error(`Beta: refusing to replace unknown, conflicting or newer ${asset.name}`);
        }
      }
      changed = true;
    }
  }
  if (!changed) return;
  const current = await releases(request);
  checkActiveRelease(release, current);
  if (!shouldSyncBetaChannel(version, current, { hasBetaBranch: Boolean(betaBranchSha) })) {
    throw new Error(`Beta: ${release.tag} is no longer the active release`);
  }
  // The ref update is a fast-forward from the inspected head. Never force a concurrent writer out.
  syncBetaChannel({ gh: run, repository, directory, version, betaBranchSha, keys });
}

export async function verifyPublished({ tag, version = workspaceVersion(), repair, skipR2, ...source },
  { run = gh, create = createMissing } = {}) {
  if (repair !== undefined && !["beta", "r2"].includes(repair)) throw new Error("--repair must name beta or r2");
  if (repair && githubOnly(version)) throw new Error("GitHub-only releases have no channel or mirror to repair");
  if (repair && skipR2) throw new Error("--skip-r2 only applies to read-only checks");
  await withPublished({ tag, version, ...source }, async (release) => {
    const published = await releases(release.request);
    checkActiveRelease(release, published);
    await checkStable(release, published);
    if (githubOnly(version)) return console.log("GitHub-only release verified. No Beta feed or R2 mirror expected.");
    if (repair === "r2") return verifyMirror(release, { create });
    if (shouldSyncBetaChannel(version, published, { hasBetaBranch: true })) {
      if (repair === "beta") await repairBeta(release, run);
      await verifyFeeds(release, "Beta", BETA_CHANNEL_BASE);
    } else if (repair) {
      throw new Error(`Beta: refusing to roll back to ${tag}`);
    } else {
      console.log(`Beta: ${tag} does not own this channel, skipped`);
    }
    if (repair) return;
    if (skipR2) console.log("R2: skipped by request");
    else await verifyMirror(release);
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values } = parseArgs({ options: {
      tag: { type: "string" }, sha: { type: "string" }, repair: { type: "string" }, "skip-r2": { type: "boolean" }, dir: { type: "string" },
    } });
    await verifyPublished({
      tag: values.tag, expectedSha: values.sha, repair: values.repair, skipR2: values["skip-r2"], expectedDirectory: values.dir,
    });
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
