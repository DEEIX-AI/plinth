import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { requireReleaseCI } from "./main-release.mjs";
import { parseSemver, workspaceVersion } from "./version.mjs";

// Decide whether the new head of main starts a release. Throws when the push cannot be a release.
export function startPlan({ event, version, sha, tagExists, onDev, ciEvidence }) {
  parseSemver(version);
  if (!/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error("missing the commit of main");
  if (!onDev) throw new Error(`main moved to ${sha}, which is not on dev. Advance main only to commits on dev.`);
  if (tagExists) {
    if (event === "push") throw new Error(`v${version} is already released. Raise VERSION on dev before advancing main.`);
    return { version: "", note: `v${version} already exists; nothing to start.` };
  }
  // Stable releases need full CI on this commit. Checking here saves a 25-minute build that
  // publication would reject.
  const evidence = ciEvidence();
  return { version, note: evidence ? `${evidence}\n\nStarting v${version}.` : `Starting v${version}.` };
}

function gh(args) {
  return execFileSync("gh", args, { encoding: "utf8", timeout: 60_000, stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function tagExists(repository, version) {
  try {
    gh(["api", `repos/${repository}/git/ref/tags/v${version}`, "--silent"]);
    return true;
  } catch (error) {
    if (/HTTP 404/.test(String(error.stderr ?? error.message))) return false;
    throw error;
  }
}

function main() {
  const { GH_REPO: repository, GITHUB_SHA: sha, GITHUB_EVENT_NAME: event } = process.env;
  const version = workspaceVersion();
  const onDev = gh(["api", `repos/${repository}/compare/${sha}...dev`, "--jq", ".merge_base_commit.sha"]) === sha;
  const plan = startPlan({
    event, version, sha, onDev, tagExists: tagExists(repository, version),
    ciEvidence: () => requireReleaseCI({ repository, sha, version }),
  });
  console.log(plan.note);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, plan.note + "\n");
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `version=${plan.version}\n`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main();
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exitCode = 1;
  }
}
