import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { Compass, Download, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { SearchField } from "@/components/ui/search-field";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import {
  ProfileMcpAddDialog,
  ProfileSkillAddDialog,
  type ProfileResourceAction,
} from "./ProfileResourceAddDialog";
import {
  ResourceTagBadges,
  ResourceTagFilterBar,
  collectTagCounts,
  matchesSelectedTags,
} from "@/components/resources/ResourceTagFilterBar";
import type { Profile, ProfileConfig, ProfileScope } from "@/lib/api/profiles";

/** 一类可选资源（MCP 或 Skill）的展示信息。 */
export interface ProfileResourceGroup {
  key: "mcpIds" | "skillIds";
  kind: "mcp" | "skills";
  label: string;
  available: {
    id: string;
    name: string;
    description?: string;
    tags?: string[];
  }[];
}

interface ProfileResourcesSectionProps {
  hidden: boolean;
  profile: Profile;
  scope: ProfileScope;
  project: boolean;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
  resourceSearch: string;
  setResourceSearch: (value: string) => void;
  resources: ProfileResourceGroup[];
  onInteractionBlockedChange?: (blocked: boolean) => void;
  toggleResource: (
    key: "mcpIds" | "skillIds",
    resourceId: string,
    checked: boolean,
  ) => void;
}

/** 「资源」页签：按搜索和标签筛选的 MCP / Skill 选择。 */
export function ProfileResourcesSection({
  hidden,
  profile,
  scope,
  config,
  setConfig,
  resourceSearch,
  setResourceSearch,
  resources,
  toggleResource,
  onInteractionBlockedChange,
}: ProfileResourcesSectionProps) {
  const { t } = useTranslation();
  const [action, setAction] = useState<ProfileResourceAction | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const previouslyOpen = useRef(false);
  const blocked = action !== null;
  useEffect(() => {
    onInteractionBlockedChange?.(blocked);
    if (previouslyOpen.current && !blocked) triggerRef.current?.focus();
    previouslyOpen.current = blocked;
    return () => onInteractionBlockedChange?.(false);
  }, [blocked, onInteractionBlockedChange]);
  const openAction = (next: ProfileResourceAction, trigger: HTMLButtonElement) => {
    triggerRef.current = trigger;
    setAction(next);
  };
  const closeAction = () => setAction(null);
  const [selectedTagsByKey, setSelectedTagsByKey] = useState<
    Record<"mcpIds" | "skillIds", string[]>
  >({
    mcpIds: [],
    skillIds: [],
  });

  const toggleGroupTag = (key: "mcpIds" | "skillIds", tag: string) => {
    setSelectedTagsByKey((prev) => {
      const current = prev[key];
      const next = current.includes(tag)
        ? current.filter((item) => item !== tag)
        : [...current, tag];
      return { ...prev, [key]: next };
    });
  };

  const clearGroupTags = (key: "mcpIds" | "skillIds") => {
    setSelectedTagsByKey((prev) => ({ ...prev, [key]: [] }));
  };

  const batchSetResources = (
    key: "mcpIds" | "skillIds",
    resourceIds: string[],
    checked: boolean,
  ) => {
    if (resourceIds.length === 0) return;
    setConfig((current) => {
      if (checked) {
        return {
          ...current,
          [key]: [...new Set([...current[key], ...resourceIds])],
        };
      }
      const removeSet = new Set(resourceIds);
      return {
        ...current,
        [key]: current[key].filter((item) => !removeSet.has(item)),
      };
    });
  };

  const singleGroup = resources.length === 1;
  const searchPlaceholder = singleGroup
    ? resources[0].key === "mcpIds"
      ? t("mcpPage.searchPlaceholder", {
          defaultValue: t("profiles.editor.searchResources"),
        })
      : t("skillsPage.searchPlaceholder", {
          defaultValue: t("profiles.editor.searchResources"),
        })
    : t("profiles.editor.searchResources");

  const renderActionButtons = (key: "mcpIds" | "skillIds") => (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-unsaved-ignore
    >
      <Button
        type="button"
        variant="quiet"
        size="compact"
        onClick={(event) =>
          openAction(
            key === "mcpIds" ? "mcp-create" : "skills-import",
            event.currentTarget,
          )
        }
      >
        <Download className="h-3.5 w-3.5" aria-hidden="true" />
        {t("profiles.resources.import", { defaultValue: "Import" })}
      </Button>
      <Button
        type="button"
        variant={key === "mcpIds" ? "quiet" : "solid"}
        size="compact"
        onClick={(event) =>
          openAction(
            key === "mcpIds" ? "mcp-market" : "skills-market",
            event.currentTarget,
          )
        }
      >
        <Compass className="h-3.5 w-3.5" aria-hidden="true" />
        {t("profiles.resources.market", { defaultValue: "Market" })}
      </Button>
      {key === "mcpIds" && (
        <Button
          type="button"
          variant="solid"
          size="compact"
          onClick={(event) => openAction("mcp-create", event.currentTarget)}
        >
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          {t("profiles.resources.newMcp", { defaultValue: "New MCP" })}
        </Button>
      )}
    </div>
  );

  return (
    <div hidden={hidden} className="space-y-3">
      {!singleGroup && (
        <div className="flex flex-wrap items-center gap-3" data-unsaved-ignore>
          <SearchField
            containerClassName="w-[320px] min-w-[180px] max-w-full shrink"
            aria-label={t("profiles.editor.searchResources")}
            placeholder={searchPlaceholder}
            clearLabel={t("common.clear")}
            value={resourceSearch}
            onValueChange={setResourceSearch}
          />
          <p className="m-0 text-caption text-fg-2">
            {t("profiles.resources.draftHint", {
              defaultValue:
                "Select resources for this profile. New and imported resources are added to the library and selected here; apply the profile to enable them.",
            })}
          </p>
        </div>
      )}
      <div
        className={
          singleGroup ? "space-y-3" : "grid gap-5 lg:grid-cols-2"
        }
      >
        {resources.map(({ key, kind, label, available }) => {
          const selected = config[key];
          const availableIds = new Set(available.map((item) => item.id));
          const missingIds = [
            ...new Set([...(profile.payload[kind][scope] ?? []), ...selected]),
          ].filter((resourceId) => !availableIds.has(resourceId));
          const entries = [
            ...available.map((item) => ({
              id: item.id,
              name: item.name,
              description: item.description,
              tags: item.tags,
              missing: false,
            })),
            ...missingIds.map((resourceId) => ({
              id: resourceId,
              name:
                profile.payload.resourceNames?.[scope]?.[kind]?.[resourceId] ||
                resourceId,
              description: undefined,
              tags: undefined as string[] | undefined,
              missing: true,
            })),
          ];
          const tagOptions = collectTagCounts(available);
          const validTagSet = new Set(tagOptions.map((item) => item.tag));
          const activeTags = selectedTagsByKey[key].filter((tag) =>
            validTagSet.has(tag),
          );
          const search = resourceSearch.trim().toLocaleLowerCase();
          const visible = entries.filter((item) => {
            if (!matchesSelectedTags(item.tags, activeTags)) return false;
            if (!search) return true;
            return `${item.name} ${item.id} ${item.description ?? ""} ${(item.tags ?? []).join(" ")}`
              .toLocaleLowerCase()
              .includes(search);
          });
          const visibleIds = visible.map((item) => item.id);
          const canSelectAllVisible = visibleIds.some(
            (resourceId) => !selected.includes(resourceId),
          );
          const canDeselectAnyVisible = visibleIds.some((resourceId) =>
            selected.includes(resourceId),
          );
          const selectedSummary = `${label} · ${t("profiles.editor.selectedCount", { count: selected.length })}`;

          return (
            <fieldset
              key={key}
              className="m-0 min-w-0 space-y-3 border-0 p-0"
            >
              <legend className="sr-only">{selectedSummary}</legend>

              {singleGroup && (
                <>
                  <div
                    className="flex min-h-10 flex-wrap items-center gap-3"
                    data-unsaved-ignore
                  >
                    <SearchField
                      containerClassName="w-[320px] min-w-[180px] max-w-full shrink"
                      aria-label={t("profiles.editor.searchResources")}
                      placeholder={searchPlaceholder}
                      clearLabel={t("common.clear")}
                      value={resourceSearch}
                      onValueChange={setResourceSearch}
                    />
                    <span className="shrink-0 whitespace-nowrap text-caption tabular-nums text-fg-2">
                      {t("profiles.editor.selectedCount", {
                        count: selected.length,
                      })}{" "}
                      / {entries.length}
                    </span>
                    <div className="ms-auto">{renderActionButtons(key)}</div>
                  </div>
                  <p className="m-0 text-caption text-fg-2">
                    {t("profiles.resources.draftHint", {
                      defaultValue:
                        "Select resources for this profile. New and imported resources are added to the library and selected here; apply the profile to enable them.",
                    })}
                  </p>
                  {missingIds.length > 0 && (
                    <p className="m-0 text-caption text-warning-text">
                      {t("profiles.editor.missingResourcesHint")}
                    </p>
                  )}
                  {tagOptions.length > 0 && (
                    <div data-unsaved-ignore>
                      <ResourceTagFilterBar
                        compact
                        className="mb-0"
                        tags={tagOptions}
                        selectedTags={activeTags}
                        onToggleTag={(tag) => toggleGroupTag(key, tag)}
                        onClearTags={() => clearGroupTags(key)}
                        enableLabel={t("resourceTags.selectMatchedCount", {
                          count: visibleIds.length,
                        })}
                        disableLabel={t("resourceTags.deselectMatchedCount", {
                          count: visibleIds.length,
                        })}
                        enableDisabled={!canSelectAllVisible}
                        disableDisabled={!canDeselectAnyVisible}
                        onEnableAll={() =>
                          batchSetResources(key, visibleIds, true)
                        }
                        onDisableAll={() =>
                          batchSetResources(key, visibleIds, false)
                        }
                      />
                    </div>
                  )}
                </>
              )}

              <div className={cn(SURFACE_CARD_CLASS, "overflow-hidden")}>
                {!singleGroup && (
                  <div className="space-y-2.5 border-b border-border px-4 py-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-body font-medium text-fg-1">
                        {selectedSummary}
                      </span>
                      {renderActionButtons(key)}
                    </div>
                    {missingIds.length > 0 && (
                      <p className="m-0 text-caption text-warning-text">
                        {t("profiles.editor.missingResourcesHint")}
                      </p>
                    )}
                    {tagOptions.length > 0 && (
                      <div data-unsaved-ignore>
                        <ResourceTagFilterBar
                          compact
                          className="mb-0"
                          tags={tagOptions}
                          selectedTags={activeTags}
                          onToggleTag={(tag) => toggleGroupTag(key, tag)}
                          onClearTags={() => clearGroupTags(key)}
                          enableLabel={t("resourceTags.selectMatchedCount", {
                            count: visibleIds.length,
                          })}
                          disableLabel={t("resourceTags.deselectMatchedCount", {
                            count: visibleIds.length,
                          })}
                          enableDisabled={!canSelectAllVisible}
                          disableDisabled={!canDeselectAnyVisible}
                          onEnableAll={() =>
                            batchSetResources(key, visibleIds, true)
                          }
                          onDisableAll={() =>
                            batchSetResources(key, visibleIds, false)
                          }
                        />
                      </div>
                    )}
                  </div>
                )}

                {visible.length === 0 ? (
                  <p className="m-0 px-6 py-10 text-center text-body text-fg-2">
                    {t(
                      entries.length
                        ? "profiles.editor.noMatchingResources"
                        : "profiles.editor.emptyResources",
                    )}
                  </p>
                ) : (
                  <ul
                    className={cn(
                      "m-0 list-none divide-y divide-border p-0",
                      !singleGroup && "max-h-[50vh] overflow-y-auto",
                    )}
                  >
                    {visible.map((resource) => {
                      const isSelected = selected.includes(resource.id);
                      return (
                        <li key={resource.id}>
                          <label
                            className={cn(
                              "flex min-h-14 cursor-pointer items-center gap-3 px-4 py-2.5 text-body transition-colors duration-150",
                              isSelected
                                ? "bg-action-soft/30 hover:bg-action-soft/45"
                                : "hover:bg-subtle",
                            )}
                          >
                            <Checkbox
                              checked={isSelected}
                              onCheckedChange={(checked) =>
                                toggleResource(
                                  key,
                                  resource.id,
                                  checked === true,
                                )
                              }
                            />
                            <span className="min-w-0 flex-1">
                              <span className="flex flex-wrap items-center gap-1.5">
                                <span className="break-words font-medium text-fg-1">
                                  {resource.name}
                                </span>
                                {resource.tags && resource.tags.length > 0 && (
                                  <ResourceTagBadges
                                    tags={resource.tags}
                                    activeTags={activeTags}
                                    onToggleTag={(tag) =>
                                      toggleGroupTag(key, tag)
                                    }
                                  />
                                )}
                              </span>
                              {resource.description && (
                                <span className="mt-0.5 line-clamp-2 block text-caption text-fg-2">
                                  {resource.description}
                                </span>
                              )}
                              {resource.missing && (
                                <span className="mt-0.5 block break-all text-caption text-warning-text">
                                  {t("profiles.editor.unavailable")}
                                  {resource.name !== resource.id &&
                                    ` (${resource.id})`}
                                </span>
                              )}
                            </span>
                          </label>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
            </fieldset>
          );
        })}
      </div>
      {(action === "mcp-create" || action === "mcp-market") && (
        <ProfileMcpAddDialog
          market={action === "mcp-market"}
          onSelected={(ids) => batchSetResources("mcpIds", ids, true)}
          onClose={closeAction}
        />
      )}
      {(action === "skills-market" || action === "skills-import") && (
        <ProfileSkillAddDialog
          market={action === "skills-market"}
          onSelected={(ids) => batchSetResources("skillIds", ids, true)}
          onClose={closeAction}
        />
      )}
    </div>
  );
}
