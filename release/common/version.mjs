// The release version is the single line of the VERSION file at the repository root. Run directly,
// this script prints it.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

const SEMVER_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

export function parseSemver(version) {
  const match = SEMVER_RE.exec(String(version).trim());
  if (!match) {
    throw new Error(`VERSION is not a semantic version: ${version}`);
  }
  const [, major, minor, patch, preRaw, buildRaw] = match;
  const prerelease = preRaw
    ? preRaw.split(".").map((part) => {
        if (/^\d+$/.test(part)) {
          if (part.length > 1 && part.startsWith("0")) {
            throw new Error(`VERSION prerelease numeric identifier has leading zero: ${version}`);
          }
          return Number(part);
        }
        return part;
      })
    : [];
  return {
    major: Number(major),
    minor: Number(minor),
    patch: Number(patch),
    prerelease,
    build: buildRaw ?? null,
  };
}

export function isPrerelease(version) {
  return parseSemver(version).prerelease.length > 0;
}

export function compareSemver(a, b) {
  const left = typeof a === "string" ? parseSemver(a) : a;
  const right = typeof b === "string" ? parseSemver(b) : b;
  for (const key of ["major", "minor", "patch"]) {
    if (left[key] !== right[key]) return left[key] < right[key] ? -1 : 1;
  }
  const lPre = left.prerelease;
  const rPre = right.prerelease;
  if (lPre.length === 0 && rPre.length === 0) return 0;
  if (lPre.length === 0) return 1;
  if (rPre.length === 0) return -1;
  const len = Math.min(lPre.length, rPre.length);
  for (let i = 0; i < len; i += 1) {
    const lp = lPre[i];
    const rp = rPre[i];
    if (lp === rp) continue;
    const lNum = typeof lp === "number";
    const rNum = typeof rp === "number";
    if (lNum && rNum) return lp < rp ? -1 : 1;
    if (lNum !== rNum) return lNum ? -1 : 1;
    return lp < rp ? -1 : 1;
  }
  if (lPre.length === rPre.length) return 0;
  return lPre.length < rPre.length ? -1 : 1;
}

// Historical manifests may contain prereleases. New builds and writes must be stable.
export function requireStableVersion(version) {
  const { prerelease, build } = parseSemver(version);
  if (build) throw new Error("Release tags and update channels do not support build metadata");
  if (prerelease.length) throw new Error(`Only stable X.Y.Z versions can be released: ${version}`);
  return version;
}

export function workspaceVersion(directory = root) {
  const version = readFileSync(join(directory, "VERSION"), "utf8").trim();
  return requireStableVersion(version);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try { console.log(workspaceVersion()); } catch (error) { console.error(error.message); process.exitCode = 1; }
}
