// Stage verified native bundles under their public release file names.
import { copyFileSync, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { msiVersion, version as currentVersion } from "./config.mjs";
import { buildTrack, updateTracks } from "./update-compat.mjs";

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

export function releaseAssets(platform, version, track = updateTracks(version)[0]) {
  buildTrack(version, track);
  msiVersion(version);
  if (!Object.hasOwn(specifications, platform)) throw new Error(`unsupported release platform: ${platform}`);
  const assets = specifications[platform].map(([directory, suffix, role]) => ({
    directory, extension: suffix, update: role === "update", feed: role === "feed",
    name: role === "feed" ? suffix : `Plinth-${version}-${platform}${suffix}`,
  }));
  const archMachine = { "linux-x64": "x86_64", "linux-arm64": "aarch64" }[platform];
  if (archMachine && /^\d+\.\d+\.\d+$/.test(version)) {
    assets.push({
      directory: "arch", extension: ".pkg.tar.zst", update: false, feed: false,
      name: `plinth-${version}-1-${archMachine}.pkg.tar.zst`,
    });
  }
  // Bundlers and native verification always use the original filenames in isolated jobs.
  // Only publication renames them. The legacy feed URL is hard-coded in shipped clients.
  const dual = updateTracks(version).length === 2;
  const compatibilityBuild = dual && track === "legacy";
  return assets.filter(asset => !compatibilityBuild || asset.feed || asset.update).map(asset => {
    const sourceName = asset.name;
    let name = sourceName;
    if (dual && asset.feed && track === "current") name = `current-${sourceName}`;
    if (compatibilityBuild && asset.update) name = `Plinth-${version}-${platform}-legacy${asset.extension}`;
    return { ...asset, track, name, sourceName };
  });
}

export function allReleaseAssets(version) {
  return updateTracks(version).flatMap(track =>
    releasePlatforms.flatMap(platform => releaseAssets(platform, version, track)));
}

// Derive optional downloads from the same list used for staging. A legacy-only
// maintenance build still needs them, unlike the legacy half of a dual release.
export function buildPlan(platform, version, track = buildTrack(version)) {
  const files = releaseAssets(platform, version, track);
  const has = directory => files.some(file => file.directory === directory);
  return {
    artifact: `release-assets-${platform}-${track}`,
    deb: has("deb"), rpm: has("rpm"), arch: has("arch"), portable: has("portable"),
  };
}

export function requireFile(file) {
  if (!existsSync(file) || !statSync(file).isFile() || !statSync(file).size) throw new Error(`missing or empty release asset: ${file}`);
}

export function collectReleaseAssets({ platform, version, bundle, out, track = buildTrack(version) }) {
  const plan = [];
  for (const spec of releaseAssets(platform, version, track)) {
    const directory = join(bundle, spec.directory);
    const matches = existsSync(directory) ? readdirSync(directory).filter((name) => spec.feed ? name === spec.sourceName : name.endsWith(spec.extension)) : [];
    if (matches.length !== 1 || matches[0] !== spec.sourceName) throw new Error(`expected one ${spec.sourceName} in ${directory}`);
    plan.push({ from: join(directory, spec.sourceName), to: join(out, spec.name) });
  }
  for (const { from, to } of plan) {
    requireFile(from);
    if (existsSync(to)) throw new Error(`release asset already staged: ${to}`);
  }
  mkdirSync(out, { recursive: true });
  for (const { from, to } of plan) copyFileSync(from, to);
  return plan.map(({ to }) => to);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const args = process.argv.slice(2);
    const value = (flag) => args.includes(flag) ? args[args.indexOf(flag) + 1] : undefined;
    const platform = value("--platform");
    if (!platform) throw new Error("missing --platform");
    const version = currentVersion();
    if (args.includes("--plan")) {
      if (args.includes("--bundle") || args.includes("--out")) throw new Error("--plan cannot stage assets");
      for (const [key, entry] of Object.entries(buildPlan(platform, version))) console.log(`${key}=${entry}`);
    } else {
      for (const flag of ["--bundle", "--out"]) if (!value(flag)) throw new Error(`missing ${flag}`);
      console.log(collectReleaseAssets({ platform, version, bundle: value("--bundle"), out: value("--out") }).join("\n"));
    }
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
