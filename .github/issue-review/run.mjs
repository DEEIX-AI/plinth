import { execFileSync } from "node:child_process";
import { appendFileSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { context, eligible, publish, request, review } from "./review.mjs";

const model = "@cf/meta/llama-3.3-70b-instruct-fp8-fast";
const repo = "DEEIX-AI/plinth";

function jsonCommand(program, args, input) {
  const output = execFileSync(program, args, {
    input, timeout: 60_000, maxBuffer: 12_000_000, stdio: ["pipe", "pipe", "pipe"], encoding: "utf8",
  });
  return JSON.parse(output);
}

function github(path, body) {
  const args = ["api", "--hostname", "github.com", `repos/${repo}/issues${path}`];
  if (body) args.push("--method", "POST", "--input", "-");
  return jsonCommand("gh", args, JSON.stringify(body));
}

export async function infer(payload, account, token, send = fetch) {
  if (!/^[a-f0-9]{32}$/i.test(account) || !token) throw new Error("Invalid Workers AI configuration");
  const url = `https://api.cloudflare.com/client/v4/accounts/${account}/ai/run/${model}`;
  const res = await send(url, {
    method: "POST", redirect: "error", signal: AbortSignal.timeout(60_000),
    headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error("Workers AI HTTP " + res.status);
  const { success, result } = await res.json();
  if (!success || !result?.response) throw new Error("Missing Workers AI result");
  return result.response;
}

export async function run(env, mode, api = github, generate = infer) {
  const number = env.ISSUE_NUMBER;
  if (!/^[1-9]\d{0,9}$/.test(number)) throw new Error("Expected an issue number");
  const automatic = env.GITHUB_EVENT_NAME === "issues";
  const local = !env.GITHUB_ACTIONS;
  const path = "/" + number;
  const writing = mode === "publish";
  if (writing && (!automatic || local)) throw new Error("Preview cannot publish");
  if (!local && !writing && (!env.CF_ACCOUNT_ID || !env.CF_API_TOKEN)) {
    return "Review skipped. Configure PLINTH_WORKERS_AI_ACCOUNT_ID and PLINTH_WORKERS_AI_TOKEN.";
  }
  if (local && jsonCommand("gh", ["api", "--hostname", "github.com", "repos/" + repo]).visibility !== "public") {
    throw new Error("Local preview requires a public repository");
  }
  const event = automatic ? JSON.parse(readFileSync(env.GITHUB_EVENT_PATH, "utf8")) : null;
  if (event && (event.action !== "opened" || event.issue.number !== Number(number))) {
    throw new Error("Unexpected target");
  }
  const issue = api(path);
  if (issue.repository_url !== `https://api.github.com/repos/${repo}` || issue.number !== Number(number)
      || (event && issue.id !== event.issue.id) || !eligible(issue, automatic)) {
    return "Issue ineligible for review.";
  }
  if (writing) {
    await publish(issue, JSON.parse(env.REVIEW), (target, body) => api(path + "/" + target, body));
    return;
  }
  const recent = api("?state=all&sort=updated&direction=desc&per_page=100");
  const schema = JSON.parse(readFileSync(new URL("../../docs/schemas/config-v1.schema.json", import.meta.url)));
  const data = context(issue, recent, schema);
  const payload = request(data);
  const response = local
    ? jsonCommand("cf", ["ai", "run", model, "--body", JSON.stringify(payload)]).response
    : await generate(payload, env.CF_ACCOUNT_ID, env.CF_API_TOKEN);
  const plan = review(issue, data, response);
  if (!plan) return "No review suggested.";
  if (automatic && !local) {
    appendFileSync(env.GITHUB_OUTPUT, "review=" + JSON.stringify(plan) + "\n");
    return;
  }
  const logo = "https://raw.githubusercontent.com/DEEIX-AI/plinth/dev/.github/assets/brand/mark.svg";
  return [
    `<img src="${logo}" width="32" height="32" align="middle" alt=""> **Plinth Assistant** · Preview · #${number}`,
    plan.comment, `Suggested label · ${plan.label ?? "no change"}`,
  ].join("\n\n");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  if (!env.GITHUB_ACTIONS) env.ISSUE_NUMBER = process.argv[2];
  try {
    const summary = await run(env, process.argv[2]);
    if (summary && env.GITHUB_ACTIONS) appendFileSync(env.GITHUB_STEP_SUMMARY, summary + "\n");
    else if (summary) console.log(summary);
  } catch (error) {
    // Child processes and JSON parser errors can include issue text. Never print them.
    const status = /^Workers AI HTTP \d{3}$/.test(error.message) ? error.message : "Issue review failed";
    console.error(status + ". Check the issue number, credentials, quota and model output.");
    process.exitCode = 1;
  }
}
