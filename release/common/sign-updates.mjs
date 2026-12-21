// Sign native payloads and Sparkle feeds before a platform's artifact is uploaded.
import { createPrivateKey, createPublicKey, sign, verify } from "node:crypto";
import { parseArgs } from "node:util";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { releaseAssets, requireFile } from "./collect-assets.mjs";
import { pinnedKeys, releaseAssetUrl, requireUnified } from "./config.mjs";
import { requireStableVersion, workspaceVersion } from "./version.mjs";

function signingKey(env = process.env) {
  const encoded = (env.PLINTH_UPDATE_PRIVATE_KEY ?? "").trim();
  if (!/^[A-Za-z0-9+/]{43}=$/.test(encoded)) {
    throw new Error("PLINTH_UPDATE_PRIVATE_KEY must be a base64-encoded 32-byte Sparkle seed");
  }
  const seed = Buffer.from(encoded, "base64");
  if (seed.length !== 32 || seed.toString("base64") !== encoded) throw new Error("Invalid Sparkle seed");
  return createPrivateKey({
    key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]),
    format: "der", type: "pkcs8",
  });
}

export function publicKey(key) {
  return createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
}

export function verificationKey(encoded) {
  const bytes = Buffer.from(encoded, "base64");
  if (bytes.length !== 32 || bytes.toString("base64") !== encoded) throw new Error("Invalid update public key");
  return createPublicKey({
    key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), bytes]),
    format: "der", type: "spki",
  });
}

function signBytes(bytes, key) {
  const signature = sign(null, bytes, key);
  if (!verify(null, bytes, createPublicKey(key), signature)) throw new Error("Update signature verification failed");
  return signature.toString("base64");
}

export function signFeed(xml, key) {
  const bytes = Buffer.from(xml, "utf8");
  return `${xml}<!-- sparkle-signatures:\nedSignature: ${signBytes(bytes, key)}\nlength: ${bytes.length}\n-->\n`;
}

export function verifyFeed(feed, key) {
  const bytes = Buffer.from(feed);
  const at = bytes.indexOf("<!-- sparkle-signatures:");
  const block = bytes.subarray(at).toString("utf8");
  const match = /^<!-- sparkle-signatures:\nedSignature: ([A-Za-z0-9+/]{86}==)\nlength: (\d+)\n-->\n$/.exec(block);
  return at > 0 && !!match && match[2] === String(at) && Buffer.from(match[1], "base64").toString("base64") === match[1]
    && verify(null, bytes.subarray(0, at), key, Buffer.from(match[1], "base64"));
}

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

// Purely local signing also lets tests construct archived layouts with throwaway keys.
// Only the CLI writes a feed, after checking this release against the pinned C key.
export function signedAppcast({ platform, version, bundle, key }) {
  const specs = releaseAssets(platform, version);
  const xml = appcastXml(platform, version, specs.filter(spec => spec.update), spec => {
    const path = join(bundle, spec.directory, spec.sourceName);
    requireFile(path);
    const bytes = readFileSync(path);
    return { signature: signBytes(bytes, key), length: bytes.length };
  });
  const feed = signFeed(xml, key);
  if (!verifyFeed(feed, verificationKey(publicKey(key)))) throw new Error("Invalid appcast signature");
  return feed;
}

// Reconstruct the exact signed XML from the staged files. This binds every enclosure to
// the expected platform, public URL, version, byte length and signature, including both Windows installers.
export function verifyStagedUpdates({ platform, version, directory, key }) {
  const specs = releaseAssets(platform, version);
  const name = specs.find(spec => spec.feed).name;
  const feed = readFileSync(join(directory, name));
  if (!verifyFeed(feed, key)) throw new Error(`Incompatible or invalid update signature in ${name}`);
  const signatures = feed.toString("utf8").matchAll(/sparkle:edSignature="([A-Za-z0-9+/=]+)"/g);
  const xml = appcastXml(platform, version, specs.filter(spec => spec.update), (spec) => {
    const bytes = readFileSync(join(directory, spec.name));
    const signature = signatures.next().value?.[1];
    if (!signature || Buffer.from(signature, "base64").toString("base64") !== signature
        || !verify(null, bytes, key, Buffer.from(signature, "base64"))) {
      throw new Error(`Invalid update payload signature for ${spec.name}`);
    }
    return { signature, length: bytes.length };
  });
  if (!feed.subarray(0, feed.lastIndexOf("<!-- sparkle-signatures:")).equals(Buffer.from(xml))) {
    throw new Error(`Unexpected appcast contents in ${name}`);
  }
  return feed;
}

export function checkSigner(version, candidate) {
  requireUnified(version);
  requireStableVersion(version);
  if (candidate !== pinnedKeys.unified) throw new Error(`Update signing key missing or incompatible with ${version}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values: { platform, bundle, "check-key": check } } = parseArgs({ options: {
      platform: { type: "string" }, bundle: { type: "string" }, "check-key": { type: "boolean" },
    } });
    if (check ? platform || bundle : !platform || !bundle) throw new Error("Use --check-key or --platform and --bundle");
    const version = workspaceVersion();
    const key = signingKey();
    checkSigner(version, publicKey(key));
    if (!check) {
      const feed = signedAppcast({ platform, version, bundle, key });
      const spec = releaseAssets(platform, version).find(asset => asset.feed);
      mkdirSync(join(bundle, spec.directory), { recursive: true });
      writeFileSync(join(bundle, spec.directory, spec.sourceName), feed);
    }
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
