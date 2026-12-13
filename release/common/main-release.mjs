import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";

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

export function mainCIRun(runs, sha, branch = "main") {
  // The workflow-runs API lists newest runs first. A newer pending or failed run
  // should take precedence over an older successful run for the same commit.
  return runs.find((run) => run.head_sha === sha && run.head_branch === branch
    && (run.event === "push" || run.event === "workflow_dispatch"));
}

async function waitForMainCI({ GH_REPO: repository, SOURCE_SHA: sha, SOURCE_BRANCH: branch = "main" }) {
  if (!repository || !/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error("missing repository or release SHA");

  const deadline = Date.now() + 25 * 60_000;
  while (Date.now() < deadline) {
    const response = execFileSync("gh", [
      "api", "--method", "GET", `repos/${repository}/actions/workflows/ci.yml/runs`,
      "-f", `branch=${branch}`, "-f", `head_sha=${sha}`,
    ], { encoding: "utf8", timeout: 30_000 });
    const run = mainCIRun(JSON.parse(response).workflow_runs, sha, branch);
    if (run?.status === "completed") {
      if (run.conclusion !== "success") throw new Error(`CI for ${sha} ended with ${run.conclusion}: ${run.html_url}`);
      console.log(`CI passed for ${sha}: ${run.html_url}`);
      return;
    }
    console.log(run ? `Waiting for ${run.html_url} (${run.status})` : `Waiting for ${branch} CI on ${sha}`);
    await sleep(15_000);
  }
  throw new Error(`timed out waiting for ${branch} CI on ${sha}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await waitForMainCI(process.env);
}
