export const GITHUB_UPDATE_REPO = "Slammingbang/MTool";
export const GITEE_UPDATE_REPO = "xiaobaibo/MTool";

export interface ReleaseAsset {
  name: string;
  browser_download_url: string;
}

export interface GitHubRelease {
  tag_name: string;
  name?: string | null;
  body?: string | null;
  html_url: string;
  published_at?: string | null;
  prerelease?: boolean;
  assets?: ReleaseAsset[];
}

export interface UpdateInfo {
  release: GitHubRelease;
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  source: "gitee" | "github";
}

interface GiteeRelease {
  tag_name: string;
  name?: string | null;
  body?: string | null;
  created_at?: string | null;
  published_at?: string | null;
  prerelease?: boolean;
  assets?: ReleaseAsset[];
}

export function normalizeVersion(version: string): string {
  return version.trim().replace(/^v/i, "").split("-")[0];
}

export function compareVersions(left: string, right: string): number {
  const leftParts = normalizeVersion(left).split(".").map((part) => Number.parseInt(part, 10) || 0);
  const rightParts = normalizeVersion(right).split(".").map((part) => Number.parseInt(part, 10) || 0);
  const length = Math.max(leftParts.length, rightParts.length);
  for (let index = 0; index < length; index += 1) {
    const leftValue = leftParts[index] ?? 0;
    const rightValue = rightParts[index] ?? 0;
    if (leftValue !== rightValue) return leftValue > rightValue ? 1 : -1;
  }
  return 0;
}

function toRelease(release: GiteeRelease, repo: string, source: "gitee" | "github"): GitHubRelease {
  return {
    tag_name: release.tag_name,
    name: release.name,
    body: release.body,
    html_url:
      source === "gitee"
        ? `https://gitee.com/${repo}/releases/tag/${encodeURIComponent(release.tag_name)}`
        : "",
    published_at: release.published_at ?? release.created_at ?? null,
    prerelease: release.prerelease,
    assets: release.assets ?? [],
  };
}

export async function fetchLatestGiteeRelease(repo: string): Promise<GitHubRelease> {
  const trimmed = repo.trim();
  if (!trimmed) throw new Error("还没有配置 Gitee 仓库。");
  const response = await fetch(`https://gitee.com/api/v5/repos/${trimmed}/releases/latest`);
  if (response.status === 404) {
    throw new Error(`Gitee 仓库 ${trimmed} 不存在，或还没有发布 Release。`);
  }
  if (!response.ok) {
    throw new Error(`Gitee 请求失败（HTTP ${response.status}）`);
  }
  return toRelease((await response.json()) as GiteeRelease, trimmed, "gitee");
}

export async function fetchLatestGitHubRelease(repo: string): Promise<GitHubRelease> {
  const trimmed = repo.trim();
  if (!trimmed) throw new Error("还没有配置 GitHub 仓库。");
  const response = await fetch(`https://api.github.com/repos/${trimmed}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (response.status === 404) {
    throw new Error(`GitHub 仓库 ${trimmed} 不存在，或还没有发布 Release。`);
  }
  if (!response.ok) {
    throw new Error(`GitHub 请求失败（HTTP ${response.status}）`);
  }
  const release = (await response.json()) as GitHubRelease;
  return {
    ...release,
    html_url: release.html_url || `https://github.com/${trimmed}/releases/tag/${encodeURIComponent(release.tag_name)}`,
  };
}

export async function fetchLatestReleaseFromAny(
  githubRepo: string,
  giteeRepo: string,
): Promise<{ release: GitHubRelease; source: "gitee" | "github" }> {
  const errors: string[] = [];
  if (giteeRepo.trim()) {
    try {
      return { release: await fetchLatestGiteeRelease(giteeRepo), source: "gitee" };
    } catch (reason) {
      errors.push(`Gitee：${reason instanceof Error ? reason.message : String(reason)}`);
    }
  }
  if (githubRepo.trim()) {
    try {
      return { release: await fetchLatestGitHubRelease(githubRepo), source: "github" };
    } catch (reason) {
      errors.push(`GitHub：${reason instanceof Error ? reason.message : String(reason)}`);
    }
  }
  throw new Error(errors.join("；") || "还没有配置更新仓库。");
}

export async function checkUpdate(
  githubRepo: string,
  giteeRepo: string,
  currentVersion: string,
): Promise<UpdateInfo> {
  const { release, source } = await fetchLatestReleaseFromAny(githubRepo, giteeRepo);
  const latestVersion = normalizeVersion(release.tag_name || release.name || "");
  return {
    release,
    currentVersion: normalizeVersion(currentVersion),
    latestVersion,
    hasUpdate: latestVersion ? compareVersions(latestVersion, currentVersion) > 0 : false,
    source,
  };
}
