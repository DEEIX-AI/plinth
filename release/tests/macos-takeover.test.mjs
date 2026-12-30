import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const workflow = readFileSync(new URL("../../.github/workflows/ci.yml", import.meta.url), "utf8");
function script(name) {
  const step = workflow.split("      - name: " + name + "\n")[1].split("\n      - name:")[0];
  return step.split("        run: |\n")[1].replace(/^          /gm, "");
}

async function accepted(change = {}) {
  const jobs = [
    { name: "test (macOS)", id: 7, run_attempt: 2, labels: ["macos-15"], runner_id: 0,
      runner_name: "", conclusion: "cancelled", ...change.mac },
    { name: "test (Linux)", conclusion: "success" },
    { name: "test (Windows)", conclusion: change.windows ?? "success" },
  ];
  const states = [...(change.states ?? ["success"])];
  let output = "";
  const env = { GITHUB_API_URL: "https://example.invalid", GITHUB_REPOSITORY: "example/app",
    GITHUB_SHA: "merge", GITHUB_RUN_ID: "5", GITHUB_RUN_ATTEMPT: "2",
    TRUSTED_ID: "9", AUTHOR_ID: change.author ?? "9" };
  const process = { env };
  await runInNewContext(script("Verify manual macOS takeover"), {
    process, console, AbortSignal,
    require(name) {
      if (name === "node:fs") return { appendFileSync: (_, text) => { output += text; } };
      if (name === "node:timers/promises") return { setTimeout: async () => {} };
      throw new Error(name);
    },
    async fetch(url) {
      const path = url.split("/repos/example/app/")[1];
      const data = {
        "actions/runs/5/attempts/2/jobs?per_page=100": { jobs, total_count: jobs.length },
        "check-runs/7/annotations": [{ message: change.note ?? "Not acquired by Runner of type hosted" }],
        "commits/merge/statuses?per_page=100": [{ context: change.context ?? "macos-local/5/2/7",
          creator: { id: change.creator ?? 9 }, state: states[0] }],
      };
      if (path.startsWith("commits/")) states.shift();
      assert.ok(data[path], path);
      return { ok: true, json: () => data[path] };
    },
  });
  assert.equal(process.exitCode, undefined);
  return output === "accepted=true\n";
}

test("accept only an attested shortage for this attempt and merge", async () => {
  assert.ok(await accepted({ states: ["pending", "success"] }));
  for (const change of [
    { note: "Cancelled by user" }, { mac: { conclusion: "failure" } }, { mac: { runner_id: 1 } },
    { windows: "failure" }, { creator: 8 }, { author: "8" }, { states: ["failure"] },
    { context: "macos-local/5/1/7" }, { context: "macos-local/5/2/8" },
  ]) assert.equal(await accepted(change), false, JSON.stringify(change));
});

test("local results never waive other required jobs", () => {
  const needs = {
    changes: { result: "success", outputs: { code: "true", platform: "true", data_compat: "false" } },
    lint: { result: "success" }, test: { result: "cancelled" },
    "test-macos-intel": { result: "success" }, "data-compat": { result: "skipped" },
  };
  function verify(local) {
    const process = { env: { NEEDS: JSON.stringify(needs), LOCAL_MACOS: local } };
    runInNewContext(script("Verify required checks"), { process, console: { log() {} } });
    return process.exitCode;
  }
  assert.equal(verify(""), 1);
  assert.equal(verify("true"), undefined);
  needs["test-macos-intel"].result = "failure";
  assert.equal(verify("true"), 1);
});
