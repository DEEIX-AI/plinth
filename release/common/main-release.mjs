import { execFileSync } from "node:child_process";
import { parseArgs } from "node:util";
import { pathToFileURL } from "node:url";
import { appendFileSync } from "node:fs";
import { isPrerelease, workspaceVersion } from "./version.mjs";

// Source inputs describe the run's commit; they must never select another ref
// whose code would execute with this run's cache and signing capabilities.
function releaseSource({ env, sourceSha, releaseTag = env.RELEASE_TAG ?? "" }) {
  if ([env.GITHUB_SHA, sourceSha].some((sha) => !/^[0-9a-f]{40}$/.test(sha ?? ""))) throw new Error("workflow requires an immutable source commit");
  if (sourceSha !== env.GITHUB_SHA) throw new Error("checkout does not match the workflow commit");
  if (env.SOURCE_SHA !== undefined && env.SOURCE_SHA !== sourceSha) throw new Error("requested source does not match the workflow commit");
  const ref = env.GITHUB_REF ?? "";
  if (!ref.startsWith("refs/heads/") && !ref.startsWith("refs/tags/")) throw new Error("expected a branch or tag workflow ref");
  const tag = ref.startsWith("refs/tags/") ? ref.slice("refs/tags/".length) : "";
  if (releaseTag && releaseTag !== tag) throw new Error("release tag does not match the workflow ref; dispatch the workflow on that tag");
  return { sha: sourceSha, releaseTag: tag };
}

export function currentReleaseSource(env = process.env) {
  const sourceSha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  return releaseSource({ env, sourceSha });
}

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
// run takes precedence over an older successful run for that SHA. Pull request runs
// may skip platforms, and a cancelled run (for example a superseded push) proves nothing.
const fullCIEvents = new Set(["push", "workflow_dispatch", "schedule"]);

export function mainCIRun(runs, sha, repository) {
  const matching = runs.filter((run) => run.head_sha === sha && fullCIEvents.has(run.event)
    && run.conclusion !== "cancelled"
    && run.path === ".github/workflows/ci.yml"
    && run.head_repository?.full_name === repository && run.repository?.full_name === repository);
  // Advancing main to a tested dev commit starts a push CI run on main alongside
  // release-start.yml. Do not let that brand-new incomplete main push hide an already
  // recorded full CI run on the same SHA; a completed failure on main still takes precedence.
  return matching.find((run) => !(run.event === "push" && run.head_branch === "main" && run.status !== "completed"))
    ?? matching[0];
}

const requiredJobs = [
  "Changes", "lint (Linux)", "lint (Windows)", "test (macOS)", "test (Linux)", "test (Windows)", "CI",
];

function readPages(endpoint) {
  return JSON.parse(execFileSync("gh", ["api", endpoint, "--paginate", "--slurp"], {
    encoding: "utf8", timeout: 60_000, maxBuffer: 16 * 1024 * 1024,
  }));
}

export function requireReleaseCI({ repository, sha, version, draft = false, read = readPages }) {
  if (draft || isPrerelease(version)) return;
  if (!repository || !/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error("missing repository or release SHA");
  const actions = `repos/${repository}/actions`;
  const runs = read(`${actions}/workflows/ci.yml/runs?head_sha=${sha}&per_page=100`);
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
  // provides Intel coverage, including when reading runs from older workflows
  // where Rosetta ran inside `test (macOS)` instead of `test (macOS Intel)`.
  const intelJobs = jobs.filter((job) => job.name === "test (macOS Intel)");
  if (intelJobs.length > 1 || (intelJobs.length === 1 && (intelJobs[0].run_id !== run.id || intelJobs[0].head_sha !== sha || !passed(intelJobs[0])))) {
    throw new Error(`Missing or unsuccessful CI job test (macOS Intel) for ${sha}: ${run.html_url}`);
  }
  const intelHost = intelJobs[0] ?? jobs.find(job => job.name === "test (macOS)");
  const intel = intelHost.steps?.find(
    step => step.name === "Run Intel Mac platform tests with Rosetta");
  const coverage = intel && passed(intel) ? "passed" : intel?.conclusion === "skipped" ? "skipped" : "not recorded";
  return `Full CI passed for ${sha}: ${run.html_url}\n\nIntel Mac platform tests under Rosetta: ${coverage}.`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { values } = parseArgs({ options: { source: { type: "boolean" } } });
  if (values.source) currentReleaseSource();
  else reportCI();
}

function reportCI() {
  const evidence = requireReleaseCI({
    repository: process.env.GH_REPO, sha: process.env.SOURCE_SHA, version: workspaceVersion(),
  });
  if (evidence) {
    console.log(evidence);
    if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, evidence + "\n");
  }
}
