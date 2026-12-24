import {
  AlertTriangle,
  ChevronRight,
  Download,
  ExternalLink,
  Loader2,
  ShieldCheck,
  Star,
} from "lucide-react";
import { settingsApi } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import { formatShortDate } from "@/utils/formatMarketMeta";
import type { SkillDiscovery } from "./useSkillDiscovery";
import {
  discoverDocsUrl,
  formatInstalls,
  type SkillsPageProps,
} from "./skillDiscoveryData";

export function SkillDiscoveryRows({
  t,
  i18n,
  installing,
  failed,
  isSkillsSh,
  isExternalMarket,
  enabledAppCount,
  sourceLabel,
  ambiguousRowKeys,
  statusOf,
  visibleRows,
  rowVirtualizer,
  handleInstall,
  onShowInstalled,
}: Pick<
  SkillDiscovery,
  | "t"
  | "i18n"
  | "installing"
  | "failed"
  | "isSkillsSh"
  | "isExternalMarket"
  | "enabledAppCount"
  | "sourceLabel"
  | "ambiguousRowKeys"
  | "statusOf"
  | "visibleRows"
  | "rowVirtualizer"
  | "handleInstall"
> &
  Pick<SkillsPageProps, "onShowInstalled">) {
  return (
    <>
      {rowVirtualizer.getVirtualItems().map((item) => {
        const index = item.index;
        const row = visibleRows[index];
        const status = statusOf(row);
        const isInstalling = installing.has(row.key);
        const failure = failed[row.key];
        const line2Id = `sk-d-${index}-line2`;
        const repo = `${row.repoOwner}/${row.repoName}`;
        const docsUrl = discoverDocsUrl(row);
        const isUnauditedCommunity =
          isExternalMarket && row.marketSource === "skillsmp" && !row.audited;
        const updatedLabel = formatShortDate(row.updatedAt);
        const tags = row.tags?.filter(Boolean).slice(0, 4) ?? [];
        const hasExtraMeta =
          Boolean(row.category) || Boolean(updatedLabel) || tags.length > 0;
        return (
          <li
            key={item.key}
            data-index={index}
            ref={rowVirtualizer.measureElement}
            aria-setsize={visibleRows.length}
            aria-posinset={index + 1}
            className={cn(
              "absolute inset-x-0 top-0 flex min-h-14 items-start gap-3 py-2.5 pe-3 ps-4",
              index > 0 && "border-t border-border",
            )}
            style={{ transform: `translateY(${item.start}px)` }}
          >
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1">
                <span className="min-w-0 truncate text-body font-medium">
                  {row.name}
                </span>
                {isExternalMarket && row.verified && (
                  <HoverTip
                    content={t("skillsPage.discover.verifiedBadge", {
                      defaultValue: "Verified publisher",
                    })}
                  >
                    <ShieldCheck
                      aria-label={t("skillsPage.discover.verifiedBadge", {
                        defaultValue: "Verified publisher",
                      })}
                      className="h-3.5 w-3.5 shrink-0 text-action-text"
                    />
                  </HoverTip>
                )}
                {isExternalMarket && row.audited && !row.verified && (
                  <span className="shrink-0 rounded-full bg-success-soft px-1.5 py-0.5 text-badge text-success-text">
                    {t("skillsPage.discover.auditedBadge", {
                      defaultValue: "Audited",
                    })}
                  </span>
                )}
                {isUnauditedCommunity && (
                  <HoverTip
                    content={t("skillsPage.discover.unauditedHint", {
                      defaultValue:
                        "Crawled from public GitHub without automated security review.",
                    })}
                  >
                    <span className="inline-flex shrink-0 items-center gap-0.5 rounded-full bg-subtle px-1.5 py-0.5 text-badge text-fg-3">
                      <AlertTriangle className="h-2.5 w-2.5" aria-hidden="true" />
                      {t("skillsPage.discover.unauditedBadge", {
                        defaultValue: "Unaudited",
                      })}
                    </span>
                  </HoverTip>
                )}
                {row.version && (
                  <span className="shrink-0 font-mono text-badge text-fg-3">
                    v{row.version.replace(/^v/i, "")}
                  </span>
                )}
                {!isSkillsSh && !isExternalMarket && (
                  <span
                    title={repo}
                    className="min-w-0 shrink truncate font-mono text-caption text-fg-3"
                  >
                    {repo}
                  </span>
                )}
                {isExternalMarket && row.repoOwner && (
                  <span
                    title={row.repoOwner}
                    className="min-w-0 shrink truncate font-mono text-caption text-fg-3"
                  >
                    {row.repoOwner}
                  </span>
                )}
                {!isSkillsSh &&
                  !isExternalMarket &&
                  ambiguousRowKeys.has(row.key) && (
                    <span
                      title={row.directory}
                      className="min-w-0 shrink truncate font-mono text-caption text-fg-3"
                    >
                      {row.directory}
                    </span>
                  )}
                {typeof row.installs === "number" && row.installs > 0 && (
                  <span
                    className="inline-flex shrink-0 items-center gap-0.5 text-caption tabular-nums text-fg-2"
                    title={t("skills.skillssh.installs", {
                      count: row.installs,
                    })}
                  >
                    <Download
                      aria-hidden="true"
                      className="h-3 w-3"
                      strokeWidth={2}
                    />
                    {formatInstalls(row.installs, i18n.language)}
                  </span>
                )}
                {typeof row.stars === "number" && row.stars > 0 && (
                  <span
                    className="inline-flex shrink-0 items-center gap-0.5 text-caption tabular-nums text-fg-2"
                    title={t("marketplaceMeta.stars", {
                      count: row.stars,
                      defaultValue: "{{count}} stars",
                    })}
                  >
                    <Star
                      aria-hidden="true"
                      className="h-3 w-3"
                      strokeWidth={2}
                    />
                    {formatInstalls(row.stars, i18n.language)}
                  </span>
                )}
              </div>
              <span
                id={line2Id}
                className={cn(
                  "whitespace-normal break-words text-caption leading-relaxed",
                  failure ? "text-danger-text" : "text-fg-2",
                )}
              >
                {failure
                  ? t("skillsPage.discover.installFailed", {
                      reason: failure,
                    })
                  : isSkillsSh
                    ? `skills.sh · ${repo}`
                    : row.description ||
                      (isExternalMarket ? `${row.marketSource} · ${row.directory}` : "")}
              </span>
              {hasExtraMeta && !failure && (
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-badge text-fg-3">
                  {row.category && (
                    <span className="rounded-full bg-subtle px-2 py-0.5 text-fg-2">
                      {row.category}
                    </span>
                  )}
                  {updatedLabel && (
                    <span className="tabular-nums">{updatedLabel}</span>
                  )}
                  {tags.map((tag) => (
                    <span
                      key={tag}
                      className="rounded-full border border-border bg-subtle/60 px-1.5 py-0.5 text-fg-3"
                    >
                      #{tag}
                    </span>
                  ))}
                </div>
              )}
            </div>
            <div className="flex max-w-[180px] shrink-0 items-center justify-end pt-0.5">
              {status.kind === "installed" ? (
                <button
                  type="button"
                  onClick={() => onShowInstalled(status.skill.id)}
                  aria-label={t("skillsPage.discover.installedAria", {
                    name: row.name,
                    count: enabledAppCount(status.skill),
                  })}
                  className="inline-flex h-7 items-center gap-0.5 rounded-control px-2 text-body text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
                >
                  {t("skillsPage.discover.installed")}
                  <ChevronRight className="h-3.5 w-3.5" strokeWidth={2} />
                </button>
              ) : status.kind === "conflict" ? (
                <button
                  type="button"
                  onClick={() => onShowInstalled(status.skill.id)}
                  className="inline-flex min-w-0 items-center gap-0.5 rounded-control px-1 text-right text-caption text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
                >
                  <span className="min-w-0 truncate">
                    {t("skillsPage.discover.dirTaken", {
                      name: status.skill.name,
                      source: sourceLabel(status.skill),
                    })}
                  </span>
                  <ChevronRight
                    className="h-3.5 w-3.5 shrink-0"
                    strokeWidth={2}
                  />
                </button>
              ) : isInstalling ? (
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  aria-disabled="true"
                  aria-label={t("skillsPage.discover.installingAria", {
                    name: row.name,
                  })}
                  className="cursor-not-allowed ps-2.5"
                >
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  {t("skillsPage.discover.installing")}
                </Button>
              ) : (
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={!row.marketplaceSkill && !row.repoOwner}
                  aria-label={
                    failure
                      ? t("skillsPage.discover.retryAria", {
                          name: row.name,
                        })
                      : t("skillsPage.discover.installAria", {
                          name: row.name,
                        })
                  }
                  aria-describedby={failure ? line2Id : undefined}
                  onClick={() => void handleInstall(row)}
                >
                  {failure ? t("common.retry") : t("skills.install")}
                </Button>
              )}
            </div>
            {docsUrl ? (
              <div className="pt-0.5">
                <HoverTip content={t("mcpPage.openDocs")}>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    className="shrink-0"
                    aria-label={t("mcpPage.openDocs")}
                    onClick={() =>
                      void settingsApi
                        .openExternal(docsUrl)
                        .catch(() => undefined)
                    }
                  >
                    <ExternalLink
                      className="h-[15px] w-[15px]"
                      strokeWidth={1.5}
                    />
                  </Button>
                </HoverTip>
              </div>
            ) : (
              <span aria-hidden="true" className="w-7 shrink-0" />
            )}
          </li>
        );
      })}
    </>
  );
}
