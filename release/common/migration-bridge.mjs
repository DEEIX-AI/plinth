// Offline, one-time transition for clients which verify the feed and the
// installer with the same embedded key. Never publish or rewrite a channel.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { releaseAssets } from "./collect-assets.mjs";
import { signedAppcast, verifiedPayloads, verifyStagedUpdates } from "./sign-updates.mjs";
import { pinnedKeys } from "./update-compat.mjs";
import { publicKey, signingKey, verificationKey } from "./update-signing.mjs";

const version = "0.1.0";
// Sparkle requires Developer ID continuity and a notarized, stapled DMG.
// Neither historical Mac cohort qualifies for a direct in-app rotation.
const platforms = ["windows-x64", "windows-arm64", "linux-x64", "linux-arm64"];

export function migrationFeeds({ from, directory, key, verify }, keys = pinnedKeys) {
  if (!["legacy", "current"].includes(from) || Boolean(key) === Boolean(verify) ||
      (key && publicKey(key) !== keys[from]) ||
      new Set([keys.legacy, keys.current, keys.unified]).size !== 3) {
    throw new Error("Expected the selected historical migration signer");
  }
  if (verify && readdirSync(verify).length !== platforms.length) throw new Error("Expected exactly four migration feeds");
  const feeds = new Map();
  for (const platform of platforms) {
    const specs = releaseAssets(platform, version, "unified");
    const verified = verifyStagedUpdates({
      directory, platform, version, track: "unified", key: verificationKey(keys.unified),
    });
    const name = specs.find(asset => asset.feed).sourceName;
    const input = { platform, version, specs, read: spec => verified.get(spec.name) };
    const feed = verify ? readFileSync(join(verify, name)) : Buffer.from(signedAppcast({ ...input, key }));
    // Reconstruct both documents over the same bytes, including URLs, installer type and CPU.
    verifiedPayloads({ ...input, feed, key: verificationKey(keys[from]) });
    feeds.set(name, feed);
  }
  return feeds;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values } = parseArgs({ options: {
      from: { type: "string" }, dir: { type: "string" }, out: { type: "string" }, verify: { type: "string" },
    } });
    if (!values.from || !values.dir || Boolean(values.out) === Boolean(values.verify)) {
      throw new Error("Expected --from legacy|current --dir <staged> and either --out <new directory> or --verify <feeds>");
    }
    const feeds = migrationFeeds({ from: values.from, directory: values.dir,
      verify: values.verify, key: values.verify ? undefined : signingKey() });
    if (values.out) {
      mkdirSync(values.out, { mode: 0o700 });
      for (const [name, bytes] of feeds) writeFileSync(join(values.out, name), bytes, { flag: "wx", mode: 0o600 });
    }
    console.log("Verified four migration feeds offline. No channels changed.");
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
