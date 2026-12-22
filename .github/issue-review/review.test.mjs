import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { context, eligible, publish, request, review } from "./review.mjs";
import { infer, run } from "./run.mjs";

const issue = {
  repository_url: "https://api.github.com/repos/DEEIX-AI/plinth",
  number: 42, id: 1201, state: "open", comments: 0, labels: [], user: { type: "User" },
  title: "[Feature]: 搜索支持排除指定目录", body: "希望仅影响搜索。",
};
const other = { ...issue, number: 31, title: "搜索目录过滤", body: "Unrelated private text" };
const data = context(issue, [other], {});
const answer = { kind: "enhancement", summary: "需要过滤搜索目录。", next: "是否保留文件树中的目录？", related: 31 };
const preview = {
  GITHUB_ACTIONS: "true", GITHUB_EVENT_NAME: "workflow_dispatch", ISSUE_NUMBER: "42",
  CF_ACCOUNT_ID: "a".repeat(32), CF_API_TOKEN: "test-only",
};

test("preview reads only, preserves existing labels and uses real Plinth settings", async () => {
  const get = (path, body) => {
    assert.equal(body, undefined);
    return path === "/42" ? { ...issue, labels: [{ name: "bug" }] } : [other];
  };
  const summary = await run(preview, undefined, get, async payload => {
    const input = JSON.parse(payload.messages[1].content);
    assert.equal(input.settings[0].name, "files.exclude");
    assert.equal(input.language, "Chinese");
    assert.deepEqual(input.issues, [{ number: 31, title: other.title }]);
    assert.equal(payload.response_format.type, "json_schema");
    return JSON.stringify(answer);
  });
  assert.match(summary, /Preview · #42/);
  assert.match(summary, /no change/);
  assert.match(summary, /可能相关的讨论 · #31/);
  await assert.rejects(run(preview, "publish", get), /cannot publish/);
});

test("no inference for missing configuration or excluded issues", async () => {
  const never = () => assert.fail("unexpected request");
  assert.match(await run({ ...preview, CF_API_TOKEN: "" }, undefined, never, never), /skipped/);
  await assert.rejects(run({ ...preview, ISSUE_NUMBER: "42/labels" }, undefined, never), /issue number/);
  for (const patch of [
    { state: "closed" }, { locked: true }, { user: { type: "Bot" } }, { pull_request: {} },
    { repository_url: "https://api.github.com/repos/another/repo" },
    { title: "Security report" }, { body: "漏洞" }, { body: "TOKEN=redacted" },
    { body: "### Pre-submit checklist\n\n[NO-AI]" }, { labels: [{ name: "no-ai" }] },
  ]) {
    const blocked = { ...issue, ...patch };
    assert.match(await run(preview, undefined, () => blocked, never), /ineligible/);
  }
  const hidden = [{ body: "[no-ai]" }, { labels: [{ name: "no-ai" }] }, { body: "漏洞" }];
  assert.deepEqual(context(issue, hidden.map(patch => ({ ...other, ...patch })), {}).issues, []);
});

test("standard bug form is eligible and logs, links, code and user IDs stay out of the request", () => {
  const report = { ...issue, title: "Typing jumps", body: [
    "Steps @person https://example.org/private", "```", "internal", "```", "More steps",
    "### Screenshots or logs", "private-log", "### Pre-submit checklist",
    "- [x] This is not a security vulnerability report.",
  ].join("\n") };
  assert.equal(eligible(report, true), true);
  const input = context(report, [report, other, { ...other, number: 4, title: "Typing", pull_request: {} }], {});
  assert.equal(input.body, "Steps More steps");
  assert.equal(input.language, "English");
  assert.deepEqual(input.issues, []);
  assert.deepEqual(context({ ...report, body: "Text\n~~~log\nhidden" }, [], {}).body, "Text");
});

test("model cannot add arbitrary labels, links, mentions, issue references or multiline content", () => {
  for (const patch of [
    { kind: "P0" }, { related: 999 }, { summary: "@someone" }, { next: "https://example.org" },
    { summary: "<img>" }, { next: "do\nsomething" }, { next: "#4" }, { next: " " },
    { summary: "x".repeat(321) }, { next: "hidden\u202econtrol" },
  ]) assert.throws(() => review(issue, data, { ...answer, ...patch }));
  assert.equal(review(issue, data, { kind: "skip" }), null);
  assert.throws(() => review(issue, data, "not JSON"));
  assert.equal(review(issue, data, { ...answer, kind: "other" }).label, null);
});

test("a standalone follow-up can omit the summary but an empty reply cannot be published", () => {
  const followup = { ...answer, summary: "" };
  assert.match(review(issue, data, followup).comment, /初审\*\*\n\n是否保留/);
  assert.throws(() => review(issue, data, { ...followup, next: "" }));
  assert.throws(() => review(issue, data, { ...followup, next: "@someone" }));
});

test("Cloudflare errors stop after one request with no credential or response text in the error", async () => {
  let calls = 0;
  const send = async (url, options) => {
    calls++;
    assert.equal(options.redirect, "error");
    assert.match(url, /^https:\/\/api\.cloudflare\.com\/client\/v4\/accounts\/[a-f0-9]{32}\/ai\/run\//);
    assert.equal(options.headers.Authorization, "Bearer test-only");
    return new Response("private error", { status: 429 });
  };
  await assert.rejects(infer(request(data), preview.CF_ACCOUNT_ID, preview.CF_API_TOKEN, send),
    { message: "Workers AI HTTP 429" });
  assert.equal(calls, 1);
  const ok = await infer(request(data), preview.CF_ACCOUNT_ID, preview.CF_API_TOKEN,
    async () => Response.json({ success: true, result: { response: answer } }));
  assert.deepEqual(ok, answer);
});

test("automatic review rechecks the target and writes once, only on a matching opened event", async t => {
  const dir = mkdtempSync(join(tmpdir(), "issue-review-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const env = { ...preview, GITHUB_EVENT_NAME: "issues", GITHUB_EVENT_PATH: join(dir, "event"),
    GITHUB_OUTPUT: join(dir, "out") };
  writeFileSync(env.GITHUB_EVENT_PATH, JSON.stringify({ action: "opened", issue }));
  const writes = [];
  const api = (path, body) => {
    if (body) writes.push([path, body]);
    return path === "/42" ? issue : [other];
  };
  await run(env, undefined, api, async () => answer);
  assert.deepEqual(writes, []);
  const output = readFileSync(env.GITHUB_OUTPUT, "utf8").trim();
  assert.match(output, /^review=\{[^\n]+\}$/);
  env.REVIEW = output.slice("review=".length);
  const plan = JSON.parse(env.REVIEW);
  await run(env, "publish", api);
  assert.deepEqual(writes, [
    ["/42/labels", { labels: ["enhancement"] }], ["/42/comments", { body: plan.comment }],
  ]);
  const never = () => assert.fail("unexpected write");
  for (const patch of [{ comments: 1 }, { state: "closed" }, { body: "Edited" }, { id: 1202 },
    { title: "new" }, { labels: [{ name: "bug" }] }]) {
    await publish({ ...issue, ...patch }, plan, never);
  }
  await assert.rejects(publish(issue, { ...plan, label: "P0" }, never));
  await assert.rejects(run({ ...env, ISSUE_NUMBER: "43" }, "publish", never), /Unexpected target/);
});
