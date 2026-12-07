import { useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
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
  project,
  config,
  setConfig,
  resourceSearch,
  setResourceSearch,
  resources,
  toggleResource,
}: ProfileResourcesSectionProps) {
  const { t } = useTranslation();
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

  return (
    <div hidden={hidden} className="space-y-5">
      <p className="text-sm text-fg-2">
        {t(
          project
            ? "profiles.editor.projectResourcesManagedHint"
            : "profiles.editor.resourcesManagedHint",
        )}
      </p>
      <div data-unsaved-ignore>
        <Input
          aria-label={t("profiles.editor.searchResources")}
          placeholder={t("profiles.editor.searchResources")}
          value={resourceSearch}
          onChange={(event) => setResourceSearch(event.target.value)}
        />
      </div>
      <div className="grid gap-5 lg:grid-cols-2">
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
          return (
            <fieldset
              key={key}
              className="min-w-0 rounded-panel border border-border p-4"
            >
              <legend className="px-1 text-sm font-medium">
                {label} ·{" "}
                {t("profiles.editor.selectedCount", {
                  count: selected.length,
                })}
              </legend>
              {missingIds.length > 0 && (
                <p className="mb-3 text-xs text-fg-2">
                  {t("profiles.editor.missingResourcesHint")}
                </p>
              )}
              {tagOptions.length > 0 && (
                <div data-unsaved-ignore>
                  <ResourceTagFilterBar
                    compact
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
                    onEnableAll={() => batchSetResources(key, visibleIds, true)}
                    onDisableAll={() =>
                      batchSetResources(key, visibleIds, false)
                    }
                  />
                </div>
              )}
              {visible.length === 0 && (
                <p className="py-4 text-sm text-fg-2">
                  {t(
                    entries.length
                      ? "profiles.editor.noMatchingResources"
                      : "profiles.editor.emptyResources",
                  )}
                </p>
              )}
              <div className="max-h-[50vh] space-y-2 overflow-y-auto">
                {visible.map((resource) => (
                  <label
                    key={resource.id}
                    className={`flex min-h-11 cursor-pointer items-start gap-3 rounded-control border px-3 py-2.5 text-sm ${selected.includes(resource.id) ? "border-primary/30 bg-primary/5" : "border-border hover:bg-muted/40"}`}
                  >
                    <Checkbox
                      className="mt-0.5"
                      checked={selected.includes(resource.id)}
                      onCheckedChange={(checked) =>
                        toggleResource(key, resource.id, checked === true)
                      }
                    />
                    <span className="min-w-0">
                      <span className="block break-words font-medium">
                        {resource.name}
                      </span>
                      {resource.description && (
                        <span className="mt-1 line-clamp-2 block text-xs text-fg-2">
                          {resource.description}
                        </span>
                      )}
                      {resource.tags && resource.tags.length > 0 && (
                        <ResourceTagBadges
                          tags={resource.tags}
                          activeTags={activeTags}
                          onToggleTag={(tag) => toggleGroupTag(key, tag)}
                          className="mt-1.5"
                        />
                      )}
                      {resource.missing && (
                        <span className="block break-all text-xs text-fg-2">
                          {t("profiles.editor.unavailable")}
                          {resource.name !== resource.id && ` (${resource.id})`}
                        </span>
                      )}
                    </span>
                  </label>
                ))}
              </div>
            </fieldset>
          );
        })}
      </div>
    </div>
  );
}
