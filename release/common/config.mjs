// Release build inputs: update channel and public key, signing thumbprint, and MSI version.
import { appendFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { buildTrack, pinnedKeys, updateTracks } from "./update-compat.mjs";
import { isPrerelease, workspaceVersion } from "./version.mjs";

export const version = () => workspaceVersion();

// Keep this distribution decision with the release history. A later audit or
// recovery must not promote a manual download into an automatic update.
export function githubOnly(version) {
  return version === "0.1.0-rc.1";
}

export function msiVersion(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(version);
  if (!match) throw new Error(`not a semantic version: ${version}`);
  const [major, minor, patch] = match.slice(1, 4).map(Number);
  if (major > 255 || minor > 255 || patch > 65535) throw new Error(`${version} exceeds the MSI limits (255.255.65535)`);
  const core = `${major}.${minor}.${patch}`;
  if (!match[4]) return core;
  const numbers = match[4].split(".").filter((part) => /^\d+$/.test(part));
  const revision = numbers.length ? Number(numbers.at(-1)) : 0;
  if (revision > 65535) throw new Error(`${version}: prerelease number exceeds 65535`);
  return `${core}.${revision}`;
}

export const PUBLIC_REPOSITORY = "DEEIX-AI/plinth";
export const MIRROR_BASE = "https://dl.plinthwrite.com";
const releases = `https://github.com/${PUBLIC_REPOSITORY}/releases`;

// Stable uses GitHub latest. Beta readers keep their signing group's branch.
export const UPDATE_CHANNELS_BRANCH = "update-channels";
export const STABLE_CHANNEL_BASE = `${releases}/latest/download`;
export const betaBranch = version => updateTracks(version)[0] === "unified" ? "update-channels-c" : UPDATE_CHANNELS_BRANCH;
// Historical addresses describe installed clients. An identical verification key
// cannot redirect a client that still polls a retired repository.
const stableBase = version => /^0\.0\.[1-5]$/.test(version)
  ? "https://github.com/Loosand/plinth/releases/latest/download" : STABLE_CHANNEL_BASE;
export const betaBase = version => ["0.0.8", "0.1.0-beta.2"].includes(version)
  ? `${releases}/download/beta` : `https://raw.githubusercontent.com/${PUBLIC_REPOSITORY}/${betaBranch(version)}/beta`;
export const BETA_CHANNEL_BASE = `https://raw.githubusercontent.com/${PUBLIC_REPOSITORY}/${UPDATE_CHANNELS_BRANCH}/beta`;
export const channelOf = (version) => isPrerelease(version) ? "beta" : "stable";
export const channelBase = (version) => isPrerelease(version) ? betaBase(version) : stableBase(version);

export function updateChannels(version, track = updateTracks(version)[0]) {
  buildTrack(version, track);
  const stable = `stable=${stableBase(version)}${track === "unified" ? "/unified-{feed}" : ""}`;
  if (track === "legacy" && !isPrerelease(version) && version !== "0.0.8") return stable;
  const beta = `beta=${betaBase(version)}`;
  return isPrerelease(version) ? `${beta} ${stable}` : `${stable} ${beta}`;
}

export const releaseAssetUrl = (version, name) => `${releases}/download/${encodeURIComponent(`v${version}`)}/${encodeURIComponent(name)}`;

function releaseConfig({ version, thumbprint }) {
  const track = buildTrack(version);
  const updatePublicKey = pinnedKeys[track];
  if (thumbprint && !/^[0-9A-Fa-f]{40}$/.test(thumbprint)) throw new Error("--thumbprint must be a 40-digit SHA-1 certificate thumbprint");
  return {
    version, channel: channelOf(version), productName: "plinth", identifier: "io.github.loosand.plinth",
    msiVersion: msiVersion(version), certificateThumbprint: thumbprint?.toUpperCase() ?? "",
    updateChannels: updateChannels(version, track), updatePublicKey,
  };
}

function main() {
  const args = process.argv.slice(2);
  const value = (flag) => args.includes(flag) ? args[args.indexOf(flag) + 1] : undefined;
  const config = releaseConfig({ version: version(), thumbprint: value("--thumbprint") });
  if (value("--output")) writeFileSync(value("--output"), `${JSON.stringify(config)}\n`);
  else process.stdout.write(`${JSON.stringify(config)}\n`);
  if (process.env.GITHUB_ENV) {
    appendFileSync(process.env.GITHUB_ENV,
      `PLINTH_UPDATE_CHANNELS=${config.updateChannels}\nPLINTH_UPDATE_PUBLIC_KEY=${config.updatePublicKey}\n`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { main(); } catch (error) { console.error(error.message); process.exitCode = 1; }
}
