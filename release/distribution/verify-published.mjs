// Default to a read-only client-side audit. Repairs target exactly one channel.
import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { carriesMigration, frozenFile, FROZEN_BETA, FROZEN_STABLE, isFrozenTag, usesDownloadMirror } from "../common/update-history.mjs";
import { pinnedKeys, requireUnified, betaBase, betaBaseAt, githubOnly, MIRROR_BASE, PUBLIC_REPOSITORY, STABLE_CHANNEL_BASE } from "../common/config.mjs";
import { betaBranchHead, shouldMarkLatest, shouldSyncBetaChannel, syncBetaChannel } from "../common/publish.mjs";
import { checkActiveRelease, checkBytes, download, latestStable, publicReleases, withPublished } from "./published.mjs";
import { createMissing, mirrorRequest, verifyMirror } from "./sync-r2.mjs";
import { verificationKey, verifyFeed } from "../common/sign-updates.mjs";
import { compareSemver, workspaceVersion } from "../common/version.mjs";

function gh(args, input) {
  return execFileSync("gh", args, { input, encoding: "utf8", timeout: 60_000 });
}

async function verifyFeeds({ assets, request }, channel, base) {
  const feeds = assets.filter(asset => asset.feed && (channel !== "Beta" || asset.track !== "legacy"));
  for (const asset of feeds) {
    const file = channel === "Beta" ? asset.sourceName : asset.name;
    const bytes = await download(request, `${base}/${file}`, asset.size);
    checkBytes(asset, bytes, channel);
  }
  console.log(`${channel}: verified ${feeds.length} public appcasts`);
}

// A redirect would hide a missing download-host route from the audit.
async function verifyFeedMirror({ assets, request }, channel, pending) {
  for (const asset of assets.filter(item => item.feed && item.track === "unified")) {
    const url = `${MIRROR_BASE}/${channel}/${asset.sourceName}`;
    const bytes = await download(request, url, asset.size, {
      redirect: "manual", allowChallenge: Boolean(pending),
    });
    if (bytes === null) {
      pending.push(url);
      continue;
    }
    checkBytes(asset, bytes, `Feed mirror (${channel})`);
  }
}

function reportPendingFeeds(urls) {
  const message = "Cloudflare challenged the following feed routes. Verify them on the release workstation.";
  console.warn(`::warning::${message} ${urls.join(", ")}`);
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### Pending feed checks\n\n${message}\n\n- ${urls.join("\n- ")}\n`);
  }
}

async function checkStable(release, published) {
  const { tag, request, version } = release;
  const latest = await latestStable(published, request);
  if (shouldMarkLatest(version, published)) {
    if (latest.tag_name !== tag) throw new Error(`Stable: expected ${tag}, got ${latest.tag_name}`);
    await verifyFeeds(release, "Stable", STABLE_CHANNEL_BASE);
  } else if (version === FROZEN_STABLE) {
    // The archive stays intact when latest starts serving the migration at the same URLs.
    const owner = latest.tag_name.slice(1);
    if (!carriesMigration(owner)) return verifyFeeds(release, "Stable", STABLE_CHANNEL_BASE);
    for (const { name } of release.assets.filter(asset => asset.feed)) {
      const expected = readFileSync(frozenFile(name, owner));
      const bytes = await download(request, `${STABLE_CHANNEL_BASE}/${name}`, expected.length);
      if (!bytes.equals(expected) || !verifyFeed(bytes, verificationKey(pinnedKeys.legacy))) {
        throw new Error(`Stable: invalid migration feed ${name}`);
      }
    }
    console.log("Stable: verified the active A migration feeds");
  } else {
    console.log(`Stable: latest is ${latest.tag_name}, ${tag} does not own this channel`);
  }
}

async function repairBeta(release, run) {
  const { directory, version, assets, request, keys = pinnedKeys } = release;
  const key = verificationKey(keys.unified);
  const repository = PUBLIC_REPOSITORY;
  const betaBranchSha = betaBranchHead({ gh: run, repository, version });
  let changed = !betaBranchSha;
  // Read the exact parent commit. An old CDN response must never trigger a rollback.
  if (betaBranchSha) {
    const base = betaBaseAt(betaBranchSha);
    for (const asset of assets.filter(item => item.feed && item.track === "unified")) {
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
  const current = await publicReleases(request);
  checkActiveRelease(release, current);
  if (!shouldSyncBetaChannel(version, current)) {
    throw new Error(`Beta: ${release.tag} is no longer the active release`);
  }
  // The ref update is a fast-forward from the inspected head. Never force a concurrent writer out.
  syncBetaChannel({ gh: run, repository, directory, version, betaBranchSha, keys });
}

export async function verifyPublished({ tag, version, repair, skipR2, ...source },
  { run = gh, create = createMissing, waitForCache, reportChallenges } = {}) {
  // Only the two frozen entries can be audited independently of the release checkout.
  const archive = isFrozenTag(tag)
    && repair === undefined && source.expectedSha === undefined && source.expectedDirectory === undefined;
  version ??= archive ? tag.slice(1) : workspaceVersion();
  if (repair !== undefined && !["beta", "r2"].includes(repair)) throw new Error("--repair must name beta or r2");
  if (repair && githubOnly(version)) throw new Error("GitHub-only releases have no channel or mirror to repair");
  if (repair === "beta") requireUnified(version);
  if (repair && skipR2) throw new Error("--skip-r2 only applies to read-only checks");
  await withPublished({ tag, version, ...source }, async (release) => {
    const published = await publicReleases(release.request);
    checkActiveRelease(release, published);
    await checkStable(release, published);
    if (githubOnly(version)) return console.log("GitHub-only release verified. No Beta feed or R2 mirror expected.");
    if (repair === "r2") return verifyMirror(release, { create });
    // B remains independently auditable after C has taken over new releases.
    if (version === FROZEN_BETA || shouldSyncBetaChannel(version, published)) {
      if (repair === "beta") await repairBeta(release, run);
      await verifyFeeds(release, "Beta", betaBase(version));
    } else if (repair) {
      throw new Error(`Beta: refusing to roll back to ${tag}`);
    } else {
      console.log(`Beta: ${tag} does not own this channel, skipped`);
    }
    if (repair) return;
    if (usesDownloadMirror(version)) {
      const checkFeeds = async pending => {
        if (shouldMarkLatest(version, published)) await verifyFeedMirror(release, "stable", pending);
        if (shouldSyncBetaChannel(version, published)) await verifyFeedMirror(release, "beta", pending);
      };
      const pending = reportChallenges ? [] : undefined;
      try {
        await checkFeeds(pending);
      } catch (error) {
        if (!waitForCache) throw error;
        console.warn("Checking the download host again after the 60-second feed cache expires");
        await waitForCache();
        // Require fresh bytes on retry. A challenge cannot clear an earlier failure.
        if (pending) pending.length = 0;
        await checkFeeds();
      }
      if (pending?.length) reportChallenges(pending);
      else console.log("Verified active appcasts on the download host");
    }
    if (skipR2) return console.log("R2: skipped by request");
    await verifyMirror(release);
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values } = parseArgs({ options: {
      tag: { type: "string" }, sha: { type: "string" }, repair: { type: "string" }, "skip-r2": { type: "boolean" },
      "report-feed-challenges": { type: "boolean" }, dir: { type: "string" },
    } });
    await verifyPublished({
      request: mirrorRequest(process.env.GITHUB_API_TOKEN),
      tag: values.tag, expectedSha: values.sha, repair: values.repair, skipR2: values["skip-r2"], expectedDirectory: values.dir,
    }, {
      waitForCache: () => sleep(65_000),
      reportChallenges: values["report-feed-challenges"] ? reportPendingFeeds : undefined,
    });
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
