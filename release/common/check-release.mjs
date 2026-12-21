// Validate release version, MSI mapping, prerelease convention, and bilingual changelogs.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { pathToFileURL } from "node:url";

import { channelBase, channelOf, msiVersion } from "./config.mjs";
import { isPrerelease, root, workspaceVersion } from "./version.mjs";

const PRERELEASE_PATTERN = /^\d+\.\d+\.\d+-(alpha|beta|rc)\.\d+$/;
export const CHANGELOG = { en: "docs/changelog/en.md", zh: "docs/changelog/zh-CN.md" };

export const CHANGELOG_CATEGORIES = {
  [CHANGELOG.en]: ["### ✨ Feature", "### ⚡ Optimization", "### 🐛 Fixed"],
  [CHANGELOG.zh]: ["### ✨ 新功能", "### ⚡ 优化与性能", "### 🐛 问题修复"],
};

function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function extractChangelogSection(content, version) {
  const lines = content.split(/\r?\n/);
  const headingRe = new RegExp(`^## ${escapeRegExp(version)} · \\d{4}-\\d{2}-\\d{2}$`);
  const startIndex = lines.findIndex((line) => headingRe.test(line));
  if (startIndex === -1) return null;

  const bodyLines = [];
  for (let i = startIndex + 1; i < lines.length; i += 1) {
    if (/^## /.test(lines[i])) break;
    bodyLines.push(lines[i]);
  }
  return bodyLines.join("\n");
}

export function validateChangelogSection(fileName, version, section) {
  const allowed = CHANGELOG_CATEGORIES[fileName];
  if (!allowed) {
    throw new Error(`Unsupported changelog file: ${fileName}`);
  }
  const allowedSet = new Set(allowed);
  let activeCategory = null;
  let categoryCount = 0;
  let categorizedBullets = 0;

  for (const rawLine of section.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (/^###\s+/.test(line)) {
      if (!allowedSet.has(line)) {
        throw new Error(
          `${fileName} (${version}) has unrecognized category "${line}"; expected one of: ${allowed.join(", ")}`,
        );
      }
      activeCategory = line;
      categoryCount += 1;
      continue;
    }
    if (activeCategory && line.startsWith("- ")) {
      categorizedBullets += 1;
    }
  }

  if (categoryCount === 0) {
    throw new Error(
      `${fileName} (${version}) must include at least one category heading: ${allowed.join(", ")}`,
    );
  }
  if (categorizedBullets === 0) {
    throw new Error(
      `${fileName} (${version}) must include at least one "- " bullet under a category heading`,
    );
  }
}

export function checkRelease({ directory = root, version, requireChangelog = true } = {}) {
  const resolved = version ?? workspaceVersion(directory);
  const msi = msiVersion(resolved);
  const prerelease = isPrerelease(resolved);

  if (prerelease) {
    if (!PRERELEASE_PATTERN.test(resolved)) {
      throw new Error(`prerelease version must match X.Y.Z-(alpha|beta|rc).N: ${resolved}`);
    }
    const suffix = Number(resolved.split(".").at(-1));
    if (!Number.isInteger(suffix) || suffix < 1) {
      throw new Error(`prerelease numeric suffix must be >= 1: ${resolved}`);
    }
  }

  if (requireChangelog) {
    for (const fileName of Object.values(CHANGELOG)) {
      const content = readFileSync(join(directory, fileName), "utf8");
      const section = extractChangelogSection(content, resolved);
      if (section === null) {
        throw new Error(`${fileName} is missing heading "## ${resolved} · YYYY-MM-DD"`);
      }
      validateChangelogSection(fileName, resolved, section);
    }
  }

  return {
    version: resolved,
    channel: channelOf(resolved),
    msiVersion: msi,
    updateBase: channelBase(resolved),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const { values } = parseArgs({ options: { "skip-changelog": { type: "boolean" } } });
    const result = checkRelease({ requireChangelog: !values["skip-changelog"] });
    console.log(
      `Release check passed: version=${result.version} channel=${result.channel} msi=${result.msiVersion} updateBase=${result.updateBase}`,
    );
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
