export interface GitHubRelease {
  tag_name: string;
  name?: string | null;
  body?: string | null;
  html_url: string;
  published_at?: string | null;
  prerelease?: boolean;
}

export interface UpdateInfo {
  release: GitHubRelease;
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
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

export async function fetchLatestRelease(repo: string): Promise<GitHubRelease> {
  const trimmed = repo.trim();
  if (!trimmed) {
    throw new Error("还没有配置 GitHub 仓库，请到设置中填写 owner/repo。");
  }
  const response = await fetch(`https://api.github.com/repos/${trimmed}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (response.status === 404) {
    throw new Error(`仓库 ${trimmed} 不存在，或还没有发布 Release。`);
  }
  if (!response.ok) {
    throw new Error(`GitHub 请求失败（HTTP ${response.status}）`);
  }
  return (await response.json()) as GitHubRelease;
}

export async function checkUpdate(repo: string, currentVersion: string): Promise<UpdateInfo> {
  const release = await fetchLatestRelease(repo);
  const latestVersion = normalizeVersion(release.tag_name || release.name || "");
  return {
    release,
    currentVersion: normalizeVersion(currentVersion),
    latestVersion,
    hasUpdate: latestVersion ? compareVersions(latestVersion, currentVersion) > 0 : false,
  };
}
