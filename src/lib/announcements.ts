import changelogRaw from "../../CHANGELOG.md?raw";

export interface AnnouncementSection {
  title: string;
  items: string[];
}

export interface Announcement {
  version: string;
  date: string;
  summary: string;
  sections: AnnouncementSection[];
}

const releaseHeading = /^##\s+\[?v?(\d+(?:\.\d+)*)\]?(?:\s*-\s*(\d{4}-\d{2}-\d{2}))?\s*$/;
const sectionHeading = /^###\s+(.+?)\s*$/;

export function parseChangelog(raw: string): Announcement[] {
  const releases: Announcement[] = [];
  let current: Announcement | null = null;
  let currentSection: AnnouncementSection | null = null;

  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    const release = line.match(releaseHeading);

    if (release) {
      if (current) releases.push(current);
      current = {
        version: release[1],
        date: release[2] ?? "",
        summary: "",
        sections: [],
      };
      currentSection = null;
      continue;
    }

    if (!current) continue;

    const section = line.match(sectionHeading);
    if (section) {
      currentSection = { title: section[1], items: [] };
      current.sections.push(currentSection);
      continue;
    }

    if (!line) continue;

    if (line.startsWith(">") && !current.summary) {
      current.summary = line.replace(/^>\s?/, "").trim();
      continue;
    }

    if (line.startsWith("- ")) {
      if (!currentSection) {
        currentSection = { title: "更新", items: [] };
        current.sections.push(currentSection);
      }
      currentSection.items.push(line.slice(2).trim());
    }
  }

  if (current) releases.push(current);
  return releases;
}

export const announcementReleases = parseChangelog(changelogRaw);
