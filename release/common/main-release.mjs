import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { appendFileSync } from "node:fs";
import { isPrerelease, workspaceVersion } from "./version.mjs";

export function mainReleaseTag({ ref, event, sha, version, expectedSha, expectedVersion, existingTag }) {
  if (!expectedSha && !expectedVersion) return "";
  const allowedRef = ref === "refs/heads/main" || (typeof ref === "string" && ref.startsWith("refs/heads/release/"));
  if (!allowedRef || event !== "workflow_dispatch" || existingTag) {
    throw new Error("a new release must be dispatched on main or release/* with no existing tag input");
  }
  if (!/^[0-9a-f]{40}$/.test(expectedSha ?? "") || expectedSha !== sha) {
    throw new Error("the workflow commit does not match the approved release SHA");
  }
  if (!expectedVersion || expectedVersion !== version) {
    throw new Error("VERSION does not match the approved release version");
  }
  return `v${version}`;
}

// Tags and source branches may point at the same commit. A newer pending or failed
// run takes precedence over an older successful run for that SHA.
export function mainCIRun(runs, sha, repository) {
  return runs.find((run) => run.head_sha === sha && run.event === "workflow_dispatch"
    && run.path === ".github/workflows/ci.yml"
    && run.head_repository?.full_name === repository && run.repository?.full_name === repository);
}

const requiredJobs = [
  "Changes", "lint (Linux)", "lint (Windows)", "test (macOS)", "test (Linux)", "test (Windows)", "CI",
];

function readPages(endpoint) {
  return JSON.parse(execFileSync("gh", ["api", endpoint, "--paginate", "--slurp"], {
    encoding: "utf8", timeout: 60_000, maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, GH_TOKEN: process.env.SOURCE_GH_TOKEN || process.env.GH_TOKEN },
  }));
}

export function requireReleaseCI({ repository, sha, version, draft = false, read = readPages }) {
  if (draft || isPrerelease(version)) return;
  if (!repository || !/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error("missing repository or release SHA");
  const actions = `repos/${repository}/actions`;
  const runs = read(`${actions}/workflows/ci.yml/runs?event=workflow_dispatch&head_sha=${sha}&per_page=100`);
  const run = mainCIRun(runs.flatMap((page) => page.workflow_runs), sha, repository);
  if (!run) throw new Error(`Run full ci.yml in ${repository} on ${sha} before publishing`);
  const passed = (item) => item.status === "completed" && item.conclusion === "success";
  if (!passed(run) || !Number.isSafeInteger(run.id)) {
    throw new Error(`CI for ${sha} is ${run.conclusion ?? run.status}: ${run.html_url}`);
  }
  const pages = read(`${actions}/runs/${run.id}/jobs?filter=latest&per_page=100`);
  const jobs = pages.flatMap((page) => page.jobs);
  for (const name of requiredJobs) {
    const named = jobs.filter((job) => job.name === name);
    if (named.length !== 1 || named[0].run_id !== run.id || named[0].head_sha !== sha || !passed(named[0])) {
      throw new Error(`Missing or unsuccessful CI job ${name} for ${sha}: ${run.html_url}`);
    }
  }
  // The macOS job can succeed without Rosetta. Only an executed test step
  // provides Intel coverage, including when reading runs from older workflows.
  const intel = jobs.find(job => job.name === "test (macOS)").steps?.find(
    step => step.name === "Run Intel Mac platform tests with Rosetta");
  const coverage = intel && passed(intel) ? "passed" : intel?.conclusion === "skipped" ? "skipped" : "not recorded";
  return `Full CI passed for ${sha}: ${run.html_url}\n\nIntel Mac platform tests under Rosetta: ${coverage}.`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const evidence = requireReleaseCI({
    repository: process.env.GH_REPO, sha: process.env.SOURCE_SHA, version: workspaceVersion(),
  });
  if (evidence) {
    console.log(evidence);
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, evidence + "\n");
  }
}
