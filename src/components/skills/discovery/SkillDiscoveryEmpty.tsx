import { Button } from "@/components/ui/button";
import { describeRepoFailures } from "../repoFailures";
import type { SkillDiscovery } from "./useSkillDiscovery";
import type { SkillsPageProps } from "./skillDiscoveryData";

export function SkillDiscoveryEmpty({
  t,
  query,
  setQuery,
  statusFilter,
  setStatusFilter,
  skillsShQuery,
  discoverError,
  discoverErrorValue,
  repoFailures,
  skillsShError,
  isSkillsSh,
  isExternalMarket,
  effectiveSource,
  marketQuery,
  marketError,
  marketErrorValue,
  wellKnownUrl,
  refreshMarket,
  enabledRepos,
  retrySkillsSh,
  repoRows,
  normalizedQuery,
  reload,
  onOpenRepoManager,
}: Pick<
  SkillDiscovery,
  | "t"
  | "query"
  | "setQuery"
  | "statusFilter"
  | "setStatusFilter"
  | "skillsShQuery"
  | "discoverError"
  | "discoverErrorValue"
  | "repoFailures"
  | "skillsShError"
  | "isSkillsSh"
  | "isExternalMarket"
  | "effectiveSource"
  | "marketQuery"
  | "marketError"
  | "marketErrorValue"
  | "wellKnownUrl"
  | "refreshMarket"
  | "enabledRepos"
  | "retrySkillsSh"
  | "repoRows"
  | "normalizedQuery"
  | "reload"
> &
  Pick<SkillsPageProps, "onOpenRepoManager">) {
  let title = "";
  let body = "";
  let buttons: Array<{ label: string; onClick: () => void }> = [];
  if (isSkillsSh) {
    if (skillsShError) {
      title = t("skills.skillssh.error");
      buttons = [{ label: t("common.retry"), onClick: retrySkillsSh }];
    } else if (skillsShQuery.length < 2) {
      if (normalizedQuery.length >= 2) {
        title = t("skillsPage.noMatch", { query: query.trim() });
        body = t("skillsPage.discover.skillsShHint");
      } else {
        body = t("skillsPage.discover.skillsShHint");
      }
    } else {
      title = t("skillsPage.discover.skillsShNone", { query: skillsShQuery });
    }
  } else if (isExternalMarket) {
    if (marketError) {
      title = t("skillsPage.discover.marketError", {
        defaultValue: "Failed to load marketplace",
      });
      body = String(marketErrorValue ?? "");
      buttons = [{ label: t("common.retry"), onClick: refreshMarket }];
    } else if (effectiveSource === "well_known" && !wellKnownUrl.trim()) {
      title = t("skillsPage.discover.wellKnownEmptyTitle", {
        defaultValue: "Discover skills via /.well-known/agent-skills/index.json",
      });
      body = t("skillsPage.discover.wellKnownEmptyBody", {
        defaultValue:
          "Enter any HTTPS domain or index URL above to discover SHA-256 verified skills (Cloudflare RFC 0.2.0).",
      });
    } else if (effectiveSource === "skillsmp" && marketQuery.trim().length < 2) {
      body = t("skillsPage.discover.skillsmpHint", {
        defaultValue:
          "Type at least 2 characters above and press Enter to search SkillsMP (4.5M+ public GitHub skills).",
      });
    } else {
      title = t("skillsPage.noMatch", {
        query: (marketQuery || query || wellKnownUrl).trim(),
      });
      buttons = [{ label: t("common.retry"), onClick: refreshMarket }];
    }
  } else if (discoverError) {
    title = t("skillsPage.discover.loadFailed");
    body = String(discoverErrorValue ?? "");
    buttons = [
      { label: t("common.retry"), onClick: reload },
      {
        label: t("skillsPage.discover.manageRepos"),
        onClick: onOpenRepoManager,
      },
    ];
  } else if (repoRows.length === 0) {
    // 后端逐仓库报告了失败：如实写哪些没读到、为什么；否则是读到了但里面没有 Skill
    title =
      repoFailures.length > 0
        ? t("skillsPage.discover.loadFailed")
        : t("skillsPage.discover.noneRead");
    body =
      repoFailures.length > 0
        ? t("skillsPage.repoFail.title", {
            count: repoFailures.length,
            repos: describeRepoFailures(repoFailures, t),
          })
        : t("skillsPage.discover.noneReadBody", {
            count: enabledRepos.length,
          });
    buttons = [
      { label: t("common.retry"), onClick: reload },
      {
        label: t("skillsPage.discover.manageRepos"),
        onClick: onOpenRepoManager,
      },
    ];
  } else if (statusFilter === "uninstalled" && !normalizedQuery) {
    title = t("skillsPage.discover.allInstalled");
    buttons = [
      {
        label: t("skillsPage.discover.showAll"),
        onClick: () => setStatusFilter("all"),
      },
    ];
  } else {
    title = t("skillsPage.noMatch", { query: query.trim() });
    buttons = [
      {
        label: t("mcpPage.clearSearch"),
        onClick: () => {
          setQuery("");
          setStatusFilter("all");
        },
      },
    ];
  }
  return (
    <div className="flex flex-col items-center gap-2 px-6 py-10 text-center">
      {title && <h2 className="m-0 text-section">{title}</h2>}
      {body && (
        <p className="m-0 max-w-[460px] break-words text-body text-fg-2">
          {body}
        </p>
      )}
      {buttons.length > 0 && (
        <div className="flex flex-wrap justify-center gap-2 pt-1">
          {buttons.map((button) => (
            <Button
              key={button.label}
              type="button"
              variant="neutral"
              size="regular"
              onClick={button.onClick}
            >
              {button.label}
            </Button>
          ))}
        </div>
      )}
    </div>
  );
}
