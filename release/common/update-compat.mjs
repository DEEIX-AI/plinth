// Public SUPublicEDKey values from the signed-update clients shipped in the arm64 DMGs.
// A new signer must be evaluated against the installed clients, independently of its own public key.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { publicKey, signingKey, verificationKey, verifyFeed } from "./update-signing.mjs";
import { compareSemver, isPrerelease, workspaceVersion } from "./version.mjs";

export const legacyKey = "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=";
export const currentKey = "PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=";
const archivedBetas = ["0.1.0-beta.2", "0.1.0-beta.3"];
const installed = [
  { key: legacyKey, versions: [...Array.from({ length: 11 }, (_, i) => `0.0.${i + 1}`), ...archivedBetas] },
  { key: currentKey, versions: ["0.1.0-beta.4", "0.1.0-beta.5", "0.1.0-beta.6", "0.1.0-beta.7"] },
];

export function checkHistoricalFeeds() {
  for (const { key, versions } of installed) {
    for (const version of versions) {
      const xml = readFileSync(new URL(`./fixtures/appcasts/${version}.xml`, import.meta.url));
      if (!verifyFeed(xml, verificationKey(key)) || !xml.includes(`<sparkle:version>${version}</sparkle:version>`)) {
        throw new Error(`Historical appcast does not match the installed public key for ${version}`);
      }
    }
  }
}

// Track order also selects the default downloads. An installed application must keep
// its verifier AND its feed address across an upgrade, including the next check.
export const pinnedKeys = Object.freeze({ current: currentKey, legacy: legacyKey });

export function updateTracks(version) {
  // Preserve the historical owner. Neither archived Beta may publish into today's Beta branch.
  if (archivedBetas.includes(version)) return ["legacy"];
  if (isPrerelease(version)) return ["current"];
  return compareSemver(version, "0.1.0") < 0 ? ["legacy"] : ["current", "legacy"];
}

export function buildTrack(version, track = process.env.PLINTH_UPDATE_TRACK ?? updateTracks(version)[0]) {
  if (!updateTracks(version).includes(track)) throw new Error(`Invalid update track ${track} for ${version}`);
  return track;
}

export function checkSigner(version, track, candidate) {
  if (archivedBetas.includes(version)) throw new Error(`Cannot reissue archived Beta ${version}`);
  if (candidate !== pinnedKeys[buildTrack(version, track)]) {
    throw new Error(`Update signing key missing or incompatible with ${track} for ${version}. See release/update-migration.md.`);
  }
}

export function checkUpdateCompatibility(version, candidates) {
  checkHistoricalFeeds();
  const tracks = updateTracks(version);
  for (const track of tracks) checkSigner(version, track, candidates?.[track]);
  return tracks;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const version = workspaceVersion();
    const candidates = {};
    for (const track of updateTracks(version)) {
      const name = track === "legacy" ? "PLINTH_LEGACY_UPDATE_PRIVATE_KEY" : "PLINTH_UPDATE_PRIVATE_KEY";
      if (!process.env[name]) throw new Error(`Missing ${name} for ${track}`);
      candidates[track] = publicKey(signingKey({ PLINTH_UPDATE_PRIVATE_KEY: process.env[name] }));
    }
    console.log(`Verified update signing tracks: ${checkUpdateCompatibility(version, candidates).join(", ")}`);
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
