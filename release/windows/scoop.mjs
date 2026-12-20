// Validate and update the Scoop bucket manifest (`bucket/plinth.json`).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { compareSemver, isPrerelease, parseSemver, root } from "../common/version.mjs";

const REPO_URL = "https://github.com/DEEIX-AI/plinth";
const SHA256_RE = /^[0-9a-f]{64}$/;
const DEFAULT_MANIFEST = join(root, "bucket", "plinth.json");

export function portableAssetName(version, arch = "x64") {
  return `Plinth-${version}-windows-${arch}-portable.zip`;
}

export function portableAssetUrl(version, arch = "x64") {
  return `${REPO_URL}/releases/download/v${version}/${portableAssetName(version, arch)}`;
}

function parseChecksumsMap(checksumsText) {
  const entries = new Map();
  for (const rawLine of String(checksumsText).split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const match = /^([0-9a-f]{64})\s{2}(.+)$/.exec(line);
    if (!match) {
      throw new Error(`Invalid SHA256SUMS line: ${rawLine}`);
    }
    const existing = entries.get(match[2]) ?? [];
    existing.push(match[1]);
    entries.set(match[2], existing);
  }
  return entries;
}

export function parsePortableChecksum(checksumsText, version, arch = "x64") {
  const target = portableAssetName(version, arch);
  const matches = parseChecksumsMap(checksumsText).get(target) ?? [];
  if (matches.length === 0) {
    throw new Error(`SHA256SUMS is missing ${target}`);
  }
  if (matches.length > 1) {
    throw new Error(`SHA256SUMS has multiple entries for ${target}`);
  }
  return matches[0];
}

function assertStableSemver(version) {
  const parsed = parseSemver(version);
  if (typeof version !== "string" || version !== version.trim() || isPrerelease(version) || parsed.build !== null) {
    throw new Error(`Scoop manifest requires a stable X.Y.Z version: ${version}`);
  }
}

// Preserve the actual terms of the archived stable installers. Future maintenance
// builds from this source tree use the same license as the main release line.
function stableLicense(version) {
  if (compareSemver(version, "0.0.11") < 0) return "Apache-2.0";
  return version === "0.0.11" ? "Proprietary" : "GPL-3.0-or-later";
}

const needsArm64 = version => compareSemver(version, "0.0.11") >= 0;

export function validateScoopManifest(manifest) {
  if (!manifest || typeof manifest !== "object") {
    throw new Error("Scoop manifest must be a JSON object");
  }
  assertStableSemver(manifest.version);
  const license = stableLicense(manifest.version);
  if (manifest.license !== license) throw new Error(`Scoop license for ${manifest.version} must be ${license}`);

  const arch64 = manifest.architecture?.["64bit"];
  if (!arch64 || typeof arch64 !== "object") {
    throw new Error("Scoop manifest is missing architecture.64bit");
  }
  const expectedUrl = portableAssetUrl(manifest.version);
  if (arch64.url !== expectedUrl) {
    throw new Error(`architecture.64bit.url must be ${expectedUrl}, got ${arch64.url}`);
  }
  if (!SHA256_RE.test(String(arch64.hash))) {
    throw new Error(`architecture.64bit.hash must be a 64-char lowercase hex SHA-256: ${arch64.hash}`);
  }

  const arm64 = manifest.architecture?.arm64;
  if (!arm64 && needsArm64(manifest.version)) throw new Error("Scoop manifest is missing architecture.arm64");
  if (arm64 !== undefined) {
    if (!arm64 || typeof arm64 !== "object") {
      throw new Error("Scoop manifest architecture.arm64 must be an object");
    }
    const expectedArmUrl = portableAssetUrl(manifest.version, "arm64");
    if (arm64.url !== expectedArmUrl) {
      throw new Error(`architecture.arm64.url must be ${expectedArmUrl}, got ${arm64.url}`);
    }
    if (!SHA256_RE.test(String(arm64.hash))) {
      throw new Error(`architecture.arm64.hash must be a 64-char lowercase hex SHA-256: ${arm64.hash}`);
    }
  }

  const hasBin = Array.isArray(manifest.bin)
    && manifest.bin.some(
      (entry) => Array.isArray(entry) && entry[0] === "plinth.exe" && entry[1] === "plinth" && entry[2] === "--launcher",
    );
  if (!hasBin) {
    throw new Error('Scoop manifest bin must include ["plinth.exe", "plinth", "--launcher"]');
  }

  const hasShortcut = Array.isArray(manifest.shortcuts)
    && manifest.shortcuts.some((entry) => Array.isArray(entry) && entry[0] === "plinth.exe" && entry[1] === "Plinth");
  if (!hasShortcut) {
    throw new Error('Scoop manifest shortcuts must include ["plinth.exe", "Plinth"]');
  }

  if (manifest.persist !== "data") {
    throw new Error(`Scoop manifest persist must be "data", got ${JSON.stringify(manifest.persist)}`);
  }

  if (manifest.checkver?.github !== REPO_URL) {
    throw new Error(`Scoop manifest checkver.github must be ${REPO_URL}`);
  }

  const expectedAutoupdateUrl = `${REPO_URL}/releases/download/v$version/Plinth-$version-windows-x64-portable.zip`;
  if (manifest.autoupdate?.architecture?.["64bit"]?.url !== expectedAutoupdateUrl) {
    throw new Error(`Scoop manifest autoupdate.architecture.64bit.url must be ${expectedAutoupdateUrl}`);
  }
  if (arm64 !== undefined) {
    const expectedArmAutoupdateUrl = `${REPO_URL}/releases/download/v$version/Plinth-$version-windows-arm64-portable.zip`;
    if (manifest.autoupdate?.architecture?.arm64?.url !== expectedArmAutoupdateUrl) {
      throw new Error(`Scoop manifest autoupdate.architecture.arm64.url must be ${expectedArmAutoupdateUrl}`);
    }
  }
  if (manifest.autoupdate?.hash?.url !== "$baseurl/SHA256SUMS") {
    throw new Error('Scoop manifest autoupdate.hash.url must be "$baseurl/SHA256SUMS"');
  }

  return manifest;
}

export function updateScoopManifest({ version, sha256, arm64Sha256 = null, manifestPath = DEFAULT_MANIFEST }) {
  assertStableSemver(version);
  if (!SHA256_RE.test(String(sha256))) {
    throw new Error(`sha256 must be a 64-char lowercase hex digest: ${sha256}`);
  }
  if (arm64Sha256 !== null && !SHA256_RE.test(String(arm64Sha256))) {
    throw new Error(`arm64Sha256 must be a 64-char lowercase hex digest: ${arm64Sha256}`);
  }
  const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  manifest.version = version;
  manifest.license = stableLicense(version);
  manifest.architecture = manifest.architecture ?? {};
  manifest.architecture["64bit"] = {
    url: portableAssetUrl(version, "x64"),
    hash: sha256,
  };
  if (arm64Sha256 !== null) {
    manifest.architecture.arm64 = {
      url: portableAssetUrl(version, "arm64"),
      hash: arm64Sha256,
    };
    manifest.autoupdate = manifest.autoupdate ?? {};
    manifest.autoupdate.architecture = manifest.autoupdate.architecture ?? {};
    manifest.autoupdate.architecture.arm64 = {
      url: `${REPO_URL}/releases/download/v$version/Plinth-$version-windows-arm64-portable.zip`,
    };
  } else {
    delete manifest.architecture.arm64;
    if (manifest.autoupdate?.architecture) {
      delete manifest.autoupdate.architecture.arm64;
    }
  }
  validateScoopManifest(manifest);
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 4)}\n`, "utf8");
  return manifest;
}

function cliValue(args, flag) {
  const index = args.indexOf(flag);
  if (index === -1 || index + 1 >= args.length) return null;
  return args[index + 1];
}

function main() {
  const args = process.argv.slice(2);
  const manifestPath = cliValue(args, "--manifest") ?? DEFAULT_MANIFEST;
  if (args.includes("--check")) {
    const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
    validateScoopManifest(manifest);
    console.log(`Scoop manifest check passed: version=${manifest.version}`);
    return;
  }

  const version = cliValue(args, "--version");
  if (!version) {
    throw new Error("Usage: scoop.mjs --check | --version <X.Y.Z> (--sha256 <hex> | --checksums <file>) [--manifest <path>]");
  }
  const sha256Arg = cliValue(args, "--sha256");
  const arm64Sha256Arg = cliValue(args, "--arm64-sha256");
  const checksumsPath = cliValue(args, "--checksums");
  if ((sha256Arg && checksumsPath) || (!sha256Arg && !checksumsPath)) {
    throw new Error("Provide exactly one of --sha256 or --checksums");
  }
  if (arm64Sha256Arg && checksumsPath) {
    throw new Error("Do not combine --arm64-sha256 with --checksums");
  }
  let sha256 = sha256Arg;
  let arm64Sha256 = arm64Sha256Arg;
  if (checksumsPath) {
    const checksumsText = readFileSync(checksumsPath, "utf8");
    sha256 = parsePortableChecksum(checksumsText, version, "x64");
    const entries = parseChecksumsMap(checksumsText);
    if (needsArm64(version) || entries.has(portableAssetName(version, "arm64"))) {
      arm64Sha256 = parsePortableChecksum(checksumsText, version, "arm64");
    }
  }
  const updated = updateScoopManifest({ version, sha256, arm64Sha256, manifestPath });
  console.log(`Updated Scoop manifest to ${updated.version} (${updated.architecture["64bit"].hash})`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
