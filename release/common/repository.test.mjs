import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { root } from "./version.mjs";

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
  for (const ref of ["heads/update-channels", "heads/release-stub", "tags/v0.0.11", "tags/v0.1.789"]) {
    assert.notEqual(check(update("heads/main") + update(ref, good, zero)).status, 0, ref);
  }
  assert.notEqual(check(update("heads/dev", zero)).status, 0);
  assert.notEqual(check(update("heads/main", base, good)).status, 0);
  git("remote", "set-url", "origin", "https://github.com/example/private");
  git("remote", "add", "public", official);
  assert.notEqual(check(update("heads/main"), "public").status, 0);
  assert.notEqual(check(update("heads/main"), "other", "git@github.com:deeix-ai/PLINTH.git").status, 0);
  assert.notEqual(check(update("heads/main"), "origin").status, 0);
});
