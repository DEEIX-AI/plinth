// Check the embedded bundle after signing, including when the signer runs off-machine.
import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export function verifyQuickLook(app, preview, entitlements) {
  assert.equal(preview.CFBundleIdentifier, app.CFBundleIdentifier + ".quicklook");
  assert.equal(preview.CFBundleExecutable, "PlinthQuickLook");
  assert.equal(preview.CFBundlePackageType, "XPC!");
  for (const key of ["CFBundleVersion", "CFBundleShortVersionString", "LSMinimumSystemVersion"]) {
    assert.equal(preview[key], app[key], "Quick Look mismatch in " + key);
  }
  assert.deepEqual(preview.NSExtension, {
    NSExtensionPointIdentifier: "com.apple.quicklook.preview",
    NSExtensionPrincipalClass: "PreviewViewController",
    NSExtensionAttributes: {
      QLSupportsSearchableItems: false,
      QLSupportedContentTypes: ["net.daringfireball.markdown", "public.markdown", "net.ia.markdown"],
    },
  });
  assert.deepEqual(entitlements, { "com.apple.security.app-sandbox": true, "com.apple.security.network.client": true });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const app = process.argv[2];
  const bundle = join(app, "Contents/PlugIns/PlinthQuickLook.appex");
  const json = (file, input) => JSON.parse(execFileSync("/usr/bin/plutil",
    ["-convert", "json", "-o", "-", file], { input }));
  const info = path => json(join(path, "Contents/Info.plist"));
  const signed = execFileSync("/usr/bin/codesign", ["-d", "--xml", "--entitlements", "-", bundle]);
  verifyQuickLook(info(app), info(bundle), json("-", signed));
}
