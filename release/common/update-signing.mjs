// Sparkle's current exported key is a base64-encoded 32-byte Ed25519 seed.
// Node's crypto implementation keeps signing portable across all build runners.
import { createPrivateKey, createPublicKey, sign, verify } from "node:crypto";

export function signingKey(env = process.env) {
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

export function signBytes(bytes, key) {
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
