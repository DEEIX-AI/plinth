import assert from "node:assert/strict";
import test from "node:test";
import { CHANGELOG, validateChangelogSection } from "../common/check-release.mjs";
import { startPlan } from "../common/start-release.mjs";
import { changelogDraft, insertSection, releaseRecord } from "../cli.mjs";

const sha = "a".repeat(40);

test("advancing main starts a release only for a new version on dev", () => {
  const base = { event: "push", version: "0.1.3", sha, tagExists: false, onDev: true, ciEvidence: () => "Full CI passed" };
  assert.deepEqual(startPlan(base), { version: "0.1.3", note: "Full CI passed\n\nStarting v0.1.3." });
  assert.equal(startPlan({ ...base, version: "0.2.0-beta.1", ciEvidence: () => undefined }).version, "0.2.0-beta.1");
  assert.throws(() => startPlan({ ...base, tagExists: true }), /already released\. Raise VERSION/);
  assert.deepEqual(startPlan({ ...base, event: "workflow_dispatch", tagExists: true }).version, "");
  assert.throws(() => startPlan({ ...base, onDev: false }), /not on dev/);
  assert.throws(() => startPlan({ ...base, version: "next" }), /semantic version/);
  assert.throws(() => startPlan({ ...base, sha: "main" }), /commit of main/);
  // Missing CI stops the run before any build starts.
  assert.throws(() => startPlan({ ...base, ciEvidence: () => { throw new Error("Run full ci.yml"); } }), /Run full ci\.yml/);
  let asked = false;
  startPlan({ ...base, tagExists: true, event: "workflow_dispatch", ciEvidence: () => { asked = true; } });
  assert.equal(asked, false);
});

test("prepare drafts valid bilingual notes from Conventional Commits", () => {
  const subjects = [
    "feat(editor): preview callouts inline", "fix: keep the caret after save", "perf: cache glyph runs",
    "docs: update the guide", "ci: retry promotion", "fix: keep the caret after save", "refactor!: split the app",
    "Merge pull request #1 from x/y", "feat!: drop legacy feeds",
  ];
  const { en, zh } = changelogDraft(subjects, "0.1.3", "2026-12-24");
  assert.equal(en, [
    "## 0.1.3 · 2026-12-24", "### ✨ Feature", "- Preview callouts inline\n- Drop legacy feeds",
    "### ⚡ Optimization", "- Cache glyph runs", "### 🐛 Fixed", "- Keep the caret after save",
  ].join("\n\n") + "\n");
  assert.match(zh, /^## 0\.1\.3 · 2026-12-24\n\n### ✨ 新功能\n/);
  validateChangelogSection(CHANGELOG.en, "0.1.3", en.split("\n").slice(1).join("\n"));
  validateChangelogSection(CHANGELOG.zh, "0.1.3", zh.split("\n").slice(1).join("\n"));
  // With nothing user-facing, the draft still passes the release check and asks for a real note.
  const empty = changelogDraft(["docs: typo"], "0.1.3", "2026-12-24");
  assert.match(empty.en, /### 🐛 Fixed\n\n- Describe the changes/);
});

test("the new section goes above the latest release and never twice", () => {
  const existing = "## 0.1.2 · 2026-12-23\n\n### 🐛 Fixed\n\n- Old\n";
  const next = insertSection(existing, "## 0.1.3 · 2026-12-24\n\n### 🐛 Fixed\n\n- New\n", "0.1.3");
  assert.ok(next.startsWith("## 0.1.3 · 2026-12-24\n"));
  assert.ok(next.endsWith(existing));
  assert.throws(() => insertSection(next, "## 0.1.3 · x\n", "0.1.3"), /already has a 0\.1\.3 section/);
  assert.ok(insertSection("Intro\n\n" + existing, "## 0.1.3 · x\n", "0.1.3").startsWith("Intro\n\n## 0.1.3"));
});

test("the release record fills the facts and leaves the judgement to the maintainer", () => {
  const record = releaseRecord({
    version: "0.1.3", sha, prepare: { sha: "abc1234", date: "2026-12-24T08:00:00+08:00" }, tagDate: "2026-12-24T09:00:00Z",
    release: { url: "https://example.org/r", publishedAt: "2026-12-24T09:30:00Z" },
    run: { id: 7, html_url: "https://example.org/7", run_attempt: 2, run_started_at: "2026-12-24T09:00:00Z", updated_at: "2026-12-24T09:26:00Z" },
    ci: "Full CI passed", verification: "通过",
  });
  assert.match(record, /^# Plinth v0\.1\.3 发版记录/);
  assert.match(record, /\| Release 运行 \| \[7\]\(https:\/\/example\.org\/7\)，第 2 次尝试，最近一次 26 分钟 \|/);
  assert.match(record, /\| 发布完成时间 \| 2026-12-24T09:30:00Z \|/);
  for (const heading of ["## 时间线", "## 出过的问题", "## 真机升级", "## 这次最费时间的一步"]) assert.ok(record.includes(heading));
  assert.match(releaseRecord({ version: "0.1.3", sha, verification: "失败" }), /\| Release 运行 \| 未找到 \|/);
});
