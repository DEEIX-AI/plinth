// Stage verified native bundles under their public release file names.
import { constants, copyFileSync, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { pathToFileURL } from "node:url";
import { msiVersion, signingGroup, requireUnified } from "./config.mjs";
import { frozenFile } from "./update-history.mjs";
import { isPrerelease, workspaceVersion } from "./version.mjs";

// Each platform's files: [bundle directory, file suffix, role]. "update" payloads are listed in the
// platform's signed appcast; "feed" is the appcast itself, under its fixed name.
const specifications = {
  "macos-arm64": [["dmg", ".dmg", "update"], ["updates", "appcast-macos-arm64.xml", "feed"]],
  "macos-x64": [["dmg", ".dmg", "update"], ["updates", "appcast-macos-x86_64.xml", "feed"]],
  "linux-x64": [
    ["appimage", ".AppImage", "update"], ["deb", ".deb", "download"], ["rpm", ".rpm", "download"],
    ["updates", "appcast-linux.xml", "feed"],
  ],
  "linux-arm64": [
    ["appimage", ".AppImage", "update"], ["deb", ".deb", "download"], ["rpm", ".rpm", "download"],
    ["updates", "appcast-linux-arm64.xml", "feed"],
  ],
  "windows-x64": [
    ["nsis", "-setup.exe", "update"], ["msi", ".msi", "update"], ["portable", "-portable.zip", "download"],
    ["updates", "appcast-windows.xml", "feed"],
  ],
  "windows-arm64": [
    ["nsis", "-setup.exe", "update"], ["msi", ".msi", "update"], ["portable", "-portable.zip", "download"],
    ["updates", "appcast-windows-arm64.xml", "feed"],
  ],
};
export const releasePlatforms = Object.keys(specifications);

function feedAsset([directory, sourceName], track, stable) {
  const name = track === "unified" && stable ? `unified-${sourceName}` : sourceName;
  return { directory, extension: sourceName, update: false, feed: true, name, track, sourceName };
}

export function releaseAssets(platform, version) {
  const track = signingGroup(version);
  msiVersion(version);
  if (!Object.hasOwn(specifications, platform)) throw new Error(`unsupported release platform: ${platform}`);
  const stable = !isPrerelease(version);
  const assets = specifications[platform].map(spec => {
    const [directory, extension, role] = spec;
    if (role === "feed") return feedAsset(spec, track, stable);
    const name = `Plinth-${version}-${platform}${extension}`;
    return { directory, extension, update: role === "update", feed: false, name, track, sourceName: name };
  });
  const archMachine = { "linux-x64": "x86_64", "linux-arm64": "aarch64" }[platform];
  if (archMachine && stable) {
    const name = `plinth-${version}-1-${archMachine}.pkg.tar.zst`;
    assets.push({ directory: "arch", extension: ".pkg.tar.zst", update: false, feed: false, name, track, sourceName: name });
  }
  return assets;
}

// A clients request the original platform filename alongside the prefixed C feed.
export function frozenAssets(version, platforms = releasePlatforms) {
  if (signingGroup(version) !== "unified" || isPrerelease(version)) return [];
  return platforms.map(platform => {
    const spec = specifications[platform].find(([, , role]) => role === "feed");
    return feedAsset(spec, "legacy", true);
  });
}

export function allReleaseAssets(version) {
  return [...releasePlatforms.flatMap(platform => releaseAssets(platform, version)), ...frozenAssets(version)];
}

export function buildPlan(platform, version) {
  const files = releaseAssets(platform, version);
  const has = directory => files.some(file => file.directory === directory);
  return {
    artifact: `release-assets-${platform}`,
    deb: has("deb"), rpm: has("rpm"), arch: has("arch"), portable: has("portable"),
  };
}

export function requireFile(file) {
  if (!existsSync(file) || !statSync(file).isFile() || !statSync(file).size) throw new Error(`missing or empty release asset: ${file}`);
}

export function collectReleaseAssets({ platform, version, bundle, out }) {
  const plan = [];
  for (const spec of releaseAssets(platform, version)) {
    const directory = join(bundle, spec.directory);
    const matches = existsSync(directory) ? readdirSync(directory).filter((name) => spec.feed ? name === spec.sourceName : name.endsWith(spec.extension)) : [];
    if (matches.length !== 1 || matches[0] !== spec.sourceName) throw new Error(`expected one ${spec.sourceName} in ${directory}`);
    plan.push({ from: join(directory, spec.sourceName), to: join(out, spec.name) });
  }
  for (const { name } of frozenAssets(version, [platform])) {
    plan.push({ from: frozenFile(name, version), to: join(out, name) });
  }
  for (const { from, to } of plan) {
    requireFile(from);
    if (existsSync(to)) throw new Error(`release asset already staged: ${to}`);
  }
  mkdirSync(out, { recursive: true });
  for (const { from, to } of plan) copyFileSync(from, to, constants.COPYFILE_EXCL);
  return plan.map(({ to }) => to);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values: { platform, bundle, out, plan } } = parseArgs({ options: {
      platform: { type: "string" }, bundle: { type: "string" }, out: { type: "string" }, plan: { type: "boolean" },
    } });
    if (!platform) throw new Error("missing --platform");
    const version = workspaceVersion();
    requireUnified(version);
    if (plan) {
      if (bundle || out) throw new Error("--plan cannot stage assets");
      for (const [key, entry] of Object.entries(buildPlan(platform, version))) console.log(`${key}=${entry}`);
    } else {
      if (!bundle || !out) throw new Error("missing --bundle or --out");
      console.log(collectReleaseAssets({ platform, version, bundle, out }).join("\n"));
    }
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
