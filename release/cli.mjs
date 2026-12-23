#!/usr/bin/env node
// Release driver for maintainers. See release/CHECKLIST.md.
//
//   node release/cli.mjs prepare <version>     raise VERSION and draft both changelogs on a branch
//   node release/cli.mjs ship [--yes]          advance main to the head of dev, which starts the release
//   node release/cli.mjs verify [<version>]    check the public release and print a release record
//
// Nothing here signs, tags or publishes. `ship` only fast-forwards main after the same checks the
// release workflow makes, and prints what it would do unless --yes is given.
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { CHANGELOG, checkRelease } from "./common/check-release.mjs";
import { requireReleaseCI } from "./common/main-release.mjs";
import { compareSemver, isPrerelease, parseSemver, root } from "./common/version.mjs";

export const REPOSITORY = "DEEIX-AI/plinth";
const CATEGORIES = [
  { type: "feat", en: "### ✨ Feature", zh: "### ✨ 新功能" },
  { type: "perf", en: "### ⚡ Optimization", zh: "### ⚡ 优化与性能" },
  { type: "fix", en: "### 🐛 Fixed", zh: "### 🐛 问题修复" },
];
const SUBJECT = /^(\w+)(?:\([^)]*\))?!?: (.+)$/;

// Group Conventional Commit subjects into draft release notes. Other types are left out.
export function changelogDraft(subjects, version, date) {
  const groups = new Map(CATEGORIES.map(category => [category.type, []]));
  for (const subject of subjects) {
    const match = SUBJECT.exec(subject.trim());
    if (!match || !groups.has(match[1])) continue;
    const text = match[2].trim();
    const line = `- ${text[0].toUpperCase()}${text.slice(1)}`;
    if (!groups.get(match[1]).includes(line)) groups.get(match[1]).push(line);
  }
  const section = locale => {
    const parts = [`## ${version} · ${date}`];
    for (const category of CATEGORIES) {
      const lines = groups.get(category.type);
      if (lines.length) parts.push(category[locale], lines.join("\n"));
    }
    if (parts.length === 1) parts.push(CATEGORIES[2][locale], "- Describe the changes in this release.");
    return parts.join("\n\n") + "\n";
  };
  return { en: section("en"), zh: section("zh") };
}

// Put a new release section above the first existing one.
export function insertSection(text, section, version) {
  if (text.split(/\r?\n/).some(line => line.startsWith(`## ${version} `))) {
    throw new Error(`The changelog already has a ${version} section`);
  }
  const at = text.search(/^## /m);
  return at < 0 ? `${section}\n${text}` : `${text.slice(0, at)}${section}\n${text.slice(at)}`;
}

export function releaseRecord({ version, sha, prepare, tagDate, release, run, ci, verification }) {
  const minutes = run ? Math.round((Date.parse(run.updated_at) - Date.parse(run.run_started_at)) / 60000) : null;
  const rows = [
    ["源码 SHA", `\`${sha}\``],
    ["prepare 提交 / 时间", prepare ? `\`${prepare.sha}\` · ${prepare.date}` : "未找到"],
    ["打 tag 时间", tagDate ?? "未找到"],
    ["发布完成时间", release?.publishedAt ?? "未发布"],
    ["完整 CI 运行", ci ?? "未找到"],
    ["Release 运行", run ? `[${run.id}](${run.html_url})，第 ${run.run_attempt} 次尝试，最近一次 ${minutes} 分钟` : "未找到"],
    ["网站同步", "见网站仓库 Sync Plinth release"],
    ["Scoop PR", "未记录"],
    ["公开下载校验", verification],
  ];
  return [
    `# Plinth v${version} 发版记录`, "",
    `[GitHub Release](${release?.url ?? `https://github.com/${REPOSITORY}/releases/tag/v${version}`})`, "",
    "## 概况", "", "| 项 | 内容 |", "| --- | --- |", ...rows.map(([key, value]) => `| ${key} | ${value} |`), "",
    "## 时间线", "", "| 时间 | 事件 |", "| --- | --- |", "",
    "## 出过的问题", "", "| 现象 | 原因 | 处理 | 下次怎么避免 |", "| --- | --- | --- | --- |", "",
    "## 真机升级", "", "| 平台 | 起始版本 | 重启后版本 | 笔记与草稿 | 取消 / 失败安装 |", "| --- | --- | --- | --- | --- |", "",
    "## 这次最费时间的一步", "",
  ].join("\n");
}

const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
const gh = (...args) => execFileSync("gh", args, { cwd: root, encoding: "utf8", timeout: 60_000, stdio: ["ignore", "pipe", "pipe"] }).trim();
const today = () => new Date().toLocaleDateString("sv-SE");

function tagIsFree(version) {
  try {
    gh("api", `repos/${REPOSITORY}/git/ref/tags/v${version}`, "--silent");
    return false;
  } catch (error) {
    if (/HTTP 404/.test(String(error.stderr ?? error.message))) return true;
    throw error;
  }
}

function prepare(version) {
  parseSemver(version);
  if (git("status", "--porcelain")) throw new Error("Commit or stash local changes first");
  const branch = git("rev-parse", "--abbrev-ref", "HEAD");
  if (["main", "dev", "HEAD"].includes(branch)) throw new Error(`Run prepare on a branch from dev, not ${branch}`);
  const current = readFileSync(join(root, "VERSION"), "utf8").trim();
  if (compareSemver(version, current) <= 0) throw new Error(`${version} must be newer than VERSION ${current}`);
  if (!tagIsFree(version)) throw new Error(`v${version} already exists`);
  const previous = git("tag", "--merged", "HEAD", "--sort=-v:refname", "--list", "v*").split("\n")[0];
  const subjects = git("log", "--no-merges", "--format=%s", previous ? `${previous}..HEAD` : "HEAD").split("\n").filter(Boolean);
  const draft = changelogDraft(subjects, version, today());
  for (const [file, section] of [[CHANGELOG.en, draft.en], [CHANGELOG.zh, draft.zh]]) {
    const path = join(root, file);
    writeFileSync(path, insertSection(readFileSync(path, "utf8"), section, version));
  }
  writeFileSync(join(root, "VERSION"), `${version}\n`);
  checkRelease();
  console.log(`VERSION is ${version}. Drafted both changelogs from ${subjects.length} commits since ${previous || "the start"}.`);
  console.log(`Rewrite the notes for readers (the Chinese file still holds English drafts), then commit
"chore(release): prepare Plinth ${version}" and open a pull request into dev.`);
}

function ship({ yes }) {
  git("fetch", "--quiet", "origin", "dev", "main");
  const sha = git("rev-parse", "origin/dev");
  const version = git("show", `${sha}:VERSION`);
  parseSemver(version);
  const checks = [];
  if (!tagIsFree(version)) throw new Error(`v${version} is already released. Raise VERSION on dev first.`);
  checks.push(`v${version} is unused`);
  if (git("merge-base", "origin/main", sha) !== git("rev-parse", "origin/main")) {
    throw new Error("main is not an ancestor of dev; it cannot fast-forward");
  }
  checks.push("main fast-forwards to dev");
  const evidence = requireReleaseCI({ repository: REPOSITORY, sha, version });
  checks.push(evidence ? evidence.split("\n")[0] : "prerelease: full CI not required");
  console.log(`Release v${version} from ${sha}\n${checks.map(check => `  ✓ ${check}`).join("\n")}`);
  if (!yes) {
    console.log("\nDry run. Re-run with --yes to advance main and start the release.");
    return;
  }
  git("push", "origin", `${sha}:refs/heads/main`);
  console.log(`\nmain is at ${sha}. "Release · Start from main" dispatches the release.
After the builds pass, approve "Publish release" in the run (environment: release):
  https://github.com/${REPOSITORY}/actions/workflows/release.yml
Then run: node release/cli.mjs verify ${version}`);
}

function verify(versionArg) {
  const version = versionArg ?? git("show", "origin/main:VERSION");
  const tag = `v${version}`;
  const sha = gh("api", `repos/${REPOSITORY}/commits/${tag}`, "--jq", ".sha");
  const check = spawnSync(process.execPath, [join(root, "release/distribution/verify-published.mjs"), "--tag", tag, "--sha", sha],
    { cwd: root, stdio: "inherit" });
  const verification = check.status === 0 ? "通过" : `失败（退出码 ${check.status}）`;
  const release = JSON.parse(gh("release", "view", tag, "-R", REPOSITORY, "--json", "url,publishedAt"));
  const runs = JSON.parse(gh("api", `repos/${REPOSITORY}/actions/workflows/release.yml/runs?head_sha=${sha}&per_page=20`)).workflow_runs;
  const run = runs.find(item => item.conclusion === "success") ?? runs[0];
  let ci;
  try {
    ci = requireReleaseCI({ repository: REPOSITORY, sha, version })?.split("\n")[0] ?? (isPrerelease(version) ? "预发布不要求" : undefined);
  } catch (error) {
    ci = error.message;
  }
  const [prepareSha, prepareDate] = git("log", "-1", "--format=%h %cI", sha, "--", "VERSION").split(" ");
  const ref = JSON.parse(gh("api", `repos/${REPOSITORY}/git/ref/tags/${tag}`)).object;
  const tagDate = ref.type === "tag"
    ? gh("api", `repos/${REPOSITORY}/git/tags/${ref.sha}`, "--jq", ".tagger.date") : undefined;
  console.log("\n" + releaseRecord({
    version, sha, prepare: prepareSha ? { sha: prepareSha, date: prepareDate } : null, tagDate, release, run, ci, verification,
  }));
  if (check.status !== 0) process.exitCode = 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values, positionals } = parseArgs({ allowPositionals: true, options: { yes: { type: "boolean" } } });
    const [command, version] = positionals;
    if (command === "prepare" && version) prepare(version);
    else if (command === "ship") ship(values);
    else if (command === "verify") verify(version);
    else throw new Error("Usage: node release/cli.mjs prepare <version> | ship [--yes] | verify [<version>]");
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
