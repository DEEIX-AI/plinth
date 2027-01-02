import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";

import { buildPlan, releasePlatforms } from "../common/collect-assets.mjs";
import { root, workspaceVersion } from "../common/version.mjs";

for (const version of ["0.0.11", "0.1.0-beta.7", "0.1.0", "0.1.1"]) {
  test(`build plan for ${version} has distinct uploads and builds each download once`, () => {
    const uploads = new Set();
    for (const platform of releasePlatforms) {
      const plan = buildPlan(platform, version);
      assert.equal(plan.artifact, `release-assets-${platform}`);
      assert.ok(!uploads.has(plan.artifact), plan.artifact);
      uploads.add(plan.artifact);
      const linux = platform.startsWith("linux-");
      assert.equal(plan.deb, linux);
      assert.equal(plan.rpm, linux);
      assert.equal(plan.arch, linux && !version.includes("-"));
      assert.equal(plan.portable, platform.startsWith("windows-"));
    }
    assert.equal(uploads.size, 6);
  });
}

test("the plan CLI uses the same version as signing and staging", () => {
  const version = workspaceVersion();
  const plan = execFileSync(process.execPath, ["release/common/collect-assets.mjs", "--plan", "--platform", "linux-x64"], {
    cwd: root, encoding: "utf8",
  });
  const actual = Object.fromEntries(plan.trim().split("\n").map(line => line.split("=")));
  for (const [key, value] of Object.entries(buildPlan("linux-x64", version))) {
    assert.equal(actual[key], String(value));
  }
});

test("the plan rejects unknown targets, staging options", () => {
  assert.throws(() => buildPlan("linux-unknown", "0.1.0", "unified"), /unsupported release platform/);
  const mixed = spawnSync(process.execPath, [
    "release/common/collect-assets.mjs", "--plan", "--platform", "linux-x64", "--out", "out",
  ], { cwd: root, encoding: "utf8" });
  assert.equal(mixed.status, 1);
  assert.match(mixed.stderr, /--plan cannot stage assets/);
});

// Parse the real workflow steps, not comments or occurrences of a template in the file.
// Ruby's standard library is available on the hosted Linux runner. No npm install is needed.
function workflows(t, full = false) {
  const files = ["release", "release-prepare", "release-macos", "release-linux", "release-windows", "ci", "release-sync-website", "dev-build", "rerun-shortage", "release-start"];
  const result = spawnSync("ruby", ["--disable-gems", "-rjson", "-ryaml", "-e",
    'puts JSON.generate(ARGV.map { |file| YAML.safe_load(File.read(file)) })',
    ...files.map(file => join(root, ".github/workflows", file + ".yml"))], { encoding: "utf8" });
  if (result.error?.code === "ENOENT" && !process.env.GITHUB_ACTIONS) {
    t.skip("Ruby is needed to parse the workflow YAML. CI runs this check on Linux.");
    return;
  }
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  const jobs = JSON.parse(result.stdout);
  return Object.fromEntries(files.map((file, i) => [file.replace(/^release-/, ""), full ? jobs[i] : jobs[i].jobs]));
}

test("dev builds record the first-parent count and SHA without changing release state", t => {
  const flow = workflows(t, true)?.["dev-build"];
  if (!flow) return;
  assert.deepEqual(flow.on ?? flow.true, { push: { branches: ["dev"] } });
  assert.deepEqual(flow.permissions, { contents: "read" });
  assert.equal(flow.concurrency, undefined);
  const [checkout, record] = flow.jobs.record.steps;
  assert.equal(checkout.with.ref, "$" + "{{ github.sha }}");
  assert.equal(checkout.with["fetch-depth"], 0);
  assert.equal(checkout.with["persist-credentials"], false);

  const cwd = mkdtempSync(join(tmpdir(), "plinth-dev-build-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const summary = join(cwd, ".git", "summary");
  const env = { PATH: process.env.PATH, HOME: cwd, GIT_CONFIG_NOSYSTEM: "1", GITHUB_STEP_SUMMARY: summary };
  const git = (...args) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  const run = sha => spawnSync("bash", ["-c", record.run], { cwd, env: { ...env, GITHUB_SHA: sha }, encoding: "utf8" });
  git("init", "-q", "-b", "dev");
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.invalid");
  writeFileSync(join(cwd, "VERSION"), "0.1.0\n");
  git("add", "VERSION");
  git("commit", "-qm", "chore: initialize");
  const base = git("rev-parse", "HEAD");
  git("switch", "-qc", "feature");
  for (const subject of ["one", "two"]) git("commit", "--allow-empty", "-qm", subject);
  git("switch", "-q", "dev");
  git("merge", "--no-ff", "-qm", "merge feature", "feature");
  const merged = git("rev-parse", "HEAD");
  assert.notEqual(run(base).status, 0);
  for (let attempt = 0; attempt < 2; attempt++) {
    const result = run(merged);
    assert.equal(result.status, 0, result.stderr);
    assert.ok(result.stdout.includes("0.1.0 (2)"));
    assert.ok(result.stdout.includes(merged));
  }
  // Recording a build must also work when VERSION contains a prerelease suffix.
  writeFileSync(join(cwd, "VERSION"), "0.1.1-beta.1\n");
  git("commit", "-qam", "squashed change");
  const next = git("rev-parse", "HEAD");
  assert.equal(run(next).status, 0);
  const log = readFileSync(summary, "utf8");
  assert.equal(log.split(merged).length, 3);
  assert.ok(log.includes("0.1.1-beta.1 (3)") && log.includes(next));
  assert.equal(git("status", "--porcelain"), "");
  assert.equal(git("tag"), "");
});

function checkWorkflows({ release: parent, prepare, macos, linux, windows }) {
  assert.equal(parent.publish.if, "needs.prepare.outputs.release-tag != ''");
  assert.doesNotMatch(JSON.stringify({ parent, prepare, macos, linux, windows }), /update-track|PLINTH_UPDATE_TRACK|matrix\.track/);
  const keys = prepare.resolve.steps.find(step => step.run === "node release/common/sign-updates.mjs --check-key").env;
  assert.deepEqual(keys, { PLINTH_UPDATE_PRIVATE_KEY: "${{ secrets.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY }}" });
  for (const name of ["prepare", "macos", "linux", "windows"]) {
    assert.equal(parent[name].secrets?.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY,
      "${{ secrets.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY }}", name + " must pass the named signer");
  }
  assert.doesNotMatch(JSON.stringify(parent), /PLINTH_(?:LEGACY_)?UPDATE_PRIVATE_KEY/);
  assert.doesNotMatch(JSON.stringify([parent.publish, parent.dispatch]), /UPDATE_PRIVATE_KEY/);
  const targets = [];
  for (const [os, { build }] of Object.entries({ macos, linux, windows })) {
    const job = parent[os];
    assert.ok(parent.publish.needs.includes(os));
    assert.deepEqual(Object.keys(job.strategy?.matrix ?? {}), os === "macos" ? [] : ["arch"]);
    assert.equal(job.uses, `./.github/workflows/release-${os}.yml`);
    if (os === "macos") {
      assert.equal(build.env.PLATFORM, "${{ matrix.platform }}");
      assert.deepEqual(Object.keys(build.strategy.matrix), ["include"]);
      targets.push(...build.strategy.matrix.include.map(row => row.platform));
    } else {
      assert.equal(job.with.arch, "${{ matrix.arch }}");
      assert.equal(build.env.PLATFORM, os + "-${{ inputs.arch }}");
      targets.push(...job.strategy.matrix.arch.map(arch => os + "-" + arch));
    }
    const signing = build.steps.filter(s => s.env?.PLINTH_UPDATE_PRIVATE_KEY);
    assert.equal(signing.length, 1);
    assert.equal(signing[0].env.PLINTH_UPDATE_PRIVATE_KEY,
      "${{ secrets.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY }}");
    const plan = build.steps.find(s => s.id === "plan");
    assert.equal(plan.if, undefined);
    assert.match(plan.run, /^\s*node release\/common\/collect-assets\.mjs --platform "\$PLATFORM" --plan >> "\$GITHUB_OUTPUT"$/m);
    const uploads = build.steps.filter(s => s.uses?.startsWith("actions/upload-artifact@"));
    assert.equal(uploads.length, 1);
    assert.equal(uploads[0].if, undefined);
    assert.equal(uploads[0].with.name, "${{ steps.plan.outputs.artifact }}", os + " must use the planned artifact name");
    assert.ok(build.steps.indexOf(plan) < build.steps.indexOf(uploads[0]));
  }
  assert.deepEqual(targets.sort(), [...releasePlatforms].sort(), "unexpected release targets");
  const linuxStep = cmd => linux.build.steps.find(s => s.run?.includes(cmd));
  for (const [cmd, flag] of [["arch/package.sh", "arch"], ["rpm/package.sh", "rpm"], ["dpkg-deb --info", "deb"]]) {
    assert.equal(linuxStep(cmd).if, "steps.plan.outputs." + flag + " == 'true'");
  }
  assert.equal(linuxStep("release/linux/package.sh").env.PLINTH_BUILD_DEB, "${{ steps.plan.outputs.deb }}");
  const windowsStep = cmd => windows.build.steps.find(s => s.run?.includes(cmd));
  const compile = windowsStep("bash release/build.sh");
  const runtime = windowsStep("release/windows/verify-runtime.ps1");
  assert.match(compile.run, /[+]crt-static/);
  assert.ok(runtime && !runtime.if, "verify the Windows runtime on both architectures");
  assert.ok(windows.build.steps.indexOf(compile) < windows.build.steps.indexOf(runtime));
  assert.ok(windows.build.steps.indexOf(runtime) < windows.build.steps.indexOf(windowsStep("-Phase installers")));
  assert.equal(windowsStep("-Phase portable").if, "steps.plan.outputs.portable == 'true'");
  assert.equal(windowsStep("release/windows/verify.ps1").env.PLINTH_VERIFY_PORTABLE, "${{ steps.plan.outputs.portable }}");
  assert.equal(windowsStep("-Phase installers").if, undefined);
  assert.equal(windowsStep("release/windows/verify.ps1").if, undefined);
}

test("all native jobs consume the plan and reject missing or colliding architectures", t => {
  const jobs = workflows(t);
  if (!jobs) return;
  checkWorkflows(jobs);
  for (const name of ["prepare", "macos", "linux", "windows"]) {
    const missing = structuredClone(jobs);
    delete missing.release[name].secrets.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY;
    assert.throws(() => checkWorkflows(missing), /must pass the named signer/);
  }
  const duplicate = structuredClone(jobs);
  duplicate.release.linux.strategy.matrix.arch = ["x64", "x64"];
  assert.throws(() => checkWorkflows(duplicate), /unexpected release targets/);
  for (const os of ["macos", "linux", "windows"]) {
    const wrongName = structuredClone(jobs);
    const upload = wrongName[os].build.steps.find(s => s.uses?.startsWith("actions/upload-artifact@"));
    upload.with.name = "release-assets-" + os;
    assert.throws(() => checkWorkflows(wrongName), /planned artifact name/);
  }
});

test("the CI summary requires exactly the jobs selected by Changes", t => {
  const ci = workflows(t)?.ci;
  if (!ci) return;
  const step = ci.result.steps.at(-1);
  assert.equal(step.shell, "node {0}");
  assert.equal(step.env.NEEDS, "$" + "{{ toJSON(needs) }}");
  assert.match(ci["data-compat"].if, /needs\.changes\.outputs\.data_compat/);
  const plan = (code, platform, compat) => ({
    changes: { result: "success", outputs: {
      code: String(code), platform: String(platform), data_compat: String(compat),
    } },
    lint: { result: code ? "success" : "skipped" },
    test: { result: code ? "success" : "skipped" },
    "test-macos-intel": { result: platform ? "success" : "skipped" },
    "data-compat": { result: compat ? "success" : "skipped" },
  });
  function check(needs, expected) {
    const result = spawnSync(process.execPath, ["-e", step.run], {
      env: { NEEDS: JSON.stringify(needs) }, encoding: "utf8",
    });
    assert.equal(result.status, expected, JSON.stringify(needs) + "\n" + result.stdout + result.stderr);
  }

  // Draft or docs only, fast PR, full PR or push, scheduled or opt-in compatibility run.
  for (const needs of [plan(false, false, false), plan(true, false, false),
    plan(true, true, false), plan(true, true, true)]) {
    check(needs, 0);
  }
  const full = plan(true, true, false);
  // #416 and #526 both had a hosted runner shortage, reported as abandoned.
  for (const job of ["test", "test-macos-intel"]) {
    check({ ...full, [job]: { result: "abandoned" } }, 1);
  }
  for (const result of ["skipped", "cancelled", "failure", "", "unknown", null]) {
    check({ ...full, lint: { result } }, 1);
  }
  check({ ...full, changes: { ...full.changes, result: "failure" } }, 1);
  check({ ...full, test: undefined }, 1);
  check({ ...full, "data-compat": { result: "failure" } }, 1);
  check({ ...plan(true, true, true), "data-compat": { result: "skipped" } }, 1);
  const incomplete = plan(true, true, false);
  delete incomplete.changes.outputs.platform;
  check(incomplete, 1);
});

test("Quick Look changes run native and Rosetta previews and ship the renderer", t => {
  const jobs = workflows(t);
  if (!jobs) return;
  const steps = jobs.ci.test.steps;
  const intelJob = jobs.ci["test-macos-intel"];
  const intelSteps = intelJob?.steps ?? [];
  const filter = Object.values(jobs.ci).flatMap(job => job.steps ?? []).find(step => step.run?.includes("platform_files="));
  for (const path of ["plinth-quicklook/", "plinth-markdown/src/html.rs", "plinth-preview/src/export/", "plinth-preview/src/image.rs"]) {
    assert.ok(filter?.run.includes("crates/" + path), "Missing Quick Look CI input " + path);
  }
  const script = "bash xtask/scripts/check-quick-look.sh";
  assert.equal(steps.find(s => s.run === script)?.if, "runner.os == 'macOS'");
  assert.equal(intelJob?.if, "needs.changes.outputs.code == 'true' && needs.changes.outputs.platform == 'true'");
  assert.ok(jobs.ci.result.needs.includes("test-macos-intel"));
  assert.equal(intelSteps.find(s => s.run === script + " x86_64")?.if, "steps.rosetta.outputs.available == 'true'");
  const build = jobs.macos.build.steps.find(s => s.name === "Compile");
  assert.match(build.run, /release\/build\.sh .* -p plinth-quicklook/);
});

test("the Intel CI step rejects an empty test selection and records real coverage", { skip: process.platform === "win32" }, t => {
  const jobs = workflows(t);
  if (!jobs) return;
  const step = jobs.ci["test-macos-intel"].steps.find(s => s.name === "Run Intel Mac platform tests with Rosetta");
  assert.equal(step.if, "steps.rosetta.outputs.available == 'true'");
  const dir = mkdtempSync(join(tmpdir(), "plinth intel "));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const run = (count, code) => spawnSync("/bin/bash", ["-eo", "pipefail", "-c", `
    rustup() { :; }
    cargo() { echo "test result: ok. ${count} passed; 0 failed"; return ${code}; }
    ${step.run}`], {
    env: { PATH: "/usr/bin:/bin", RUNNER_TEMP: dir, GITHUB_STEP_SUMMARY: join(dir, "summary") },
    encoding: "utf8",
  });
  assert.equal(run(0, 0).status, 1);
  assert.notEqual(run(10, 1).status, 0);
  assert.equal(run(10, 0).status, 0);
  assert.match(readFileSync(join(dir, "summary"), "utf8"), /10 passed/);
});

test("PR checks cover licensing, embedded Markdown and all native update paths", { skip: process.platform === "win32" }, t => {
  const jobs = workflows(t);
  if (!jobs) return;
  const { run } = jobs.ci.changes.steps.find(step => step.id === "diff");
  const cwd = mkdtempSync(join(tmpdir(), "plinth-changes-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const output = join(cwd, "output");
  const env = { PATH: process.env.PATH, HOME: cwd, GIT_CONFIG_NOSYSTEM: "1",
    GITHUB_EVENT_NAME: "pull_request", GITHUB_OUTPUT: output, IS_DRAFT: "false", HAS_FULL_LABEL: "false" };
  const git = (...args) => execFileSync("git", args, { cwd, env, encoding: "utf8" }).trim();
  git("init", "-q");
  git("config", "user.name", "Test");
  git("config", "user.email", "test@example.invalid");
  git("commit", "--allow-empty", "-qm", "chore: initialize");
  const native = [
    ".github/workflows/release-sync-website.yml", "crates/plinth-update/src/lib.rs",
    "crates/plinth-app/src/update_feed.rs", "crates/plinth-app/src/updates.rs",
    "crates/plinth-app/src/updates/installer.rs", "xtask/src/verify_updates.rs",
  ];
  const guides = ["README.md", "docs/zh-CN/README.md"];
  const embedded = [
    "docs/changelog/en.md", "docs/changelog/zh-CN.md",
    "crates/plinth-web/assets/en/Acoustics/STFT & Window Functions.md",
    "crates/plinth-app/testdata/theme-reading.md", "crates/plinth-theme/testdata/plinth.ash/theme.toml",
  ];
  for (const file of [...guides, "LICENSE", "NOTICE", "bucket/plinth.json", ...embedded, ...native]) {
    mkdirSync(dirname(join(cwd, file)), { recursive: true });
    writeFileSync(join(cwd, file), "changed");
    git("add", file);
    git("commit", "-qm", "test: change a single file");
    writeFileSync(output, "");
    // Only stub the crate selector. Run the workflow's path filters against real Git trees.
    execFileSync("/bin/bash", ["-eo", "pipefail", "-c", `python3() { echo --workspace; }\n${run}`],
      { cwd, env: { ...env, BASE: "HEAD^", HEAD: "HEAD" } });
    const fields = Object.fromEntries(readFileSync(output, "utf8").trim().split("\n").map(line => line.split("=")));
    assert.equal(fields.code, String(!guides.includes(file)), file);
    assert.equal(fields.platform, String(native.includes(file)), file);
  }
});

test("public pull requests run read-only CI and releases use protected jobs", t => {
  const flows = workflows(t, true);
  if (!flows) return;
  assert.equal(existsSync(join(root, ".github/workflows/auto-close-pr.yml")), false);
  const events = workflow => workflow.on ?? workflow.true; // Psych may parse 'on' as a boolean.
  assert.deepEqual(Object.keys(events(flows.ci)).sort(), ["pull_request", "push", "schedule", "workflow_dispatch"]);
  assert.deepEqual(flows.ci.permissions, { contents: "read" });
  assert.ok(events(flows.ci).pull_request.types.includes("ready_for_review"));
  assert.doesNotMatch(JSON.stringify(flows.ci.jobs), /secrets[.\[]|pull_request_target/);
  for (const job of Object.values(flows.ci.jobs)) {
    for (const step of job.steps.filter(s => s.uses?.startsWith("actions/checkout@"))) {
      assert.equal(step.with?.["persist-credentials"], false);
    }
  }
  const parent = flows.release.jobs;
  assert.deepEqual(Object.keys(events(flows.release)).sort(), ["push", "workflow_dispatch"]);
  for (const name of ["dispatch", "prepare"]) assert.match(parent[name].if, /github.repository == 'DEEIX-AI\/plinth'/);
  for (const [name, job] of Object.entries({ prepare: "resolve", macos: "build", linux: "build", windows: "build" })) {
    assert.deepEqual(Object.keys(events(flows[name])), ["workflow_call"]);
    assert.equal(flows[name].jobs[job].environment, "signing");
    const declared = events(flows[name]).workflow_call.secrets;
    assert.equal(declared.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY.required, true);
    assert.equal(JSON.stringify(flows[name].jobs).match(/secrets\.PLINTH_UNIFIED_UPDATE_PRIVATE_KEY/g)?.length, 1);
    assert.deepEqual(Object.keys(parent[name].secrets ?? {}).sort(), Object.keys(declared).sort());
    for (const secret of Object.keys(declared)) {
      assert.equal(parent[name].secrets[secret], "$" + "{{ secrets." + secret + " }}");
      assert.doesNotMatch(secret, /CLOUDFLARE|SITE_SYNC|PUBLIC_RELEASE_TOKEN/);
    }
  }
  // A draft must not satisfy the required Publish release check on main.
  assert.equal(parent.publish.name, "${{ inputs.draft && 'Upload release draft' || 'Publish release' }}");
  assert.equal(parent.publish.environment, "release");
  const upload = parent.publish.steps.find(s => s.name === "Upload release assets");
  assert.equal(upload.env.GH_TOKEN, "${{ secrets.GITHUB_TOKEN }}");
  const mirrorSteps = parent.publish.steps.filter(step => step.run?.includes("sync-r2.mjs"));
  assert.equal(mirrorSteps.length, 1);
  const [mirror] = mirrorSteps;
  assert.ok(parent.publish.steps.indexOf(mirror) > parent.publish.steps.indexOf(upload));
  assert.equal(mirror.env.CLOUDFLARE_ACCOUNT_ID, "${{ vars.CLOUDFLARE_ACCOUNT_ID }}");
  assert.equal(mirror.env.R2_BUCKET, "${{ vars.R2_BUCKET }}");
  assert.equal(mirror.env.AWS_ACCESS_KEY_ID, "${{ secrets.R2_ACCESS_KEY_ID }}");
  assert.equal(mirror.env.AWS_SECRET_ACCESS_KEY, "${{ secrets.R2_SECRET_ACCESS_KEY }}");
  assert.match(mirror.run, /if ! timeout .*sync-r2\.mjs.*; then[\s\S]*::warning::[\s\S]*GITHUB_STEP_SUMMARY/);
  assert.doesNotMatch(JSON.stringify(parent), /CLOUDFLARE_API_TOKEN/);
  assert.equal(JSON.stringify(parent).match(/secrets\.R2_/g)?.length, 2);
  assert.doesNotMatch(JSON.stringify(flows), /PUBLIC_RELEASE_TOKEN|DRAFTS_TOKEN/);
  const verify = parent.verify;
  assert.deepEqual(verify.needs, ["prepare", "publish"]);
  assert.equal(verify.if, "needs.prepare.outputs.release-tag != '' && !inputs.draft");
  assert.deepEqual(verify.permissions, { contents: "read" });
  assert.equal(verify.environment, undefined);
  assert.equal(verify.steps[0].with["persist-credentials"], false);
  assert.doesNotMatch(JSON.stringify(verify), /secrets\.|--repair/);
  const check = verify.steps.at(-1);
  assert.equal(check.env.RELEASE_TAG, "${{ needs.prepare.outputs.release-tag }}");
  assert.equal(check.env.SOURCE_SHA, "${{ needs.prepare.outputs.source-sha }}");
  assert.equal(check.env.GITHUB_API_TOKEN, "${{ github.token }}");
  assert.match(check.run, /--skip-r2 --report-feed-challenges/);
  assert.match(check.run, /verify-published\.mjs --tag "\$RELEASE_TAG" --sha "\$SOURCE_SHA"/);
  const website = parent.website;
  assert.deepEqual(website.needs, ["prepare", "publish", "verify", "promote"]);
  assert.deepEqual(website.permissions, { actions: "write" });
  assert.match(website.if, /needs.verify.result == 'success'/);
  assert.match(website.if, /needs.promote.result == 'success'/);
  assert.match(website.if, /!inputs.draft/);
  assert.match(website.if, /github-only == 'false'/);
  assert.match(website.if, /create-tag == 'true'/);
  assert.doesNotMatch(JSON.stringify(website), /SITE_SYNC_TOKEN|checkout/);
  assert.match(website.steps[0].run, /gh workflow run release-sync-website.yml --ref main/);
  assert.equal(website.steps[0].env.SOURCE_SHA, "${{ needs.prepare.outputs.source-sha }}");
  assert.match(website.steps[0].run, /-f "expected_sha=\$SOURCE_SHA"/);
  const site = flows["sync-website"];
  assert.deepEqual(Object.keys(events(site)), ["workflow_dispatch"]);
  assert.deepEqual(site.permissions, { contents: "read" });
  assert.deepEqual(Object.keys(site.jobs), ["notify"]);
  const notify = site.jobs.notify;
  assert.match(notify.if, /github.repository == 'DEEIX-AI\/plinth'/);
  assert.match(notify.if, /github.ref_protected && github.ref == 'refs\/heads\/main'/);
  assert.equal(notify.environment, "website");
  assert.equal(notify.steps[0].with["persist-credentials"], false);
  const resolve = notify.steps.find(s => s.id === "resolve");
  assert.match(resolve.run, /websiteRelease/);
  assert.equal(resolve.env.EXPECTED_SHA, "${{ inputs.expected_sha }}");
  // The website repository builds and writes its own files; this repository only sends the event.
  const serialized = JSON.stringify(site);
  assert.doesNotMatch(serialized, /PLINTH_WEBSITE_PUSH_TOKEN|PLINTH_SITE_SYNC_TOKEN|cargo|build\.sh|git push/);
  const dispatch = notify.steps.at(-1);
  assert.equal(dispatch.env.GH_TOKEN, "${{ steps.dispatch_token.outputs.token }}");
  assert.equal(dispatch.env.SOURCE_SHA, "${{ steps.resolve.outputs.sha }}");
});

test("only verified stable releases dispatch official language packs", t => {
  const flows = workflows(t);
  if (!flows) return;
  const job = flows.release["language-packs"];
  assert.deepEqual(job.needs, ["prepare", "publish", "verify", "promote"]);
  for (const condition of ["!inputs.draft", "github.ref_protected", "create-tag == 'true'",
    "!contains(needs.prepare.outputs.release-tag, '-')", "needs.publish.result == 'success'",
    "needs.verify.result == 'success'", "needs.promote.result == 'success'"]) {
    assert.ok(job.if.includes(condition), condition);
  }
  assert.deepEqual(job.permissions, { "id-token": "write" });
  assert.equal(job.environment, "language-packs");
  const step = job.steps.at(-1);
  assert.equal(step.env.GH_TOKEN, "${{ steps.dispatch_token.outputs.token }}");
  assert.equal(step.env.RELEASE_TAG, "${{ needs.prepare.outputs.release-tag }}");
  const run = (tag, token) => spawnSync("bash", ["-eu", "-c", 'gh() { echo "$@"; }\n' + step.run],
    { encoding: "utf8", env: { GH_TOKEN: token, RELEASE_TAG: tag, GITHUB_STEP_SUMMARY: "/dev/null" } });
  assert.equal(run("v0.1.3-beta.1", "test").status, 1);
  const fallback = run("v0.1.3", "");
  assert.equal(fallback.status, 0);
  assert.match(fallback.stdout, /hourly Catalog/);
  assert.doesNotMatch(fallback.stdout, /workflow run/);
  const sent = run("v0.1.3", "test");
  assert.equal(sent.status, 0, sent.stderr);
  assert.equal(sent.stdout.trim(), "workflow run catalog.yml --repo DEEIX-AI/plinth-extensions --ref main -f release_tag=v0.1.3");
});

test("release App tokens use OIDC and limit each request to its target", t => {
  const flows = workflows(t);
  if (!flows) return;
  for (const [job, repo] of [[flows["sync-website"].notify, "plinth-website"],
    [flows.release["language-packs"], "plinth-extensions"]]) {
    assert.equal(job.permissions["id-token"], "write");
    const token = job.steps.at(-2);
    assert.equal(token.id, "dispatch_token");
    assert.match(token.uses, /^actions\/create-github-app-token@[a-f0-9]{40}$/);
    assert.equal(token.if, "github.ref == 'refs/heads/main' && vars.PLINTH_RELEASE_APP_CLIENT_ID != ''");
    assert.deepEqual(token.with, {
      "client-id": "${{ vars.PLINTH_RELEASE_APP_CLIENT_ID }}", owner: "DEEIX-AI",
      repositories: repo, "permission-actions": "write",
    });
  }
});

test("website dispatch needs a separate repository and skips without a token", t => {
  const flows = workflows(t);
  if (!flows) return;
  const step = flows["sync-website"].notify.steps.at(-1);
  const run = overrides => spawnSync("/bin/bash", ["-eo", "pipefail", "-c", `gh() { echo "gh $*"; }\n${step.run}`], {
    encoding: "utf8", env: {
      PATH: process.env.PATH, GITHUB_REPOSITORY: "org/source", GITHUB_STEP_SUMMARY: "/dev/null",
      GH_TOKEN: "token", SITE_REPO: "DEEIX-AI/plinth-website", RELEASE_TAG: "v0.1.0", SOURCE_SHA: "a".repeat(40), ...overrides,
    },
  });
  for (const unset of [{ GH_TOKEN: "" }, { SITE_REPO: "" }]) {
    const skipped = run(unset);
    assert.equal(skipped.status, 0, skipped.stderr);
    assert.doesNotMatch(skipped.stdout, /gh /);
    assert.match(skipped.stdout, /hourly sync/);
  }
  for (const invalid of [{ SITE_REPO: "ORG/Source" }, { SITE_REPO: "org/site/extra" }, { SITE_REPO: "org/site\nx=y" }]) {
    const rejected = run(invalid);
    assert.notEqual(rejected.status, 0);
    assert.doesNotMatch(rejected.stdout, /gh /);
  }
  const sent = run({});
  assert.equal(sent.status, 0, sent.stderr);
  assert.equal(sent.stdout.trim(),
    "gh workflow run sync-plinth-release.yml --repo DEEIX-AI/plinth-website --ref main -f tag=v0.1.0 -f expected_sha=" + "a".repeat(40));
});

test("publication follows the source distribution policy and required PR checks have producers", t => {
  const flows = workflows(t, true);
  if (!flows) return;
  const jobs = flows.release.jobs;
  const resolve = flows.prepare.jobs.resolve;
  const call = (flows.prepare.on ?? flows.prepare.true).workflow_call;
  assert.equal(call.outputs["github-only"].value, "${{ jobs.resolve.outputs.github-only }}");
  assert.equal(resolve.outputs["github-only"], "${{ steps.source.outputs.github-only }}");
  assert.match(resolve.steps.find(step => step.id === "source").run, /githubOnly\(version\)/);
  for (const step of jobs.publish.steps.filter(step => step.run?.includes("sync-r2.mjs"))) {
    assert.match(step.if, /!inputs.draft && needs.prepare.outputs.github-only == 'false'/);
  }
  for (const job of [jobs.prepare, jobs.dispatch]) assert.match(job.if, /github.ref_protected/);
  assert.equal(flows.ci.jobs.commits.name, "Commit messages");
  assert.match(flows.ci.jobs.commits.steps.at(-1).run, /\.githooks\/check-commits\.sh/);
});

test("advancing main dispatches the approved release on main with the pushed commit", t => {
  const flows = workflows(t, true);
  if (!flows) return;
  const flow = flows.start;
  assert.deepEqual(flow.on ?? flow.true, { push: { branches: ["main"] }, workflow_dispatch: null });
  assert.deepEqual(flow.permissions, { contents: "read" });
  assert.deepEqual(flow.concurrency, { group: "release-start", "cancel-in-progress": false });
  const job = flow.jobs.start;
  for (const guard of ["github.repository == 'DEEIX-AI/plinth'", "github.ref == 'refs/heads/main'", "github.ref_protected"]) {
    assert.ok(job.if.includes(guard), guard);
  }
  assert.deepEqual(job.permissions, { actions: "write", contents: "read" });
  assert.equal(job.steps[0].with["persist-credentials"], false);
  assert.equal(job.steps.find(s => s.id === "plan").run, "node release/common/start-release.mjs");
  const dispatch = job.steps.at(-1);
  assert.equal(dispatch.if, "steps.plan.outputs.version != ''");
  assert.match(dispatch.run, /gh workflow run release\.yml --ref main -f expected_sha="\$GITHUB_SHA" -f expected_version="\$VERSION"/);
  assert.doesNotMatch(JSON.stringify(flow), /secrets\.(?!GITHUB_TOKEN)|draft/);
  // Publication still waits in the release environment, where the approval rule lives.
  assert.equal(flows.release.jobs.publish.environment, "release");
});

test("runner shortage reruns stay limited to trusted CI and Release runs", t => {
  const flows = workflows(t, true);
  if (!flows) return;
  const flow = flows["rerun-shortage"];
  const trigger = (flow.on ?? flow.true).workflow_run;
  assert.deepEqual(trigger, { workflows: ["CI", "Release"], types: ["completed"] });
  assert.deepEqual(flow.permissions, { contents: "read" });
  const job = flow.jobs.rerun;
  assert.deepEqual(job.permissions, { actions: "write", checks: "read", contents: "read" });
  for (const guard of ["github.repository == 'DEEIX-AI/plinth'", "head_repository.full_name == github.repository",
    '"push", "workflow_dispatch", "schedule"', "run_attempt < 3"]) assert.ok(job.if.includes(guard), guard);
  assert.doesNotMatch(job.if, /pull_request/);
  assert.equal(job.steps[0].with["persist-credentials"], false);
  assert.doesNotMatch(JSON.stringify(job), /secrets\.(?!GITHUB_TOKEN)/);
  assert.equal(job.steps.at(-1).run, "node release/common/rerun-shortage.mjs");
});

test("main advances only after verification of the latest stable on dev", { skip: process.platform === "win32" }, t => {
  const jobs = workflows(t);
  if (!jobs) return;
  const sync = jobs.release.promote;
  assert.deepEqual(sync.needs, ["prepare", "publish", "verify"]);
  assert.match(sync.if, /create-tag == 'true' && !inputs.draft/);
  assert.match(sync.if, /!contains\(needs.prepare.outputs.release-tag, '-'\)/);
  assert.match(sync.if, /startsWith\(github.ref, 'refs\/heads\/release\/'\)/);
  assert.deepEqual(sync.permissions, { contents: "write", statuses: "write" });
  assert.equal(sync.steps.length, 1);
  const step = sync.steps[0];
  assert.equal(step.env.GH_TOKEN, "${{ secrets.GITHUB_TOKEN }}");
  assert.equal(step.env.TAG, "${{ needs.prepare.outputs.release-tag }}");
  const run = overrides => spawnSync("/bin/bash", ["-eo", "pipefail", "-c", `
    gh() {
      case "$2" in
        */releases/latest) echo "$LATEST" ;;
        */commits/v0.1.0) echo "$TAG_SHA" ;;
        */compare/*...dev) echo "$BASE" ;;
        */statuses/*) echo "$*"; [[ "$REPORT" == ok ]] ;;
        */git/refs/heads/main)
          echo "$*"
          tries=$(( $(cat "$TRIES" 2>/dev/null || echo 0) + 1 )); echo "$tries" > "$TRIES"
          [[ "$FF" == ok || ( "$FF" == late && $tries -ge 3 ) ]] ;;
        *) exit 2 ;;
      esac
    }
    ${step.run}`], {
    env: { PATH: "/usr/bin:/bin", GITHUB_REPOSITORY: "example/test", GITHUB_SHA: "abc", TAG: "v0.1.0",
      LATEST: "v0.1.0", TAG_SHA: "abc", BASE: "abc", REPORT: "ok", FF: "ok", PROMOTE_RETRY_SECONDS: "0",
      TRIES: join(mkdtempSync(join(tmpdir(), "plinth-promote-")), "tries"), ...overrides },
    encoding: "utf8",
  });
  for (const conflict of [{ LATEST: "v0.2.0" }, { TAG_SHA: "def" }, { BASE: "def" }, { REPORT: "failed" }]) {
    const blocked = run(conflict);
    assert.notEqual(blocked.status, 0);
    assert.doesNotMatch(blocked.stdout, /git\/refs/);
  }
  const rejected = run({ FF: "rejected" });
  assert.notEqual(rejected.status, 0);
  assert.equal(rejected.stdout.match(/git\/refs\/heads\/main -X PATCH/g).length, 6);
  // A status written a moment ago can be missing from the first branch rule checks.
  const late = run({ FF: "late" });
  assert.equal(late.status, 0, late.stderr);
  assert.equal(late.stdout.match(/git\/refs\/heads\/main -X PATCH/g).length, 3);
  const synced = run({});
  assert.equal(synced.status, 0, synced.stderr);
  assert.match(synced.stdout, /statuses\/abc .*context=release\/published.*\n.*statuses\/abc .*context=release\/verified/);
  assert.match(synced.stdout, /git\/refs\/heads\/main -X PATCH -f sha=abc -F force=false/);
});
