// Sign native payloads and Sparkle feeds before a platform's artifact is uploaded.
import { verify } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { releaseAssets, requireFile } from "./collect-assets.mjs";
import { releaseAssetUrl, version as currentVersion } from "./config.mjs";
import { buildTrack, checkSigner } from "./update-compat.mjs";
import { signingKey, signBytes, signFeed, verifyFeed, verificationKey, publicKey } from "./update-signing.mjs";

const escape = (value) => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

function appcastXml(platform, version, packages, payload) {
  const items = [];
  for (const spec of packages) {
    const { signature, length } = payload(spec);
    const os = platform.startsWith("macos") ? "macos" : platform.split("-")[0];
    const arch = { "macos-arm64": "arm64", "linux-arm64": "aarch64", "windows-arm64": "aarch64" }[platform] ?? "x86_64";
    const installer = os === "windows" ? ` installer="${spec.directory}"` : "";
    const url = releaseAssetUrl(version, spec.name);
    items.push(`    <item>\n      <title>${escape(version)}</title>\n      <sparkle:version>${escape(version)}</sparkle:version>\n      <sparkle:shortVersionString>${escape(version)}</sparkle:shortVersionString>\n${os === "macos" ? "      <sparkle:minimumSystemVersion>11.0</sparkle:minimumSystemVersion>\n" : ""}      <enclosure url="${escape(url)}" length="${length}" type="application/octet-stream" sparkle:os="${os}" arch="${arch}"${installer} sparkle:edSignature="${signature}"/>\n    </item>\n`);
  }
  return `<?xml version="1.0" encoding="utf-8"?>\n<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">\n  <channel>\n    <title>plinth</title>\n${items.join("")}  </channel>\n</rss>\n`;
}

// A migration feed signs the same verified C payload under its historical
// verifier. Sign the exact bytes that passed validation, never a second read.
export function signedAppcast({ platform, version, specs, key, read }) {
  const xml = appcastXml(platform, version, specs.filter(spec => spec.update), spec => {
    const bytes = read(spec);
    return { signature: signBytes(bytes, key), length: bytes.length };
  });
  const feed = signFeed(xml, key);
  if (!verifyFeed(feed, verificationKey(publicKey(key)))) throw new Error("Invalid appcast signature");
  return feed;
}

export function signUpdates({ platform, version, bundle, key, track }) {
  const specs = releaseAssets(platform, version, track);
  const feed = signedAppcast({ platform, version, specs, key, read(spec) {
    const path = join(bundle, spec.directory, spec.sourceName);
    requireFile(path);
    return readFileSync(path);
  } });
  const spec = specs.find((spec) => spec.feed);
  mkdirSync(join(bundle, spec.directory), { recursive: true });
  writeFileSync(join(bundle, spec.directory, spec.sourceName), feed);
  return feed;
}

// Reconstruct the exact signed XML from the staged files. This binds every enclosure to
// the expected platform, public URL, version, byte length and signature, including both Windows installers.
export function verifyStagedUpdates({ platform, version, directory, key, track }) {
  const specs = releaseAssets(platform, version, track);
  const name = specs.find(spec => spec.feed).name;
  return verifiedPayloads({ platform, version, specs, key, feed: readFileSync(join(directory, name)),
    read: spec => readFileSync(join(directory, spec.name)) });
}

export function verifiedPayloads({ platform, version, specs, key, feed, read }) {
  const name = specs.find(spec => spec.feed).name;
  if (!verifyFeed(feed, key)) throw new Error(`Incompatible or invalid update signature in ${name}`);
  const verified = new Map();
  const signatures = feed.toString("utf8").matchAll(/sparkle:edSignature="([A-Za-z0-9+/=]+)"/g);
  const xml = appcastXml(platform, version, specs.filter(spec => spec.update), (spec) => {
    const bytes = read(spec);
    const signature = signatures.next().value?.[1];
    if (!signature || Buffer.from(signature, "base64").toString("base64") !== signature
        || !verify(null, bytes, key, Buffer.from(signature, "base64"))) {
      throw new Error(`Invalid update payload signature for ${spec.name}`);
    }
    verified.set(spec.name, bytes);
    return { signature, length: bytes.length };
  });
  if (!feed.subarray(0, feed.lastIndexOf("<!-- sparkle-signatures:")).equals(Buffer.from(xml))) {
    throw new Error(`Unexpected appcast contents in ${name}`);
  }
  return verified;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const args = process.argv.slice(2);
    const value = (flag) => args.includes(flag) ? args[args.indexOf(flag) + 1] : undefined;
    if (!value("--platform") || !value("--bundle")) throw new Error("--platform and --bundle are required");
    const version = currentVersion();
    const track = buildTrack(version);
    const key = signingKey();
    checkSigner(version, track, publicKey(key));
    signUpdates({ platform: value("--platform"), version, bundle: value("--bundle"), key, track });
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
