// Public SUPublicEDKey values from the signed-update clients shipped in the arm64 DMGs.
// A new signer must be evaluated against the installed clients, independently of its own public key.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { publicKey, signingKey, verificationKey, verifyFeed } from "./update-signing.mjs";
import { parseSemver, workspaceVersion } from "./version.mjs";

export const legacyKey = "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=";
export const currentKey = "PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=";
export const unifiedKey = "3ZWAp++Np9Qj5apzpxY0nh2DL6SgGGo65rxg5t5tJeg=";
const archivedBetas = ["0.1.0-beta.2", "0.1.0-beta.3"];
const historicalBetas = ["0.1.0-beta.4", "0.1.0-beta.5", "0.1.0-beta.6", "0.1.0-beta.7"];
const installed = [
  { key: legacyKey, versions: [...Array.from({ length: 11 }, (_, i) => `0.0.${i + 1}`), ...archivedBetas] },
  { key: currentKey, versions: historicalBetas },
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

// "current" is the historical beta.4–7 signer. Never infer a key from the
// environment or the public key supplied by the build being checked.
export const pinnedKeys = Object.freeze({ current: currentKey, legacy: legacyKey, unified: unifiedKey });

export function updateTracks(version) {
  parseSemver(version);
  if (version === "0.1.0-beta.1") throw new Error("Unverified signing history for beta.1");
  if (archivedBetas.includes(version) || /^0\.0\.\d+$/.test(version)) return ["legacy"];
  if (historicalBetas.includes(version)) return ["current"];
  return ["unified"];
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
    if (buildTrack(version) !== "unified") throw new Error("Historical signing groups are read-only");
    const candidates = { unified: publicKey(signingKey()) };
    console.log(`Verified update signing tracks: ${checkUpdateCompatibility(version, candidates).join(", ")}`);
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
