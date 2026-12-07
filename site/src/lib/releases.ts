import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { Locale } from "@/lib/content";

export type AssetKey =
  | "macos-arm64"
  | "macos-x64"
  | "linux-appimage"
  | "linux-deb"
  | "linux-rpm"
  | "linux-arch"
  | "windows-exe"
  | "windows-msi"
  | "windows-zip"
  | "sha256";

export interface ReleaseAsset {
  key: AssetKey;
  name: string;
  url: string;
  sizeLabel?: string;
}

export interface ReleaseInfo {
  version: string;
  tag: string;
  publishedAt: string;
  htmlUrl: string;
  assets: Record<AssetKey, ReleaseAsset>;
}

export interface ChangelogEntry {
  version: string;
  date: string;
  summary: string;
  bullets: string[];
  releaseUrl: string;
}

const GITHUB_RELEASE_API = "https://api.github.com/repos/DEEIX-AI/plinth/releases/latest";
const GITHUB_RELEASES_TAG_BASE = "https://github.com/DEEIX-AI/plinth/releases/tag";
const GITHUB_DOWNLOAD_BASE = "https://github.com/DEEIX-AI/plinth/releases/download";
const FALLBACK_VERSION = "0.0.1";
const FALLBACK_PUBLISHED_AT = "2026-12-02T00:00:00Z";

const FALLBACK_SIZES: Record<AssetKey, number> = {
  "macos-arm64": 9061120,
  "macos-x64": 10124569,
  "linux-appimage": 10066424,
  "linux-deb": 7486102,
  "linux-rpm": 7489438,
  "linux-arch": 9513420,
  "windows-exe": 6876664,
  "windows-msi": 9826860,
  "windows-zip": 9372275,
  sha256: 1241,
};

function formatMegabytes(bytes: number): string | undefined {
  if (!Number.isFinite(bytes) || bytes < 100_000) return undefined;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function buildAssetUrl(tag: string, name: string): string {
  const customBase = process.env.NEXT_PUBLIC_DOWNLOAD_BASE_URL?.replace(/\/+$/, "");
  if (customBase) {
    return `${customBase}/${tag}/${name}`;
  }
  return `${GITHUB_DOWNLOAD_BASE}/${tag}/${name}`;
}

function buildDefaultAssets(version: string, tag: string): Record<AssetKey, ReleaseAsset> {
  const specs: { key: AssetKey; name: string }[] = [
    { key: "macos-arm64", name: `Plinth-${version}-macos-arm64.dmg` },
    { key: "macos-x64", name: `Plinth-${version}-macos-x64.dmg` },
    { key: "linux-appimage", name: `Plinth-${version}-linux-x64.AppImage` },
    { key: "linux-deb", name: `Plinth-${version}-linux-x64.deb` },
    { key: "linux-rpm", name: `Plinth-${version}-linux-x64.rpm` },
    { key: "linux-arch", name: `plinth-${version}-1-x86_64.pkg.tar.zst` },
    { key: "windows-exe", name: `Plinth-${version}-windows-x64-setup.exe` },
    { key: "windows-msi", name: `Plinth-${version}-windows-x64.msi` },
    { key: "windows-zip", name: `Plinth-${version}-windows-x64-portable.zip` },
    { key: "sha256", name: "SHA256SUMS" },
  ];

  const entries = specs.map(({ key, name }) => [
    key,
    {
      key,
      name,
      url: buildAssetUrl(tag, name),
      sizeLabel: version === FALLBACK_VERSION ? formatMegabytes(FALLBACK_SIZES[key]) : undefined,
    } satisfies ReleaseAsset,
  ]);

  return Object.fromEntries(entries) as Record<AssetKey, ReleaseAsset>;
}

const MATCHERS: [AssetKey, (name: string) => boolean][] = [
  ["macos-arm64", (n) => n.endsWith("-macos-arm64.dmg")],
  ["macos-x64", (n) => n.endsWith("-macos-x64.dmg")],
  ["linux-appimage", (n) => n.endsWith("-linux-x64.AppImage")],
  ["linux-deb", (n) => n.endsWith("-linux-x64.deb")],
  ["linux-rpm", (n) => n.endsWith("-linux-x64.rpm")],
  ["linux-arch", (n) => n.endsWith(".pkg.tar.zst")],
  ["windows-exe", (n) => n.endsWith("-windows-x64-setup.exe")],
  ["windows-msi", (n) => n.endsWith("-windows-x64.msi")],
  ["windows-zip", (n) => n.endsWith("-windows-x64-portable.zip")],
  ["sha256", (n) => n === "SHA256SUMS"],
];

interface GitHubReleaseAsset {
  name?: string;
  size?: number;
  browser_download_url?: string;
}

interface GitHubReleasePayload {
  tag_name?: string;
  published_at?: string;
  html_url?: string;
  assets?: GitHubReleaseAsset[];
}

export async function getLatestRelease(): Promise<ReleaseInfo> {
  const fallbackTag = `v${FALLBACK_VERSION}`;
  const fallback: ReleaseInfo = {
    version: FALLBACK_VERSION,
    tag: fallbackTag,
    publishedAt: FALLBACK_PUBLISHED_AT,
    htmlUrl: `${GITHUB_RELEASES_TAG_BASE}/${fallbackTag}`,
    assets: buildDefaultAssets(FALLBACK_VERSION, fallbackTag),
  };

  try {
    const headers: Record<string, string> = {
      Accept: "application/vnd.github+json",
      "User-Agent": "plinth-site",
    };
    if (process.env.GITHUB_TOKEN) {
      headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
    }

    const res = await fetch(GITHUB_RELEASE_API, {
      headers,
      next: { revalidate: 300 },
    });

    if (!res.ok) {
      return fallback;
    }

    const data = (await res.json()) as GitHubReleasePayload;
    const tag = data.tag_name?.trim();
    if (!tag) {
      return fallback;
    }

    const version = tag.replace(/^v/, "");
    const assets = buildDefaultAssets(version, tag);
    const customBase = process.env.NEXT_PUBLIC_DOWNLOAD_BASE_URL?.replace(/\/+$/, "");

    for (const item of data.assets ?? []) {
      const name = item.name;
      if (!name) continue;
      for (const [key, match] of MATCHERS) {
        if (match(name)) {
          assets[key] = {
            key,
            name,
            url: customBase
              ? `${customBase}/${tag}/${name}`
              : (item.browser_download_url ?? buildAssetUrl(tag, name)),
            sizeLabel: typeof item.size === "number" ? formatMegabytes(item.size) : undefined,
          };
          break;
        }
      }
    }

    return {
      version,
      tag,
      publishedAt: data.published_at ?? FALLBACK_PUBLISHED_AT,
      htmlUrl: data.html_url ?? `${GITHUB_RELEASES_TAG_BASE}/${tag}`,
      assets,
    };
  } catch {
    return fallback;
  }
}

const FALLBACK_CHANGELOG: Record<Locale, ChangelogEntry[]> = {
  "zh-CN": [
    {
      version: "0.0.1",
      date: "2026-12-02",
      summary: "Plinth 首个公开版本面向 macOS、Linux 和 Windows，提供本地 Markdown 写作工作区。",
      bullets: [
        "打开现有目录，在笔记库中浏览文件。笔记以普通 Markdown 文件保存在原处。",
        "使用实时排版、YAML 属性、双链、公式和图表写作。",
        "搜索笔记标题和正文，并在工作区内预览参考资料。",
      ],
      releaseUrl: `${GITHUB_RELEASES_TAG_BASE}/v0.0.1`,
    },
  ],
  en: [
    {
      version: "0.0.1",
      date: "2026-12-02",
      summary: "Plinth's first public release is a local-first Markdown workspace for macOS, Linux, and Windows.",
      bullets: [
        "Open an existing folder and browse notes in the library. Your notes stay in ordinary Markdown files.",
        "Write with live formatting, YAML properties, WikiLinks, math, and diagrams.",
        "Search note titles and contents, and preview reference files alongside your notes.",
      ],
      releaseUrl: `${GITHUB_RELEASES_TAG_BASE}/v0.0.1`,
    },
  ],
};

function compareSemver(a: string, b: string): number {
  const pa = a.split("-")[0].split(".").map((n) => Number.parseInt(n, 10) || 0);
  const pb = b.split("-")[0].split(".").map((n) => Number.parseInt(n, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}

function parseChangelogMarkdown(raw: string): ChangelogEntry[] {
  const entries: ChangelogEntry[] = [];
  let current: ChangelogEntry | null = null;

  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    const headingMatch = /^##\s+([^\s·]+)\s*·\s*(.+)$/.exec(line);
    if (headingMatch) {
      if (current) entries.push(current);
      const version = headingMatch[1].trim();
      current = {
        version,
        date: headingMatch[2].trim(),
        summary: "",
        bullets: [],
        releaseUrl: `${GITHUB_RELEASES_TAG_BASE}/v${version}`,
      };
      continue;
    }

    if (!current || !line) continue;

    if (line.startsWith("- ")) {
      current.bullets.push(line.slice(2).trim());
      continue;
    }

    const linkMatch = /^\[[^\]]+\]\((https?:\/\/[^)]+)\)$/.exec(line);
    if (linkMatch) {
      current.releaseUrl = linkMatch[1];
      continue;
    }

    if (!current.summary) {
      current.summary = line;
    }
  }

  if (current) entries.push(current);
  return entries;
}

export function getChangelog(locale: Locale, maxVersion?: string): ChangelogEntry[] {
  const filename = locale === "zh-CN" ? "CHANGELOG.zh-CN.md" : "CHANGELOG.md";
  let entries = FALLBACK_CHANGELOG[locale];

  const candidatePaths = [
    resolve(process.cwd(), "..", filename),
    resolve(process.cwd(), filename),
  ];

  for (const filePath of candidatePaths) {
    try {
      const content = readFileSync(/*turbopackIgnore: true*/ filePath, "utf8");
      const parsed = parseChangelogMarkdown(content);
      if (parsed.length > 0) {
        entries = parsed;
      }
      break;
    } catch {
      // Root-directory-isolated deploys fall back to built-in notes cleanly.
    }
  }

  if (maxVersion) {
    const publishedOnly = entries.filter((entry) => compareSemver(entry.version, maxVersion) <= 0);
    if (publishedOnly.length > 0) {
      return publishedOnly;
    }
  }

  return entries;
}
