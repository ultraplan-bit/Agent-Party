import {
  AlertTriangle,
  Check,
  ChevronRight,
  Download,
  ExternalLink,
  Loader2,
  Plus,
  ShieldCheck,
  Star,
} from "lucide-react";
import { settingsApi } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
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
  columns,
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
  | "columns"
  | "rowVirtualizer"
  | "handleInstall"
> &
  Pick<SkillsPageProps, "onShowInstalled">) {
  return (
    <>
      {rowVirtualizer.getVirtualItems().map((item) => {
        const startIndex = item.index * columns;
        const slice = visibleRows.slice(startIndex, startIndex + columns);
        return (
          <div
            key={item.key}
            data-index={item.index}
            ref={rowVirtualizer.measureElement}
            role="presentation"
            className="absolute inset-x-0 top-0 grid gap-3"
            style={{
              gridTemplateColumns:
                columns === 2
                  ? "repeat(2, minmax(0, 1fr))"
                  : "minmax(0, 1fr)",
              transform: `translateY(${item.start}px)`,
            }}
          >
            {slice.map((row, offset) => {
              const index = startIndex + offset;
              const status = statusOf(row);
              const isInstalling = installing.has(row.key);
              const failure = failed[row.key];
              const line2Id = `sk-d-${index}-line2`;
              const repo = `${row.repoOwner}/${row.repoName}`;
              const docsUrl = discoverDocsUrl(row);
              const isUnauditedCommunity =
                isExternalMarket &&
                row.marketSource === "skillsmp" &&
                !row.audited;
              const updatedLabel = formatShortDate(row.updatedAt);
              const tags = row.tags?.filter(Boolean).slice(0, 4) ?? [];
              const hasExtraMeta =
                Boolean(row.category) ||
                Boolean(updatedLabel) ||
                tags.length > 0;
              const subtitle =
                !isSkillsSh && !isExternalMarket
                  ? ambiguousRowKeys.has(row.key)
                    ? `${repo} · ${row.directory}`
                    : repo
                  : isExternalMarket
                    ? row.repoOwner || row.directory
                    : repo;

              return (
                <div
                  key={row.key}
                  role="listitem"
                  aria-setsize={visibleRows.length}
                  aria-posinset={index + 1}
                  className={cn(
                    "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
                    SURFACE_CARD_CLASS,
                  )}
                >
                  <div className="space-y-2">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-body font-semibold text-fg-1">
                            {row.name}
                          </span>
                          {isExternalMarket && row.verified && (
                            <HoverTip
                              content={t("skillsPage.discover.verifiedBadge", {
                                defaultValue: "Verified publisher",
                              })}
                            >
                              <ShieldCheck
                                aria-label={t(
                                  "skillsPage.discover.verifiedBadge",
                                  {
                                    defaultValue: "Verified publisher",
                                  },
                                )}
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
                                <AlertTriangle
                                  className="h-2.5 w-2.5"
                                  aria-hidden="true"
                                />
                                {t("skillsPage.discover.unauditedBadge", {
                                  defaultValue: "Unaudited",
                                })}
                              </span>
                            </HoverTip>
                          )}
                          {row.version && (
                            <span className="shrink-0 font-mono text-badge tabular-nums text-fg-3">
                              v{row.version.replace(/^v/i, "")}
                            </span>
                          )}
                          {typeof row.installs === "number" &&
                            row.installs > 0 && (
                              <span
                                className="inline-flex shrink-0 items-center gap-0.5 text-badge tabular-nums text-fg-2"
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
                              className="inline-flex shrink-0 items-center gap-0.5 text-badge tabular-nums text-fg-2"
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
                        {subtitle && (
                          <span
                            title={subtitle}
                            className="block truncate font-mono text-caption text-fg-3"
                          >
                            {subtitle}
                          </span>
                        )}
                      </div>
                      {status.kind === "installed" && (
                        <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-success-soft px-2 py-0.5 text-badge font-medium text-success-text">
                          <Check className="h-3 w-3" aria-hidden="true" />
                          {t("skillsPage.discover.installed")}
                        </span>
                      )}
                    </div>

                    <p
                      id={line2Id}
                      className={cn(
                        "m-0 whitespace-normal break-words text-caption leading-relaxed",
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
                            (isExternalMarket
                              ? `${row.marketSource} · ${row.directory}`
                              : "")}
                    </p>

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

                  <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                    {docsUrl ? (
                      <button
                        type="button"
                        aria-label={t("mcpPage.openDocs")}
                        onClick={() =>
                          void settingsApi
                            .openExternal(docsUrl)
                            .catch(() => undefined)
                        }
                        className="inline-flex min-w-0 items-center gap-1 truncate text-caption text-fg-2 underline decoration-border-strong underline-offset-2 hover:text-fg-1"
                      >
                        <ExternalLink
                          className="h-3.5 w-3.5 shrink-0"
                          aria-hidden="true"
                        />
                        <span className="truncate">
                          {t("mcpPage.openDocs")}
                        </span>
                      </button>
                    ) : (
                      <span />
                    )}

                    <div className="flex shrink-0 items-center justify-end">
                      {status.kind === "installed" ? (
                        <Button
                          type="button"
                          variant="neutral"
                          size="compact"
                          onClick={() => onShowInstalled(status.skill.id)}
                          aria-label={t("skillsPage.discover.installedAria", {
                            name: row.name,
                            count: enabledAppCount(status.skill),
                          })}
                        >
                          {t("skillsPage.discover.installed")}
                          <ChevronRight className="h-3.5 w-3.5" strokeWidth={2} />
                        </Button>
                      ) : status.kind === "conflict" ? (
                        <Button
                          type="button"
                          variant="quiet"
                          size="compact"
                          onClick={() => onShowInstalled(status.skill.id)}
                          className="max-w-[200px]"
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
                        </Button>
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
                          variant="solid"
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
                          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                          {failure ? t("common.retry") : t("skills.install")}
                        </Button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        );
      })}
    </>
  );
}
