import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { checkPluginPayload } from "../common/check-plugin-payload.mjs";
import { root } from "../common/version.mjs";

test("CI, composite actions and release workflows reference existing local scripts", () => {
  const github = join(root, ".github");
  const script = /(?:^|[\s"'=(])(?:\.\/)?((?:\.githooks|release|xtask\/scripts|scripts)\/[\w./-]+\.(?:sh|py|ps1|mjs|env))\b/gm;
  for (const file of readdirSync(github, { recursive: true })) {
    if (!/\.ya?ml$/.test(file)) continue;
    const source = readFileSync(join(github, file), "utf8");
    for (const [, path] of source.matchAll(script)) {
      // These two files are read from the original v0.1.0 tag, exercised in build-plan.test.mjs.
      if (file.endsWith("release-sync-website.yml") &&
          ["release/common/sync-website.mjs", "scripts/build-web.sh"].includes(path)) continue;
      assert.ok(existsSync(join(root, path)), `${file} references missing ${path}`);
    }
  }
});

// Only feed the hook local ref updates. No remote is contacted.
test("pre-push separates the migration checkout from ordinary public clones", { skip: process.platform === "win32" }, t => {
  const cwd = mkdtempSync(join(tmpdir(), "plinth-hook-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const env = { PATH: process.env.PATH, HOME: cwd, GIT_CONFIG_NOSYSTEM: "1", ALLOW_PUBLIC_PUSH: "1" };
  const git = (...args) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("config", "user.email", "tester@example.invalid");
  git("config", "user.name", "Test");
  const commit = message => {
    git("commit", "--allow-empty", "-qm", message);
    return git("rev-parse", "HEAD");
  };
  const base = commit("chore: initialize");
  const good = commit("fix: preserve a note");
  const bad = commit("invalid");
  const zero = "0".repeat(40);
  const official = "https://github.com/DEEIX-AI/plinth.git";
  const update = (ref, local = good, remote = base) => `refs/heads/main ${local} refs/${ref} ${remote}\n`;
  const check = (input, name = "origin", url = official) => spawnSync("bash",
    [join(root, ".githooks/pre-push"), name, url], { cwd, env, input, encoding: "utf8" });
  git("remote", "add", "origin", official);
  git("update-ref", "refs/remotes/origin/main", base);
  const ok = check(update("heads/main"));
  assert.equal(ok.status, 0, ok.stderr);
  assert.equal(check(update("heads/topic", good, zero)).status, 0);
  assert.notEqual(check(update("heads/topic", bad, zero)).status, 0);
  for (const ref of ["heads/update-channels", "heads/update-channels-c", "heads/release-stub", "tags/v0.0.11", "tags/v0.1.789"]) {
    assert.notEqual(check(update("heads/main") + update(ref, good, zero)).status, 0, ref);
  }
  assert.notEqual(check(update("heads/dev", zero)).status, 0);
  assert.notEqual(check(update("heads/main", base, good)).status, 0);
  for (const url of ["ssh://git@ssh.github.com:443/DEEIX-AI/plinth.git", "https://github.com:443/DEEIX-AI/plinth/"]) {
    assert.notEqual(check(update("tags/v1.0.0", good, zero), "origin", url).status, 0);
  }
  git("remote", "set-url", "origin", "https://github.com/example/private");
  git("remote", "add", "public", official);
  assert.notEqual(check(update("heads/main"), "public").status, 0);
  assert.notEqual(check(update("heads/main"), "other", "git@github.com:deeix-ai/PLINTH.git").status, 0);
  assert.notEqual(check(update("heads/main"), "origin").status, 0);
  git("remote", "set-url", "--push", "public", "git@work-git:DEEIX-AI/plinth.git");
  assert.notEqual(check(update("heads/main"), "alias", "git@work-git:DEEIX-AI/plinth.git").status, 0);
  assert.equal(check(update("heads/topic"), "origin", "https://github.com/example/private").status, 0);
});

test("release builds remap source directories without losing flags or splitting paths", { skip: process.platform === "win32" }, t => {
  const home = mkdtempSync(join(tmpdir(), "plinth build "));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const flags = join(home, "flags");
  const args = join(home, "args");
  writeFileSync(join(home, "cargo"), `#!/bin/bash
printf '%s' "$CARGO_ENCODED_RUSTFLAGS" > "$HOME/flags"
printf '%s\\n' "$@" > "$HOME/args"
`, { mode: 0o700 });
  for (const encoded of [undefined, "-C\x1flink-arg=with spaces"]) {
    const env = { HOME: home, PATH: home + ":/usr/bin:/bin", RUSTFLAGS: "-D warnings",
      CARGO_HOME: join(home, "other cargo"), CARGO_ENCODED_RUSTFLAGS: encoded };
    execFileSync("/bin/bash", [join(root, "release/build.sh"), "-p", "plinth"], { env });
    const original = encoded ? encoded.split("\x1f") : ["-D", "warnings"];
    assert.deepEqual(readFileSync(flags, "utf8").split("\x1f"), [
      ...original, `--remap-path-prefix=${home}=/home/build`, `--remap-path-prefix=${env.CARGO_HOME}=/cargo`,
      `--remap-path-prefix=${home}/.rustup=/rustup`, `--remap-path-prefix=${root}=/plinth`,
    ]);
    assert.deepEqual(readFileSync(args, "utf8").trim().split("\n"), ["build", "--locked", "--release", "-p", "plinth"]);
  }
  assert.match(readFileSync(join(root, "release/web/build.sh"), "utf8"), /bash release\/build\.sh -p plinth-web/);
});

test("a CRLF checkout preserves scripts, signed appcasts and Windows package inputs", t => {
  const cwd = mkdtempSync(join(tmpdir(), "plinth-eol-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", ["-c", "core.autocrlf=true", ...args], {
    cwd, env: { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, HOME: cwd, GIT_CONFIG_NOSYSTEM: "1" },
    stdio: "pipe",
  });
  git("init", "-q");
  const scripts = [
    "release/windows/plinth", "release/linux/AppRun", "release/linux/file-manager/configure",
    "release/build.sh", "release/web/build.sh", "release/distribution/sync-r2.mjs", "xtask/scripts/affected-crates.py",
    "xtask/scripts/check-markdown-editor.sh", ".githooks/pre-push", ".githooks/check-commits.sh",
  ];
  const signedFeeds = ["release/tests/appcasts", "release/common/legacy-stable", "release/common/legacy-stable/0.1.4"].flatMap(dir =>
    readdirSync(join(root, dir)).filter(name => name.endsWith(".xml")).map(name => join(dir, name)));
  const exact = ["release/windows/plinth.cmd", "release/windows/portable-data-readme.txt", ...signedFeeds];
  for (const file of [".gitattributes", ...scripts, ...exact]) {
    mkdirSync(dirname(join(cwd, file)), { recursive: true });
    writeFileSync(join(cwd, file), readFileSync(join(root, file)));
  }
  git("add", "-f", ".");
  git("checkout-index", "--all", "--prefix=out/");
  for (const file of scripts) assert.ok(!readFileSync(join(cwd, "out", file)).includes(13), file);
  for (const file of exact) assert.deepEqual(readFileSync(join(cwd, "out", file)), readFileSync(join(root, file)), file);
});

test("app packaging rejects loose, archived and embedded example extensions", t => {
  const dir = mkdtempSync(join(tmpdir(), "plinth-payload-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const data = join(dir, "data", "extensions");
  mkdirSync(data, { recursive: true });
  writeFileSync(join(dir, "plinth"), "read plugin.json from user storage");
  checkPluginPayload(dir);
  for (const [name, payload, reason] of [
    ["Plugin.json", "{}", /extension manifest/],
    ["example.zip", "PK\x01\x02Plugin.JSON", /extension ZIP/],
    ["plinth.exe", "example.actions", /embedded/],
    ["plinth", "example.rows", /embedded/],
    ["plinth", 'assets: {"id":"example.new-fixture"}', /embedded/],
    ["plinth.exe", "plinth.example.other", /embedded/],
    ["plinth_web_bg.wasm", "example.notebook", /embedded/],
  ]) {
    const file = join(data, name);
    writeFileSync(file, payload);
    assert.throws(() => checkPluginPayload(dir), reason);
    assert.ok(existsSync(file));
    rmSync(file);
  }
});
