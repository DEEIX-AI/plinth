import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";

import { verifyQuickLook } from "../macos/quick-look.mjs";
import { root, workspaceVersion } from "../common/version.mjs";

// Exercise the actual script with macOS's Bash 3.2 on Mac and modern Bash on Linux.
// The child receives no caller credentials, keychain access or real notarization commands.
const bashTest = process.platform === "win32" ? test.skip : test;
const identity = "Developer ID Application: Test Team (A123456789)";
const stub = `#!/bin/bash
set -eu
tool="\${0##*/}"
{ printf '%s' "$tool"; printf '\\t%s' "$@"; printf '\\n'; } >> "$CALLS"
if [[ "$FAIL_AT" == "$tool:$1" || "$FAIL_AT" == "$tool" ]]; then exit 67; fi
case "$tool:$1" in
  security:import) [[ "$(cat "$2")" == certificate ]] ;;
  find:*) exec /usr/bin/find "$@" ;;
  file:-bE) if [[ "$2" == *.plist ]]; then echo XML; else echo Mach-O; fi ;;
  ditto:-c) echo zip > "$5" ;;
  xcrun:notarytool) [[ -s "$3" ]] ;;
esac
`;

const preview = "Contents/PlugIns/PlinthQuickLook.appex";
const previewBinary = join(preview, "Contents/MacOS/PlinthQuickLook");

function fixture(t, arch = "arm64") {
  const dir = mkdtempSync(join(realpathSync(tmpdir()), "plinth signing "));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const path of [
    "VERSION", "release/common/version.mjs", "release/common/check-plugin-payload.mjs", "release/macos/package.sh", "release/macos/configure-signing.sh",
    "release/macos/signing-identity.sh", "release/macos/plinth-icloud.entitlements",
  ]) {
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    copyFileSync(join(root, path), join(dir, path));
  }
  for (const name of ["cargo", "security", "find", "file", "codesign", "ditto", "xcrun"]) {
    writeFileSync(join(dir, name), stub, { mode: 0o755 });
  }
  const pathEnv = [dir, dirname(process.execPath), "/usr/bin", "/bin"].join(":");
  const target = arch === "arm64" ? "aarch64-apple-darwin" : "x86_64-apple-darwin";
  const bundle = join(dir, "target", target, "release/bundle");
  const app = join(bundle, "macos/plinth.app");
  const dmg = join(bundle, "dmg", `Plinth-${workspaceVersion(dir)}-macos-${arch}.dmg`);
  const framework = "Contents/Frameworks/Sparkle.framework";
  const xpc = join(framework, "Versions/B/XPCServices/Installer Helper.xpc");
  const leaf = join(xpc, "Contents/MacOS/installer");

  function configure(inputs, success = true) {
    const env = { PATH: pathEnv, GITHUB_ENV: join(dir, "env"), ...inputs };
    writeFileSync(env.GITHUB_ENV, "EXISTING=value\n");
    const result = spawnSync("/bin/bash", ["release/macos/configure-signing.sh"], { cwd: dir, env, encoding: "utf8" });
    assert.ifError(result.error);
    if (success) assert.equal(result.status, 0, result.stdout + result.stderr);
    else assert.ok(result.status > 0);
    return readFileSync(env.GITHUB_ENV, "utf8");
  }

  function run(phase, extra = {}, expected = 0) {
    if (phase === "app") {
      for (const file of [leaf, previewBinary, "Contents/MacOS/plinth", "Contents/Info.plist"]) {
        const path = join(bundle, "plinth.app", file);
        mkdirSync(dirname(path), { recursive: true });
        writeFileSync(path, "fixture");
      }
    } else {
      mkdirSync(dirname(dmg), { recursive: true });
      writeFileSync(dmg, "fixture");
    }
    const env = {
      PATH: pathEnv,
      CALLS: join(dir, "commands"), FAIL_AT: "", SIGNING_MODE: "apple",
      APPLE_CERTIFICATE: Buffer.from("certificate").toString("base64"), APPLE_SIGNING_IDENTITY: identity,
      APPLE_ID: "tester@example.invalid", APPLE_PASSWORD: "test", APPLE_TEAM_ID: "A123456789", ...extra,
    };
    const result = spawnSync("/bin/bash", ["release/macos/package.sh", phase, target], { cwd: dir, env, encoding: "utf8" });
    assert.equal(result.status, expected, result.error?.message || result.stderr);
    assert.deepEqual(readdirSync(bundle).filter(name => name.startsWith(".package-macos.")), []);
    const calls = readFileSync(env.CALLS, "utf8").trimEnd().split("\n").map(line => line.split("\t"));
    if (env.SIGNING_MODE === "apple") {
      const keychain = calls.find(c => c[1] === "create-keychain").at(-1);
      assert.deepEqual(calls.at(-1), ["security", "delete-keychain", keychain]);
      for (const call of calls.filter(c => c[0] === "codesign")) {
        assert.equal(call[call.indexOf("--sign") + 1], identity);
        assert.equal(call[call.indexOf("--keychain") + 1], keychain);
        assert.ok(call.includes("--timestamp"));
      }
    }
    return calls;
  }
  return { dir, configure, run, app, dmg, framework, xpc, leaf };
}

for (const profile of [false, true]) {
  bashTest(`local Apple signing orders nested code and scopes iCloud entitlements (profile: ${profile})`, t => {
    const { dir, run, app, framework, xpc, leaf } = fixture(t, profile ? "x64" : "arm64");
    const calls = run("app", profile ? { APPLE_PROVISIONING_PROFILE: Buffer.from("profile").toString("base64") } : {});
    const signs = calls.filter(c => c[0] === "codesign");
    assert.deepEqual(signs.slice(0, 2).map(c => c.at(-1)).sort(), [join(app, leaf), join(app, "Contents/MacOS/plinth")]);
    assert.deepEqual(signs.slice(2).map(c => c.at(-1)), [join(app, xpc), join(app, framework), join(app, preview), app]);
    const ext = signs.at(-2);
    assert.equal(ext[ext.indexOf("--entitlements") + 1], join(dir, "crates/plinth-quicklook/QuickLook.entitlements"));
    for (const call of signs) {
      assert.equal(call[call.indexOf("--options") + 1], "runtime");
      assert.equal(call.includes("--entitlements"), call === ext || (profile && call.at(-1) === app));
    }
    const embedded = join(app, "Contents/embedded.provisionprofile");
    assert.equal(existsSync(embedded), profile);
    if (profile) {
      assert.equal(readFileSync(embedded, "utf8"), "profile");
      const final = signs.at(-1);
      assert.equal(final[final.indexOf("--entitlements") + 1], join(dir, "release/macos/plinth-icloud.entitlements"));
    }
    const [zip, submit, staple] = calls.slice(-4, -1);
    assert.deepEqual(zip.slice(0, -1), ["ditto", "-c", "-k", "--keepParent", app]);
    assert.deepEqual(submit.slice(0, 4), ["xcrun", "notarytool", "submit", zip.at(-1)]);
    assert.ok(submit.includes("--wait"));
    assert.deepEqual(staple, ["xcrun", "stapler", "staple", app]);
  });
}

bashTest("a malformed profile leaves no embedded file and stops before signing", t => {
  const { run, app } = fixture(t);
  const calls = run("app", { APPLE_PROVISIONING_PROFILE: "###" }, 1);
  assert.equal(existsSync(join(app, "Contents/embedded.provisionprofile")), false);
  assert.ok(!calls.some(c => ["codesign", "xcrun"].includes(c[0])));
});

bashTest("the DMG is signed and notarized separately without app entitlements", t => {
  const { run, dmg } = fixture(t, "x64");
  const calls = run("sign-dmg", { APPLE_PROVISIONING_PROFILE: "unused" });
  const [sign, submit, staple] = calls.slice(-4, -1);
  assert.equal(sign[0], "codesign");
  assert.equal(sign.at(-1), dmg);
  assert.ok(!sign.includes("--entitlements"));
  assert.deepEqual(submit.slice(0, 4), ["xcrun", "notarytool", "submit", dmg]);
  assert.deepEqual(staple, ["xcrun", "stapler", "staple", dmg]);
});

for (const failure of ["security:import", "find", "file", "codesign:--force", "xcrun:notarytool", "xcrun:stapler"]) {
  bashTest(`Apple signing aborts and cleans up on ${failure} failure`, t => {
    const calls = fixture(t).run("app", { FAIL_AT: failure }, 67);
    assert.equal(calls.at(-2).slice(0, failure.split(":").length).join(":"), failure);
  });
}

bashTest("configuration and DMG signing use the same local certificate without removing it", t => {
  const { dir, configure, run } = fixture(t);
  const certificate = join(dir, "signing identity.p12");
  writeFileSync(certificate, "certificate");
  writeFileSync(join(dir, "openssl"), `#!/bin/bash
case "$1" in
  pkcs12) cat "$3" ;;
  x509) [[ "$(cat)" == certificate ]] || exit 1; echo 'CN=${identity}'; echo OU=A123456789 ;;
  rand) echo temporary ;;
  *) exit 1 ;;
esac
`, { mode: 0o755 });
  const config = configure({
    APPLE_CERTIFICATE_PATH: "signing identity.p12",
    APPLE_ID: "tester@example.invalid", APPLE_PASSWORD: "test",
  });
  assert.match(config, /^SIGNING_MODE=apple$/m);
  assert.ok(config.includes("APPLE_SIGNING_IDENTITY=" + identity));
  assert.ok(config.includes(certificate));
  const calls = run("sign-dmg", { APPLE_CERTIFICATE_PATH: certificate, APPLE_CERTIFICATE: "unused" });
  assert.equal(calls.find(c => c[1] === "import")[2], certificate);
  assert.equal(readFileSync(certificate, "utf8"), "certificate");
});

bashTest("invalid certificates do not export partial Apple signing settings", t => {
  const config = fixture(t).configure({
    APPLE_CERTIFICATE: Buffer.from("invalid").toString("base64"),
    APPLE_ID: "tester@example.invalid", APPLE_PASSWORD: "test",
  }, false);
  assert.equal(config, "EXISTING=value\n");
});

for (const mode of ["adhoc", "external"]) {
  bashTest(`${mode} app assembly never uses local Apple credentials`, t => {
    const { configure, run } = fixture(t);
    const config = configure(mode === "adhoc" ? {} : {
      SIGN_AND_NOTARIZE_SCRIPT_URL: "test", SIGN_AND_NOTARIZE_BASE_URL: "test",
      SIGN_AND_NOTARIZE_API_TOKEN: "test", SIGN_AND_NOTARIZE_HELPER_URL: "test",
      APPLE_CERTIFICATE_PATH: "must not be opened",
    });
    assert.equal(config, `EXISTING=value\nSIGNING_MODE=${mode}\nAPPLE_SIGNING_IDENTITY=-\n`);
    const calls = run("app", { SIGNING_MODE: mode });
    assert.deepEqual(calls.map(c => c[0]), ["cargo"]);
  });
}

bashTest("Sparkle verification receives the test seed on stdin only, without a plaintext file", t => {
  const { dir, run } = fixture(t);
  writeFileSync(join(dir, "cargo"), '#!/bin/bash\nset -eu\n[[ -z "${PLINTH_UPDATE_PRIVATE_KEY:-}" ]] || exit 41\nprintf "%s\\n" "$PWD"\n', { mode: 0o755 });
  writeFileSync(join(dir, "release/common/sign-updates.mjs"), `
    import { mkdirSync, writeFileSync } from "node:fs";
    import { join } from "node:path";
    if (process.env.PLINTH_UPDATE_PRIVATE_KEY !== "sample") process.exit(3);
    const dir = join(process.argv.at(-1), "updates");
    mkdirSync(dir);
    writeFileSync(join(dir, "appcast-macos-arm64.xml"), 'sparkle:edSignature="test"');
  `);
  writeFileSync(join(dir, "sign_update"), `#!/bin/bash
set -eu
[[ "$1" == --ed-key-file && "$2" == - && "$3" == --verify ]] || exit 42
[[ -z "\${PLINTH_UPDATE_PRIVATE_KEY:-}" && "$(cat)" == sample ]] || exit 43
printf 'verify\\t%s\\n' "$4" >> "$CALLS"
`, { mode: 0o755 });
  const calls = run("appcast", { SIGNING_MODE: "adhoc", PLINTH_UPDATE_PRIVATE_KEY: "sample" });
  assert.equal(calls.length, 2);
  assert.match(calls[0][1], /\.dmg$/);
  assert.match(calls[1][1], /\.xml$/);
});

test("Quick Look must match the host and allow only the sandbox and WebKit client entitlements", () => {
  const host = {
    CFBundleIdentifier: "io.github.loosand.plinth", CFBundleVersion: "1.2.3",
    CFBundleShortVersionString: "1.2.3", LSMinimumSystemVersion: "11.0",
  };
  const plugin = {
    ...host, CFBundleIdentifier: host.CFBundleIdentifier + ".quicklook", CFBundleExecutable: "PlinthQuickLook",
    CFBundlePackageType: "XPC!", NSExtension: {
      NSExtensionPointIdentifier: "com.apple.quicklook.preview", NSExtensionPrincipalClass: "PreviewViewController",
      NSExtensionAttributes: { QLSupportsSearchableItems: false,
        QLSupportedContentTypes: ["net.daringfireball.markdown", "public.markdown", "net.ia.markdown"] },
    },
  };
  const sandbox = { "com.apple.security.app-sandbox": true, "com.apple.security.network.client": true };
  verifyQuickLook(host, plugin, sandbox);
  for (const value of [{}, { "com.apple.security.app-sandbox": true },
    { ...sandbox, "com.apple.security.network.server": true },
    { ...sandbox, "com.apple.security.files.user-selected.read-write": true },
    { ...sandbox, "com.apple.security.temporary-exception.files.home-relative-path.read-only": ["/"] },
    { ...sandbox, "com.apple.developer.icloud-services": ["CloudDocuments"] }]) {
    assert.throws(() => verifyQuickLook(host, plugin, value));
  }
  for (const key of ["CFBundleIdentifier", "CFBundleVersion", "CFBundleExecutable", "LSMinimumSystemVersion"]) {
    assert.throws(() => verifyQuickLook(host, { ...plugin, [key]: "other" }, sandbox));
  }
  for (const key of ["QLIsDataBasedPreview", "QLSupportsSearchableItems"]) {
    const changed = structuredClone(plugin);
    changed.NSExtension.NSExtensionAttributes[key] = true;
    assert.throws(() => verifyQuickLook(host, changed, sandbox));
  }
  plugin.NSExtension.NSExtensionAttributes.QLSupportedContentTypes.push("public.text");
  assert.throws(() => verifyQuickLook(host, plugin, sandbox));
});
