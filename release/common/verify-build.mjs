// Check the final packaged app independently of the private signing step.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { BETA_CHANNEL_BASE, updateChannels, version as currentVersion } from "./config.mjs";
import { buildTrack, pinnedKeys } from "./update-compat.mjs";

export function verifyBuild({ version, track, bytes, arch }) {
  const channels = updateChannels(version, track);
  const key = pinnedKeys[track];
  if (!arch) {
    // Windows and AppImage use option_env! to embed these two string constants.
    // The old key can also occur as a read-only rollback verifier in early Betas.
    const mixed = track === "unified" && [pinnedKeys.current, BETA_CHANNEL_BASE, "current-{feed}", "stable-legacy="]
      .some(value => bytes.includes(value));
    if (mixed || !bytes.includes(channels) || !bytes.includes(key)
        || (track === "legacy" && (bytes.includes(pinnedKeys.current) || bytes.includes("current-{feed}") ||
          (!channels.includes(BETA_CHANNEL_BASE) && bytes.includes(BETA_CHANNEL_BASE))))) {
      throw new Error(`Unexpected ${track} update configuration in packaged executable`);
    }
    return;
  }
  if (!["arm64", "x86_64"].includes(arch)) throw new Error("Invalid macOS architecture");
  const file = `appcast-macos-${arch}.xml`;
  const feeds = channels.split(" ").map(pair => {
    const [name, base] = pair.split("=");
    return { beta: name === "beta", url: base.includes("{feed}") ? base.replace("{feed}", file) : `${base}/${file}` };
  });
  const plist = JSON.parse(bytes);
  const expected = {
    CFBundleIdentifier: "io.github.loosand.plinth",
    CFBundleShortVersionString: version, CFBundleVersion: version,
    SUPublicEDKey: key, SURequireSignedFeed: true, SUVerifyUpdateBeforeExtraction: true,
    SUFeedURL: feeds[0].url,
    PlinthUpdateFeeds: feeds.filter(feed => !feed.beta).map(feed => feed.url),
    PlinthUpdateBetaFeeds: feeds.some(feed => feed.beta) ? feeds.filter(feed => feed.beta).map(feed => feed.url) : undefined,
  };
  for (const [field, value] of Object.entries(expected)) {
    if (JSON.stringify(plist[field]) !== JSON.stringify(value)) throw new Error(`Unexpected ${field} in ${track} DMG`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const version = currentVersion();
  const [file, arch] = process.argv.slice(2);
  verifyBuild({ version, track: buildTrack(version), bytes: readFileSync(file === "-" ? 0 : file), arch });
}
