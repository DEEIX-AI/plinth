// Read-only compatibility for installed clients and audits of published releases.
import { compareSemver, isPrerelease } from "./version.mjs";

export const FROZEN_STABLE = "0.0.11";
export const FROZEN_BETA = "0.1.0-beta.7";

export function isFrozenTag(tag) {
  return tag === `v${FROZEN_STABLE}` || tag === `v${FROZEN_BETA}`;
}

// Only shipped versions predate source links. A future 0.0.x still needs one.
export function predatesSourceLink(version) {
  return /^0\.0\.(?:[1-9]|10|11)$|^0\.1\.0-beta\.[1-7]$/.test(version);
}

// Stable releases through 0.1.4 carried the original 0.0.11 responses.
// From 0.1.5 the same names serve the offline-signed migration to 0.1.4.
export function carriesMigration(version) {
  return !isPrerelease(version) && compareSemver(version, "0.1.5") >= 0;
}

export function frozenFile(name, version) {
  const directory = carriesMigration(version) ? "legacy-stable/0.1.4" : "legacy-stable";
  return new URL(`./${directory}/${name}`, import.meta.url);
}

// Keep verification of already published appcasts byte-exact.
export function usesDownloadMirror(version) {
  return compareSemver(version, "0.1.6") > 0;
}
