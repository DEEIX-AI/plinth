import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

// GitHub cancels a job after its hosted runner pool fails to pick it up for a while. Only that
// failure is retried automatically. Any other failed job means the run needs a person.
const SHORTAGE = /not acquired by Runner of type hosted/i;
// The CI summary job fails whenever a job it waits for was cancelled. It carries no cause of its own.
const SUMMARY_JOBS = new Set(["CI"]);
export const MAX_ATTEMPTS = 3;

export function shortageRerun({ attempt, jobs, annotations }) {
  if (!Number.isSafeInteger(attempt) || attempt >= MAX_ATTEMPTS) {
    return { rerun: false, reason: `attempt ${attempt} reached the limit of ${MAX_ATTEMPTS}` };
  }
  const unfinished = jobs.filter(job => job.conclusion === "failure" || job.conclusion === "cancelled"
    || job.conclusion === "timed_out");
  const causes = unfinished.filter(job => !SUMMARY_JOBS.has(job.name));
  if (causes.length === 0) return { rerun: false, reason: "no failed or cancelled job" };
  const other = causes.filter(job => job.conclusion !== "cancelled"
    || !(annotations(job.id) ?? []).some(note => SHORTAGE.test(note.message ?? "")));
  if (other.length > 0) {
    return { rerun: false, reason: `needs review: ${other.map(job => `${job.name} (${job.conclusion})`).join(", ")}` };
  }
  return { rerun: true, reason: `runner shortage: ${causes.map(job => job.name).join(", ")}` };
}

function api(endpoint) {
  return JSON.parse(execFileSync("gh", ["api", endpoint, "--paginate", "--slurp"], {
    encoding: "utf8", timeout: 60_000, maxBuffer: 16 * 1024 * 1024,
  }));
}

function main() {
  const { GH_REPO: repo, RUN_ID: id, RUN_ATTEMPT: attemptText, GITHUB_STEP_SUMMARY: summary } = process.env;
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo ?? "") || !/^\d+$/.test(id ?? "") || !/^\d+$/.test(attemptText ?? "")) {
    throw new Error("GH_REPO, RUN_ID and RUN_ATTEMPT are required");
  }
  const attempt = Number(attemptText);
  const jobs = api(`repos/${repo}/actions/runs/${id}/attempts/${attempt}/jobs?per_page=100`)
    .flatMap(page => page.jobs);
  const decision = shortageRerun({
    attempt, jobs, annotations: jobId => api(`repos/${repo}/check-runs/${jobId}/annotations?per_page=100`).flat(),
  });
  const line = `Run ${id} attempt ${attempt}: ${decision.rerun ? "rerunning failed jobs" : "left alone"} (${decision.reason}).`;
  console.log(line);
  if (summary) appendFileSync(summary, line + "\n");
  if (decision.rerun) execFileSync("gh", ["run", "rerun", id, "--failed", "-R", repo], { stdio: "inherit" });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
