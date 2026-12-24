import React from "react";
import type { AppId } from "@/lib/api/types";
import type {
  DiscoverableSkill,
  MarketplaceSkill,
  SkillMarketplaceSource,
} from "@/lib/api/skills";
import { GITHUB_HOST, repoWebUrl } from "../repoUrl";

/** 发现列表每行高度（h-14），虚拟化按这个算 */
export const ROW_HEIGHT = 56;

export type SkillsPageSource = "repos" | "skillssh" | SkillMarketplaceSource;

export const MARKETPLACE_SOURCES: readonly SkillMarketplaceSource[] = [
  "clawhub",
  "skillhub",
  "modelscope",
  "skillsmp",
  "well_known",
];

export function isExternalMarketplaceSource(
  source: SkillsPageSource,
): source is SkillMarketplaceSource {
  return (MARKETPLACE_SOURCES as readonly string[]).includes(source);
}

export interface SkillMarketSettings {
  skillsmpApiKey: string;
  modelscopeApiKey: string;
  wellKnownSites: string[];
}

const SKILL_MARKET_SETTINGS_KEY = "agent-party:skill-market-settings:v1";

export const DEFAULT_SKILL_MARKET_SETTINGS: SkillMarketSettings = {
  skillsmpApiKey: "",
  modelscopeApiKey: "",
  wellKnownSites: ["https://skillsmp.com"],
};

export function loadSkillMarketSettings(): SkillMarketSettings {
  if (typeof window === "undefined") {
    return {
      ...DEFAULT_SKILL_MARKET_SETTINGS,
      wellKnownSites: [...DEFAULT_SKILL_MARKET_SETTINGS.wellKnownSites],
    };
  }
  try {
    const raw = window.localStorage.getItem(SKILL_MARKET_SETTINGS_KEY);
    if (!raw) {
      return {
        ...DEFAULT_SKILL_MARKET_SETTINGS,
        wellKnownSites: [...DEFAULT_SKILL_MARKET_SETTINGS.wellKnownSites],
      };
    }
    const parsed = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) {
      return { ...DEFAULT_SKILL_MARKET_SETTINGS };
    }
    const sites = Array.isArray(parsed.wellKnownSites)
      ? parsed.wellKnownSites.filter(
          (s: unknown): s is string => typeof s === "string" && Boolean(s.trim()),
        )
      : [...DEFAULT_SKILL_MARKET_SETTINGS.wellKnownSites];
    return {
      skillsmpApiKey:
        typeof parsed.skillsmpApiKey === "string" ? parsed.skillsmpApiKey : "",
      modelscopeApiKey:
        typeof parsed.modelscopeApiKey === "string"
          ? parsed.modelscopeApiKey
          : "",
      wellKnownSites: sites,
    };
  } catch {
    return { ...DEFAULT_SKILL_MARKET_SETTINGS };
  }
}

export function saveSkillMarketSettings(settings: SkillMarketSettings): void {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(
    SKILL_MARKET_SETTINGS_KEY,
    JSON.stringify(settings),
  );
}

type InstallRunner = <T extends { id: string }>(
  install: (firstApp: AppId | null) => Promise<T[]>,
  apps?: AppId[],
) => Promise<{
  installed: T[];
  failures: Array<{ id: string; app: AppId; error: unknown }>;
}>;

export const SKILLSSH_PAGE_SIZE = 20;

export interface SkillsPageProps {
  /**
   * 「已安装 / 发现」页签（由外层渲染，两段共用一条页签行）；
   * 传入的内容放在页签行右侧（安装到、搜索）。
   */
  renderViewTabs: (trailing: React.ReactNode) => React.ReactNode;
  visibleAppIds: AppId[];
  installTargets: AppId[];
  onInstallTargetsChange: (apps: AppId[]) => void;
  installTo: InstallRunner;
  /** 「已安装 · 3 个应用 ›」：切到已安装段并定位到那一行 */
  onShowInstalled: (skillId: string) => void;
  onOpenRepoManager: () => void;
  /** 安装后有应用没能启用：交给已安装段标 ⚠ */
  onEnableFailures: (
    failures: Array<{ id: string; app: AppId; error: unknown }>,
  ) => void;
  initialQuery?: string;
  /** Profile discovery only stores resources in the library. */
  libraryOnly?: boolean;
  onBusyChange?: (busy: boolean) => void;
}

export interface DiscoverRow {
  key: string;
  name: string;
  directory: string;
  description: string;
  repoOwner: string;
  repoName: string;
  installs?: number;
  stars?: number;
  version?: string;
  category?: string;
  tags?: string[];
  updatedAt?: string;
  verified?: boolean;
  audited?: boolean;
  marketSource?: string;
  skill: DiscoverableSkill;
  marketplaceSkill?: MarketplaceSkill;
}

/** 发现行的文档地址：优先 SKILL.md / 市场详情页，缺省回落到仓库首页 */
export function discoverDocsUrl(row: DiscoverRow): string | undefined {
  if (row.marketplaceSkill?.detailUrl) return row.marketplaceSkill.detailUrl;
  if (row.skill.readmeUrl) return row.skill.readmeUrl;
  if (row.repoOwner && row.repoName) {
    return repoWebUrl({
      host: row.skill.repoHost,
      owner: row.repoOwner,
      name: row.repoName,
    });
  }
  return undefined;
}

/**
 * 主机也算进去：仓库只按 owner/name 定位，同一路径换了主机（GitHub → GitLab）后，
 * 之前装的那个不是同一个技能。后端把这种情况当目录冲突，这里对不上键就会落到
 * `installedByDir` 给出同样的「目录被占用」。
 */
export function installedKey(
  directory: string,
  owner?: string,
  name?: string,
  host?: string,
) {
  const dir = directory.split(/[/\\]/).pop()?.toLowerCase() ?? "";
  const repo = owner && name ? `${host || GITHUB_HOST}/${owner}/${name}` : "";
  return `${dir}:${repo.toLowerCase()}`;
}

export function formatInstalls(count: number, locale: string): string {
  try {
    return new Intl.NumberFormat(locale, {
      notation: "compact",
      maximumFractionDigits: 1,
    }).format(count);
  } catch {
    return String(count);
  }
}
