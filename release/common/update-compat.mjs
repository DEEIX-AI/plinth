// Public SUPublicEDKey values from the signed-update clients shipped in the arm64 DMGs.
// A new signer must be evaluated against the installed clients, independently of its own public key.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { channelOf } from "./config.mjs";
import { publicKey, signingKey, verificationKey, verifyFeed } from "./update-signing.mjs";
import { workspaceVersion } from "./version.mjs";

export const legacyKey = "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=";
export const currentKey = "PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=";
const installed = [
  { key: legacyKey, versions: ["0.0.8", "0.1.0-beta.2", "0.1.0-beta.3"] },
  { key: currentKey, versions: ["0.1.0-beta.4", "0.1.0-beta.5"] },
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

// Beta already has a known split. Preserve the working beta path. A stable release would
// replace latest/download AND normally sync beta, so it must preserve both trust chains.
export function checkUpdateCompatibility(version, candidate) {
  checkHistoricalFeeds();
  const beta = channelOf(version) === "beta";
  const incompatible = installed.filter(({ key }) => key !== candidate);
  const blocked = incompatible.filter(({ key }) => !beta || key !== legacyKey);
  if (blocked.length) {
    throw new Error(`Update signing key incompatible with ${blocked.flatMap(g => g.versions).join(", ")}. See release/update-migration.md before publishing.`);
  }
  return incompatible.flatMap(g => g.versions);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const excluded = checkUpdateCompatibility(workspaceVersion(), publicKey(signingKey()));
    if (excluded.length) console.warn(`::warning::Known legacy beta incompatibility for ${excluded.join(", ")}. See release/update-migration.md`);
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
