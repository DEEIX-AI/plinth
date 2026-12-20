// Assemble all six verified targets, write SHA256SUMS, upload once into a draft release, and
// publish it unless `--draft` is requested.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, createReadStream, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { extractChangelogSection } from "./check-release.mjs";
import { allReleaseAssets, frozenAssets, frozenFile, releaseAssets, releasePlatforms, requireFile } from "./collect-assets.mjs";
import { betaBranch, githubOnly, PUBLIC_REPOSITORY, releaseAssetUrl } from "./config.mjs";
import { requireReleaseCI } from "./main-release.mjs";
import { verifyStagedUpdates } from "./sign-updates.mjs";
import { checkHistoricalFeeds, pinnedKeys, updateTracks } from "./update-compat.mjs";
import { verificationKey, verifyFeed } from "./update-signing.mjs";
import { compareSemver, isPrerelease, parseSemver, workspaceVersion } from "./version.mjs";

// SHA256SUMS uses the GNU coreutils format (`sha256sum -c SHA256SUMS`; on Windows compare with
// `Get-FileHash <file> -Algorithm SHA256`).
export const CHECKSUMS_FILE = "SHA256SUMS";

function hashFile(path) {
  return new Promise((resolve, reject) => {
    const hash = createHash("sha256");
    createReadStream(path)
      .on("error", reject)
      .on("data", (chunk) => hash.update(chunk))
      .on("end", () => resolve(hash.digest("hex")));
  });
}

/** `<hex>  <name>` lines sorted by name; the checksums file never lists itself. */
export function formatChecksums(entries) {
  const lines = entries
    .filter(({ name }) => name !== CHECKSUMS_FILE)
    .map(({ name, sha256 }) => {
      if (!/^[0-9a-f]{64}$/.test(sha256)) {
        throw new Error(`${name}: not a SHA-256 digest`);
      }
      if (/[\r\n\\]/.test(name)) {
        throw new Error(`${name}: unsupported character in asset name`);
      }
      return { name, line: `${sha256}  ${name}` };
    })
    .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  return lines.map(({ line }) => `${line}\n`).join("");
}

// Every platform's files must be present, and nothing else.
function releaseFiles({ version, tag, directory }) {
  if (tag !== `v${version}`) throw new Error(`Tag ${tag} does not match the VERSION file ${version}`);
  const files = allReleaseAssets(version).map((spec) => spec.name);
  for (const name of files) requireFile(join(directory, name));
  const allowed = new Set([...files, CHECKSUMS_FILE]);
  for (const name of readdirSync(directory)) {
    if (!allowed.has(name)) throw new Error(`unexpected release asset: ${name}`);
  }
  return files.sort();
}

export async function inspectRelease(options, keys = pinnedKeys) {
  checkHistoricalFeeds();
  const files = releaseFiles(options);
  const tracks = updateTracks(options.version);
  for (const track of tracks) {
    const key = verificationKey(keys[track]);
    for (const platform of releasePlatforms) {
      verifyStagedUpdates({ ...options, platform, track, key });
    }
  }
  const entries = await Promise.all(files.map(async (name) => ({ name, sha256: await hashFile(join(options.directory, name)) })));
  for (const { name } of frozenAssets(options.version)) {
    const bytes = readFileSync(join(options.directory, name));
    if (!bytes.equals(readFileSync(frozenFile(name))) || !verifyFeed(bytes, verificationKey(pinnedKeys.legacy))) {
      throw new Error(`Invalid frozen Stable response in ${name}`);
    }
  }
  return { files, checksums: Buffer.from(formatChecksums(entries)) };
}

async function assembleRelease(options) {
  const { files, checksums } = await inspectRelease(options);
  writeFileSync(join(options.directory, CHECKSUMS_FILE), checksums);
  return [...files, CHECKSUMS_FILE];
}

function releaseTagSemver(tagName) {
  if (typeof tagName !== "string" || !tagName.startsWith("v")) return null;
  try {
    const raw = tagName.slice(1);
    parseSemver(raw);
    return raw;
  } catch {
    return null;
  }
}

export function shouldMarkLatest(version, publishedReleases) {
  if (isPrerelease(version)) return false;
  for (const item of publishedReleases) {
    if (!item || item.draft || item.prerelease) continue;
    const other = releaseTagSemver(item.tag_name);
    if (other && compareSemver(other, version) > 0) {
      return false;
    }
  }
  return true;
}

export function shouldSyncBetaChannel(version, publishedReleases) {
  if (githubOnly(version) || version === "0.1.0-beta.1" || updateTracks(version).includes("legacy")) return false;
  const hasNewerPublished = publishedReleases.some((item) => {
    if (!item || item.draft) return false;
    const other = releaseTagSemver(item.tag_name);
    return other !== null && !githubOnly(other) && compareSemver(other, version) > 0;
  });
  // Seed C's branch on its first eligible release, even when that is a stable.
  return !hasNewerPublished;
}

export function betaBranchHead({ gh, repository, version = workspaceVersion() }) {
  const branch = betaBranch(version);
  const refs = JSON.parse(gh(["api", `repos/${repository}/git/matching-refs/heads/${branch}`]));
  const ref = refs.find((item) => item.ref === `refs/heads/${branch}`);
  if (!ref) return null;
  if (!/^[0-9a-f]{40}$/.test(ref.object?.sha)) throw new Error("Invalid Beta branch head");
  return ref.object.sha;
}

export function syncBetaChannel({ gh, repository, directory, version, betaBranchSha, keys = pinnedKeys }) {
  if (githubOnly(version)) throw new Error("GitHub-only releases cannot update Beta");
  const branch = betaBranch(version);
  const track = updateTracks(version)[0];
  if (track === "legacy") throw new Error("Invalid update track for Beta");
  const key = verificationKey(keys[track]);
  const feeds = releasePlatforms.map(platform => {
    const feed = releaseAssets(platform, version, track).find(asset => asset.feed);
    const bytes = readFileSync(join(directory, feed.name));
    if (!verifyFeed(bytes, key) || !bytes.includes(`<sparkle:version>${version}</sparkle:version>`)) {
      throw new Error(`Beta: invalid ${track} signature or version for ${feed.name}`);
    }
    return { name: feed.sourceName, bytes };
  });

  // Keep each signing group's branch independent. Rebuild only that group's tree.
  const entries = feeds.map(({ name, bytes }) => {
    const blob = JSON.parse(gh(["api", "--method", "POST", `repos/${repository}/git/blobs`, "--input", "-"], JSON.stringify({
      content: bytes.toString("base64"),
      encoding: "base64",
    })));
    return { name, sha: blob.sha };
  });
  const tree = JSON.parse(gh(["api", "--method", "POST", `repos/${repository}/git/trees`, "--input", "-"], JSON.stringify({
    tree: entries.map(({ name, sha }) => ({
      path: `beta/${name}`,
      mode: "100644",
      type: "blob",
      sha,
    })),
  })));
  const commit = JSON.parse(gh(["api", "--method", "POST", `repos/${repository}/git/commits`, "--input", "-"], JSON.stringify({
    message: `chore(updates): sync beta channel appcasts for v${version}`,
    tree: tree.sha,
    parents: betaBranchSha ? [betaBranchSha] : [],
  })));
  if (betaBranchSha) {
    gh(["api", "--method", "PATCH", `repos/${repository}/git/refs/heads/${branch}`, "--input", "-"], JSON.stringify({
      sha: commit.sha,
    }));
  } else {
    gh(["api", "--method", "POST", `repos/${repository}/git/refs`, "--input", "-"], JSON.stringify({
      ref: `refs/heads/${branch}`,
      sha: commit.sha,
    }));
  }

  // Clients on releases/download/beta trust the legacy key. Never copy the
  // current signer's feeds there, even if that release already exists.
  return `https://github.com/${repository}/tree/${branch}/beta`;
}

export function buildReleasePayload({ tag, version, body, sha }) {
  if (!/^[0-9a-f]{40}$/.test(sha ?? "")) throw new Error("Expected the source commit SHA");
  return { tag_name: tag, name: tag, draft: true, prerelease: isPrerelease(version), body, target_commitish: sha };
}

export const tagCommitPath = tag => `commits/${encodeURIComponent("refs/tags/" + tag)}`;
export const sourceArchive = sha => `https://github.com/${PUBLIC_REPOSITORY}/archive/${sha}.tar.gz`;

export function checkSourceLink(release, sha) {
  if (!/^[0-9a-f]{40}$/.test(sha ?? "") ||
      (/^[0-9a-f]{40}$/.test(release.target_commitish ?? "") && release.target_commitish !== sha)) {
    throw new Error(`GitHub: ${release.tag_name} does not match the source commit`);
  }
  if (!release.body?.includes(`](${sourceArchive(sha)})`) || !release.body.includes("GPL-3.0-or-later")) {
    throw new Error(`GitHub: missing or incorrect GPL source archive for ${release.tag_name}`);
  }
}

// An old public tag may still resolve to a download stub. Never move or reuse it.
export function verifySourceTag({ gh, repository, tag, sha }) {
  if (repository !== PUBLIC_REPOSITORY) throw new Error("Releases require the public source repository");
  const commit = JSON.parse(gh(["api", `repos/${repository}/${tagCommitPath(tag)}`]));
  if (commit.sha !== sha) throw new Error(`${tag} does not match the build commit (${sha} -> ${commit.sha})`);
}

export function existingDraft(releases, tag) {
  const matches = releases.filter((release) => release.tag_name === tag);
  if (matches.length > 1) throw new Error(`${tag} has multiple releases; remove the duplicate drafts before retrying`);
  if (matches[0] && !matches[0].draft) throw new Error(`${tag} is already published; refusing to replace its assets`);
  return matches[0];
}

export function prepareDraft({ gh, repository, release, tag, version, body, sha }) {
  const path = `repos/${repository}/releases`;
  const payload = buildReleasePayload({ tag, version, body, sha });
  const assertDraft = item => {
    if (item.draft !== true || item.tag_name !== tag || !Number.isSafeInteger(item.id)) {
      throw new Error(`GitHub: expected a draft for ${tag}`);
    }
  };
  if (release) assertDraft(release);
  if (!release) {
    release = JSON.parse(gh(["api", "--method", "POST", path, "--input", "-"], JSON.stringify(payload)));
  } else if (release.body !== body || release.target_commitish !== sha) {
    release = JSON.parse(gh(["api", "--method", "PATCH", `${path}/${release.id}`, "--input", "-"],
      JSON.stringify({ body, target_commitish: sha })));
  }
  assertDraft(release);
  checkSourceLink(release, sha);
  return release;
}

export function publishDraft({ gh, repository, id, version, publishedReleases }) {
  const prerelease = isPrerelease(version);
  // A retry can reuse a draft whose channel was set by a different writer.
  const release = JSON.parse(gh(["api", "--method", "PATCH", `repos/${repository}/releases/${id}`, "--input", "-"], JSON.stringify({
    draft: false,
    prerelease,
    make_latest: shouldMarkLatest(version, publishedReleases) ? "true" : "false",
  })));
  if (release.tag_name !== `v${version}` || release.draft !== false || release.prerelease !== prerelease) {
    throw new Error(`Unexpected release state after publishing v${version}. Inspect the public release before syncing update feeds.`);
  }
  if (shouldMarkLatest(version, publishedReleases)) {
    const latest = JSON.parse(gh(["api", `repos/${repository}/releases/latest`]));
    if (latest.tag_name !== release.tag_name || latest.prerelease || latest.draft) {
      throw new Error(`Expected ${release.tag_name} on the stable channel, got ${latest.tag_name}. Check latest before syncing updates.`);
    }
  } else if (publishedReleases.some(item => !item.draft && !item.prerelease)) {
    const latest = JSON.parse(gh(["api", `repos/${repository}/releases/latest`]));
    if (latest.tag_name === release.tag_name) {
      throw new Error(`v${version} reached the stable channel. Inspect releases/latest before syncing update feeds.`);
    }
    const stable = releaseTagSemver(latest.tag_name);
    if (!stable || isPrerelease(stable) || latest.prerelease || latest.draft) {
      console.warn(`::warning::Stable channel still points to ${latest.tag_name}. See release/update-migration.md.`);
    }
  }
  return release;
}

const RELEASE_TAG_LINK_RE =
  /^\[[^\]]+\]\(https:\/\/github\.com\/DEEIX-AI\/plinth\/releases\/tag\/v[^)]+\)$/;

export function formatReleaseChangelog(changelogContent, version) {
  const section = extractChangelogSection(changelogContent, version);
  if (section === null) {
    throw new Error(`CHANGELOG.md is missing heading "## ${version} · YYYY-MM-DD"`);
  }
  const filtered = section
    .split(/\r?\n/)
    .filter((line) => !RELEASE_TAG_LINK_RE.test(line.trim()))
    .join("\n")
    .trim();
  if (!filtered) {
    throw new Error(`CHANGELOG.md (${version}) has no release notes content`);
  }
  return filtered;
}

export function releaseNotes(version, {
  directory = process.cwd(),
  changelog,
  zhChangelog,
  zhChangelogUrl,
  embedZhChangelog = false,
  sourceRef = `v${version}`,
} = {}) {
  const changelogContent = changelog ?? readFileSync(join(directory, "CHANGELOG.md"), "utf8");
  const notes = formatReleaseChangelog(changelogContent, version);
  const links = (platform) => Object.fromEntries(releaseAssets(platform, version)
    .filter((asset) => !asset.feed)
    .map(({ directory: dir, name }) => [dir, `[${name}](${releaseAssetUrl(version, name)})`]));
  const arm = links("macos-arm64");
  const intel = links("macos-x64");
  const linux = links("linux-x64");
  const linuxArm = links("linux-arm64");
  const windows = links("windows-x64");
  const windowsArm = links("windows-arm64");
  const zhLink = zhChangelogUrl ?? `https://github.com/DEEIX-AI/plinth/blob/v${version}/CHANGELOG.zh-CN.md`;
  let zhSection = `[简体中文更新日志](${zhLink})`;
  const sourceUrl = sourceArchive(sourceRef);
  const licenseSection = `\nGPL-3.0-or-later · [Corresponding source and build scripts / 对应源码和构建脚本](${sourceUrl})\n`;
  if (embedZhChangelog) {
    const zhContent = zhChangelog ?? readFileSync(join(directory, "CHANGELOG.zh-CN.md"), "utf8");
    const zhNotes = formatReleaseChangelog(zhContent, version);
    zhSection = `<details>\n<summary>简体中文更新日志</summary>\n\n${zhNotes}\n\n</details>`;
  }
  const manualOnly = githubOnly(version) ? `
This candidate is a manual download. Update checks may report an unavailable channel until the first signed C feeds go live.

本候选版需手动下载。首份新签名清单上线之前，检查更新可能提示通道不可用。
` : "";
  const migration = updateTracks(version).includes("unified") ? `
**Update signing key change** · Versions 0.0.1–0.0.5 use a retired update address and require a manual upgrade. Users of 0.0.6–0.0.11 and 0.1.0-beta.2–7 can use the same steps. Save your work, quit Plinth, verify SHA256SUMS and install the matching download over the old app once. Keep your data and settings. Use the same architecture and installer type. For managed installations, use your package manager.

**更新签名已切换** · 0.0.1–0.0.5 使用的旧更新地址已停用，需要手动升级。0.0.6–0.0.11 和 0.1.0-beta.2–7 也可直接按此方式升级。保存文档并退出 Plinth，核对 SHA256SUMS，选择相同架构和安装方式的文件覆盖安装一次。保留工作区和配置。通过包管理器安装的用户请沿用原方式。
` : "";
  return `${notes}

### ⏬ Download

| Platform | Download |
| --- | --- |
| macOS · Apple silicon | ${arm.dmg} |
| macOS · Intel | ${intel.dmg} |
| Linux · x86_64 | ${linux.appimage}, ${linux.deb}, ${linux.rpm} |
| Linux · ARM64 | ${linuxArm.appimage}, ${linuxArm.deb}, ${linuxArm.rpm} |
${linux.arch ? `| Arch Linux · x86_64 | ${linux.arch} |\n` : ""}${linuxArm.arch ? `| Arch Linux · ARM64 | ${linuxArm.arch} |\n` : ""}| Windows · x86_64 | ${windows.nsis} |
| Windows · x86_64 · MSI | ${windows.msi} |
| Windows · x86_64 · Portable | ${windows.portable} |
| Windows · ARM64 | ${windowsArm.nsis} |
| Windows · ARM64 · MSI | ${windowsArm.msi} |
| Windows · ARM64 · Portable | ${windowsArm.portable} |

[SHA256SUMS](${releaseAssetUrl(version, CHECKSUMS_FILE)}) lists the installation assets and their checksums.
${migration}${manualOnly}${licenseSection}
For security concerns, use [private reporting](https://github.com/DEEIX-AI/plinth/security) when available. Otherwise [contact the team](mailto:contact@plinthwrite.com) to request a private channel before sharing details.

如需报告安全问题，请优先使用[私密报告](https://github.com/DEEIX-AI/plinth/security)。若入口不可用，请先[联系团队](mailto:contact@plinthwrite.com)确认私密渠道，再提供详情。

${zhSection}
`;
}

async function main() {
  const args = process.argv.slice(2);
  const value = (flag) => args[args.indexOf(flag) + 1];
  for (const flag of ["--tag", "--sha", "--dir"]) {
    if (!args.includes(flag) || !value(flag)) throw new Error(`missing ${flag}`);
  }
  const tag = value("--tag");
  const sha = value("--sha");
  if (!/^[0-9a-f]{40}$/.test(sha)) throw new Error("--sha must be an immutable Git commit");
  const releaseRepo = process.env.GH_REPO;
  const directory = value("--dir");
  const version = workspaceVersion(process.cwd());
  const files = await assembleRelease({ version, tag, directory });
  // A dry run exercises manifest/checksum generation without a GitHub write.
  if (args.includes("--dry-run")) {
    console.log(files.join("\n"));
    return;
  }
  const gh = (cmdArgs, input) => execFileSync("gh", cmdArgs, {
    encoding: "utf8",
    input,
    maxBuffer: 16 * 1024 * 1024,
  });
  if (execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim() !== sha) {
    throw new Error("The checkout does not match the source commit");
  }
  const checkTag = () => verifySourceTag({ gh, repository: releaseRepo, tag, sha });
  checkTag();
  const keepDraft = args.includes("--draft");
  const evidence = requireReleaseCI({ repository: releaseRepo, sha, version, draft: keepDraft });
  if (evidence) console.log(evidence);
  const pages = JSON.parse(gh(["api", `repos/${releaseRepo}/releases?per_page=100`, "--paginate", "--slurp"]));
  const allReleases = pages.flat();
  let release = existingDraft(allReleases, tag);
  const unexpected = (release?.assets ?? []).filter(({ name }) => !files.includes(name));
  if (unexpected.length) {
    throw new Error(`draft contains assets outside this build; remove or reconcile them before retrying: ${unexpected.map(({ name }) => name).join(", ")}`);
  }
  const body = releaseNotes(version, { sourceRef: sha, embedZhChangelog: true });
  release = prepareDraft({ gh, repository: releaseRepo, release, tag, version, body, sha });
  gh(["release", "upload", tag, ...files.map((name) => join(directory, name)), "--repo", releaseRepo, "--clobber"]);
  if (!keepDraft) {
    checkTag();
    const publishedReleases = allReleases.filter((item) => !item.draft && item.tag_name !== tag);
    release = publishDraft({ gh, repository: releaseRepo, id: release.id, version, publishedReleases });
    checkSourceLink(release, sha);
  }
  if (!keepDraft && !githubOnly(version)) {
    const current = JSON.parse(gh(["api", `repos/${releaseRepo}/releases?per_page=100`, "--paginate", "--slurp"])).flat();
    if (shouldSyncBetaChannel(version, current)) {
      const betaBranchSha = betaBranchHead({ gh, repository: releaseRepo, version });
      const branchUrl = syncBetaChannel({
        gh,
        repository: releaseRepo,
        directory,
        version,
        betaBranchSha,
      });
      const summaryLine = `Beta update channel synced: ${branchUrl}`;
      console.log(summaryLine);
      if (process.env.GITHUB_STEP_SUMMARY) {
        appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${summaryLine}\n`);
      }
    }
  }
  const label = keepDraft ? "Draft release ready" : "Release published";
  console.log(`${label}: ${release.html_url}`);
  if (process.env.GITHUB_STEP_SUMMARY) {
    const digest = await hashFile(join(directory, CHECKSUMS_FILE));
    appendFileSync(process.env.GITHUB_STEP_SUMMARY,
      `${label}: ${release.html_url}\n\nBuilt from ${sha}. Uploaded ${files.length} files.\n\nSHA256SUMS digest: ${digest}\n`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
