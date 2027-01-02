// Release build inputs: update channel and public key, signing thumbprint, and MSI version.
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { usesDownloadMirror } from "./update-history.mjs";
import { isPrerelease, parseSemver, workspaceVersion } from "./version.mjs";

// A and B describe archived releases. Only C is available to new builds.
export const pinnedKeys = Object.freeze({
  legacy: "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=",
  current: "PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=",
  unified: "3ZWAp++Np9Qj5apzpxY0nh2DL6SgGGo65rxg5t5tJeg=",
});

function releaseVersion(version) {
  const parsed = parseSemver(version);
  if (parsed.build) throw new Error("Release tags and update channels do not support build metadata");
  return parsed;
}

export function signingGroup(version) {
  releaseVersion(version);
  if (version === "0.1.0-beta.1") throw new Error("Unverified signing history for beta.1");
  if (/^0\.0\.\d+$|^0\.1\.0-beta\.[23]$/.test(version)) return "legacy";
  if (/^0\.1\.0-beta\.[4-7]$/.test(version)) return "current";
  return "unified";
}

export function requireUnified(version) {
  if (signingGroup(version) !== "unified") throw new Error("Historical signing groups are read-only");
}

// Keep this distribution decision with the release history. A later audit or
// recovery must not promote a manual download into an automatic update.
export function githubOnly(version) {
  return version === "0.1.0-rc.1";
}

export function msiVersion(version) {
  const { major, minor, patch, prerelease } = releaseVersion(version);
  if (major > 255 || minor > 255 || patch > 65535) throw new Error(`${version} exceeds the MSI limits (255.255.65535)`);
  const core = `${major}.${minor}.${patch}`;
  if (!prerelease.length) return core;
  const revision = prerelease.findLast(part => typeof part === "number") ?? 0;
  if (revision > 65535) throw new Error(`${version}: prerelease number exceeds 65535`);
  return `${core}.${revision}`;
}

export const PUBLIC_REPOSITORY = "DEEIX-AI/plinth";
export const MIRROR_BASE = "https://dl.plinthwrite.com";
const releases = `https://github.com/${PUBLIC_REPOSITORY}/releases`;

// Only the active Beta branch accepts writes. Old clients still read the frozen branch or tag.
export const ACTIVE_BETA_BRANCH = "update-channels-c";
const FROZEN_BETA_BRANCH = "update-channels";
export const STABLE_CHANNEL_BASE = `${releases}/latest/download`;
export const betaBranch = version => signingGroup(version) === "unified" ? ACTIVE_BETA_BRANCH : FROZEN_BETA_BRANCH;
export const betaBaseAt = ref => `https://raw.githubusercontent.com/${PUBLIC_REPOSITORY}/${ref}/beta`;
export const FROZEN_BETA_BASE = betaBaseAt(FROZEN_BETA_BRANCH);

// Historical addresses describe installed clients. An identical verification key
// cannot redirect a client that still polls a retired repository.
const stableBase = version => /^0\.0\.[1-5]$/.test(version)
  ? "https://github.com/Loosand/plinth/releases/latest/download" : STABLE_CHANNEL_BASE;
export const betaBase = version => ["0.0.8", "0.1.0-beta.2"].includes(version)
  ? `${releases}/download/beta` : betaBaseAt(betaBranch(version));
export const channelOf = (version) => isPrerelease(version) ? "beta" : "stable";
export const channelBase = version => usesDownloadMirror(version)
  ? `${MIRROR_BASE}/${channelOf(version)}`
  : isPrerelease(version) ? betaBase(version) : stableBase(version);

export function updateChannels(version) {
  const track = signingGroup(version);
  if (usesDownloadMirror(version)) {
    const stable = `stable=${MIRROR_BASE}/stable stable-github=${STABLE_CHANNEL_BASE}/unified-{feed}`;
    const beta = `beta=${MIRROR_BASE}/beta beta-github=${betaBaseAt(ACTIVE_BETA_BRANCH)}`;
    return isPrerelease(version) ? `${beta} ${stable}` : `${stable} ${beta}`;
  }
  const stable = `stable=${stableBase(version)}${track === "unified" ? "/unified-{feed}" : ""}`;
  if (track === "legacy" && !isPrerelease(version) && version !== "0.0.8") return stable;
  const beta = `beta=${betaBase(version)}`;
  return isPrerelease(version) ? `${beta} ${stable}` : `${stable} ${beta}`;
}

export const releaseAssetUrl = (version, name) => `${releases}/download/${encodeURIComponent(`v${version}`)}/${encodeURIComponent(name)}`;

// Only the appcast enclosure changes. GitHub metadata, source links and mirror
// recovery still refer to the original release asset.
export const updateAssetUrl = (version, name) => usesDownloadMirror(version)
  ? `${MIRROR_BASE}/v${encodeURIComponent(version)}/${encodeURIComponent(name)}`
  : releaseAssetUrl(version, name);

function releaseConfig({ version, thumbprint }) {
  requireUnified(version);
  if (thumbprint && !/^[0-9A-Fa-f]{40}$/.test(thumbprint)) throw new Error("--thumbprint must be a 40-digit SHA-1 certificate thumbprint");
  return {
    version, channel: channelOf(version), productName: "plinth", identifier: "io.github.loosand.plinth",
    msiVersion: msiVersion(version), certificateThumbprint: thumbprint?.toUpperCase() ?? "",
    updateChannels: updateChannels(version), updatePublicKey: pinnedKeys.unified,
  };
}

// Check what is actually embedded, independently of the environment used for signing.
export function verifyBuild({ version, bytes, arch }) {
  requireUnified(version);
  const channels = updateChannels(version);
  if (!arch) {
    const obsolete = [pinnedKeys.legacy, pinnedKeys.current, FROZEN_BETA_BASE, "current-{feed}", "stable-legacy="];
    if (!bytes.includes(channels) || !bytes.includes(pinnedKeys.unified) || obsolete.some(value => bytes.includes(value))) {
      throw new Error("Unexpected update configuration in packaged executable");
    }
    return;
  }
  if (!["arm64", "x86_64"].includes(arch)) throw new Error("Invalid macOS architecture");
  const file = `appcast-macos-${arch}.xml`;
  const feeds = channels.split(" ").map(pair => {
    const [name, base] = pair.split("=");
    return { beta: name === "beta" || name === "beta-github", url: base.includes("{feed}") ? base.replace("{feed}", file) : `${base}/${file}` };
  });
  const plist = JSON.parse(bytes);
  const expected = {
    CFBundleIdentifier: "io.github.loosand.plinth",
    CFBundleShortVersionString: version, CFBundleVersion: version,
    SUPublicEDKey: pinnedKeys.unified, SURequireSignedFeed: true, SUVerifyUpdateBeforeExtraction: true,
    SUFeedURL: feeds[0].url,
    PlinthUpdateFeeds: feeds.filter(feed => !feed.beta).map(feed => feed.url),
    PlinthUpdateBetaFeeds: feeds.some(feed => feed.beta) ? feeds.filter(feed => feed.beta).map(feed => feed.url) : undefined,
  };
  for (const [field, value] of Object.entries(expected)) {
    if (JSON.stringify(plist[field]) !== JSON.stringify(value)) throw new Error(`Unexpected ${field} in DMG`);
  }
}

function main() {
  const { values: { thumbprint, output, verify, arch } } = parseArgs({ options: {
    thumbprint: { type: "string" }, output: { type: "string" }, verify: { type: "string" }, arch: { type: "string" },
  } });
  const version = workspaceVersion();
  if (verify) {
    if (output || thumbprint) throw new Error("--verify cannot generate build configuration");
    return verifyBuild({ version, bytes: readFileSync(verify === "-" ? 0 : verify), arch });
  }
  if (arch) throw new Error("--arch requires --verify");
  const config = releaseConfig({ version, thumbprint });
  if (output) writeFileSync(output, `${JSON.stringify(config)}\n`);
  else process.stdout.write(`${JSON.stringify(config)}\n`);
  if (process.env.GITHUB_ENV) {
    appendFileSync(process.env.GITHUB_ENV,
      `PLINTH_UPDATE_CHANNELS=${config.updateChannels}\nPLINTH_UPDATE_PUBLIC_KEY=${config.updatePublicKey}\n`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { main(); } catch (error) { console.error(error.message); process.exitCode = 1; }
}
