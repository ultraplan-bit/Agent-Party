import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { HelpTip } from "@/components/ui/help-tip";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { ModelInputWithFetch } from "@/components/providers/forms/shared";
import {
  CLAUDE_MODEL_ROLE_FIELDS,
  CLAUDE_SUBAGENT_MODEL_FIELD,
  hasNativeClaudeDisplayNames,
} from "@/components/providers/forms/modelSettings";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
} from "@/components/providers/forms/hooks/useModelState";

export const CPA_CLAUDE_ROLE_MODEL_KEYS: readonly string[] = [
  ...CLAUDE_MODEL_ROLE_FIELDS.map((field) => field.modelField),
  CLAUDE_SUBAGENT_MODEL_FIELD,
];

export const CPA_CLAUDE_ENV_KEYS: readonly string[] = [
  ...CLAUDE_MODEL_ROLE_FIELDS.flatMap((field) => [
    field.modelField,
    field.displayNameField,
  ]),
  CLAUDE_SUBAGENT_MODEL_FIELD,
];

function applyClaudeModelInput(nextText: string, prevValue: string): string {
  if (hasClaudeOneMMarker(nextText)) {
    return setClaudeOneMMarker(nextText, true);
  }
  if (hasClaudeOneMMarker(prevValue)) {
    return nextText.trim() ? setClaudeOneMMarker(nextText, true) : "";
  }
  return nextText;
}

export function isClaudeUnifiedModelConfig(
  primaryModel: string,
  envModels: Record<string, string>,
): boolean {
  return CPA_CLAUDE_ROLE_MODEL_KEYS.every(
    (key) => (envModels[key] ?? "") === primaryModel,
  );
}

/**
 * Applies a single model value to primary model + all Claude role models + synced display names.
 */
export function buildUnifiedClaudeUpdate(
  nextValue: string,
  prevEnvModels: Record<string, string>,
): { model: string; envModels: Record<string, string> } {
  const nextBase = stripClaudeOneMMarker(nextValue).trim();
  const lockNativeNames = hasNativeClaudeDisplayNames(prevEnvModels);
  const nextEnv: Record<string, string> = { ...prevEnvModels };
  for (const field of CLAUDE_MODEL_ROLE_FIELDS) {
    const oldModelBase = stripClaudeOneMMarker(
      prevEnvModels[field.modelField] ?? "",
    ).trim();
    const displayName = (prevEnvModels[field.displayNameField] ?? "").trim();
    const shouldSyncDisplayName =
      !lockNativeNames && (!displayName || displayName === oldModelBase);
    nextEnv[field.modelField] = nextValue;
    if (shouldSyncDisplayName) {
      nextEnv[field.displayNameField] = nextBase;
    }
  }
  nextEnv[CLAUDE_SUBAGENT_MODEL_FIELD] = nextValue;
  delete nextEnv.ANTHROPIC_SMALL_FAST_MODEL;
  return { model: nextValue, envModels: nextEnv };
}

interface CpaClaudeRoleModelsProps {
  idPrefix: string;
  primaryModel: string;
  envModels: Record<string, string>;
  channelPrefix: string;
  fetchedModels: FetchedModel[];
  isLoadingModels: boolean;
  /** Increment/change when external saved data reloads cleanly so unified mode re-syncs. */
  syncVersion?: number;
  onUpdate: (next: {
    model: string;
    envModels: Record<string, string>;
  }) => void;
}

type RoleRow = {
  role: (typeof CLAUDE_MODEL_ROLE_FIELDS)[number]["role"] | "subagent";
  label: string;
  model: string;
  displayName?: string;
  modelField: string;
  displayNameField?: string;
  inputId: string;
};

/**
 * Shared Claude Code model configuration for CPA Gateway (both global and project),
 * aligned with direct provider editing (`ClaudeRoleModels`):
 * - Unified ("all roles use the same model") vs per-role mode toggle
 * - Display names, searchable CPA `/v1/models` dropdown, and 1M context markers
 */
export function CpaClaudeRoleModels({
  idPrefix,
  primaryModel,
  envModels,
  channelPrefix,
  fetchedModels,
  isLoadingModels,
  syncVersion = 0,
  onUpdate,
}: CpaClaudeRoleModelsProps) {
  const { t } = useTranslation();

  const roleRows: RoleRow[] = [
    ...CLAUDE_MODEL_ROLE_FIELDS.map((field) => ({
      role: field.role,
      label: t(field.labelKey, {
        defaultValue: field.role.charAt(0).toUpperCase() + field.role.slice(1),
      }),
      model: envModels[field.modelField] ?? "",
      displayName: envModels[field.displayNameField] ?? "",
      modelField: field.modelField,
      displayNameField: field.displayNameField,
      inputId: `${idPrefix}-${field.modelField}`,
    })),
    {
      role: "subagent",
      label: t("providerForm.modelRoleSubagent", {
        defaultValue: "Subagent",
      }),
      model: envModels[CLAUDE_SUBAGENT_MODEL_FIELD] ?? "",
      modelField: CLAUDE_SUBAGENT_MODEL_FIELD,
      inputId: `${idPrefix}-${CLAUDE_SUBAGENT_MODEL_FIELD}`,
    },
  ];

  const allRolesMatchPrimary = roleRows.every(
    (row) => row.model === primaryModel,
  );
  const [preferUnified, setPreferUnified] = useState(() =>
    isClaudeUnifiedModelConfig(primaryModel, envModels),
  );
  const [confirming, setConfirming] = useState(false);

  useEffect(() => {
    setPreferUnified(isClaudeUnifiedModelConfig(primaryModel, envModels));
    setConfirming(false);
    // Only re-sync when external loaded state explicitly signals a reload.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [syncVersion]);

  const unified = preferUnified && allRolesMatchPrimary;

  const chosen =
    primaryModel ||
    [
      envModels.ANTHROPIC_DEFAULT_SONNET_MODEL ?? "",
      envModels.ANTHROPIC_DEFAULT_OPUS_MODEL ?? "",
      envModels.ANTHROPIC_DEFAULT_FABLE_MODEL ?? "",
      envModels.ANTHROPIC_DEFAULT_HAIKU_MODEL ?? "",
      envModels.CLAUDE_CODE_SUBAGENT_MODEL ?? "",
    ].find((m) => m.trim()) ||
    "";

  const affected = roleRows.filter((row) => row.model && row.model !== chosen);

  const updateAll = (nextValue: string) => {
    onUpdate(buildUnifiedClaudeUpdate(nextValue, envModels));
  };

  const makeUnified = () => {
    updateAll(chosen);
    setConfirming(false);
    setPreferUnified(true);
  };

  const useNativeDisplayNames = hasNativeClaudeDisplayNames(envModels);

  const handleNativeDisplayNamesChange = (enabled: boolean) => {
    const nextEnv: Record<string, string> = { ...envModels };
    for (const field of CLAUDE_MODEL_ROLE_FIELDS) {
      nextEnv[field.displayNameField] = enabled
        ? field.nativeDisplayName
        : stripClaudeOneMMarker(envModels[field.modelField] ?? "").trim();
    }
    onUpdate({ model: primaryModel, envModels: nextEnv });
  };

  const handleRoleModelChange = (row: RoleRow, nextValue: string) => {
    const oldModelBase = stripClaudeOneMMarker(row.model).trim();
    const nextModelBase = stripClaudeOneMMarker(nextValue).trim();
    const displayName = row.displayName?.trim() ?? "";
    const shouldSyncDisplayName =
      !useNativeDisplayNames &&
      (!displayName || displayName === oldModelBase);
    const nextEnv: Record<string, string> = {
      ...envModels,
      [row.modelField]: nextValue,
    };
    if (row.displayNameField && shouldSyncDisplayName) {
      nextEnv[row.displayNameField] = nextModelBase;
    }
    onUpdate({ model: primaryModel, envModels: nextEnv });
  };

  const handlePrimaryChange = (nextValue: string) => {
    if (unified) {
      updateAll(nextValue);
    } else {
      onUpdate({ model: nextValue, envModels });
    }
  };

  const primaryBase = stripClaudeOneMMarker(primaryModel);
  const primaryUsesOneM = hasClaudeOneMMarker(primaryModel);

  const filledValues = [
    primaryModel,
    ...roleRows.map((row) => row.model),
  ].filter((value) => stripClaudeOneMMarker(value).trim().length > 0);
  const hasAnyFilled = filledValues.length > 0;
  const allOneM =
    hasAnyFilled && filledValues.every((value) => hasClaudeOneMMarker(value));

  const handleToggleAllOneM = (enable: boolean) => {
    const nextModel = stripClaudeOneMMarker(primaryModel).trim()
      ? setClaudeOneMMarker(primaryModel, enable)
      : primaryModel;
    const nextEnv: Record<string, string> = { ...envModels };
    for (const row of roleRows) {
      if (stripClaudeOneMMarker(row.model).trim()) {
        nextEnv[row.modelField] = setClaudeOneMMarker(row.model, enable);
      }
    }
    onUpdate({ model: nextModel, envModels: nextEnv });
  };

  const modelPlaceholder = channelPrefix
    ? `${channelPrefix}/claude-sonnet-4-6`
    : t("cpaGateway.defaultModelPlaceholder", {
        model: "claude-sonnet-4-6",
        defaultValue: "例如 claude-sonnet-4-6 或 prefix/model",
      });

  return (
    <div className="space-y-4">
      {/* Unified vs Per-role toggle (aligned with ClaudeRoleModels) */}
      <div className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="inline-flex flex-wrap gap-1 rounded-control bg-subtle p-1">
            <Button
              type="button"
              size="sm"
              variant={unified ? "outline" : "ghost"}
              aria-pressed={unified}
              onClick={() => {
                if (!unified) {
                  if (affected.length > 0) {
                    setConfirming(true);
                  } else {
                    makeUnified();
                  }
                }
              }}
            >
              {t("guidedModels.unified", {
                defaultValue: "所有角色使用同一个模型",
              })}
            </Button>
            <Button
              type="button"
              size="sm"
              variant={!unified ? "outline" : "ghost"}
              aria-pressed={!unified}
              onClick={() => {
                setConfirming(false);
                setPreferUnified(false);
              }}
            >
              {t("guidedModels.separate", {
                defaultValue: "按角色分别设置",
              })}
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <div className="flex items-center gap-1">
              <label className="flex cursor-pointer items-center gap-2 text-xs text-fg-2">
                <Checkbox
                  checked={useNativeDisplayNames}
                  onCheckedChange={(checked) =>
                    handleNativeDisplayNamesChange(checked === true)
                  }
                />
                <span>
                  {t("providerForm.useNativeDisplayNames", {
                    defaultValue: "显示名称固定为 Agent 原生模型名",
                  })}
                </span>
              </label>
              <HelpTip
                title={t("providerForm.useNativeDisplayNames", {
                  defaultValue: "显示名称固定为 Agent 原生模型名",
                })}
              >
                {t("providerForm.useNativeDisplayNamesHint", {
                  defaultValue:
                    "勾选后，各角色显示名称固定为 Claude Fable / Claude Opus / Claude Sonnet / Claude Haiku，与实际请求模型无关。",
                })}
              </HelpTip>
            </div>
            {!unified && (
              <Button
                type="button"
                size="compact"
                variant={allOneM ? "secondary" : "neutral"}
                disabled={!hasAnyFilled}
                onClick={() => handleToggleAllOneM(!allOneM)}
              >
                {allOneM
                  ? t("cpaGateway.disableAllOneM", {
                      defaultValue: "全部关闭 1M",
                    })
                  : t("cpaGateway.enableAllOneM", {
                      defaultValue: "一键开启 1M",
                    })}
              </Button>
            )}
          </div>
        </div>
        {unified && (
          <p className="m-0 text-xs text-fg-2">
            {t("guidedModels.sharedHint", {
              defaultValue: "主模型、各角色和子代理将使用同一模型。",
            })}
          </p>
        )}
        {confirming && !unified && (
          <div
            className="space-y-2 rounded-control border border-border bg-subtle p-3 text-sm"
            role="alert"
          >
            <p className="m-0 break-words">
              {t("guidedModels.replace", {
                model: chosen,
                roles: affected.map((row) => row.label).join(", "),
              })}
            </p>
            <div className="flex gap-2">
              <Button type="button" size="sm" onClick={makeUnified}>
                {t("guidedModels.confirm")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => setConfirming(false)}
              >
                {t("common.cancel")}
              </Button>
            </div>
          </div>
        )}
      </div>

      {/* Per-role mapping table (shown when separate mode is active) */}
      {!unified && (
        <div className="space-y-3">
          <div className="hidden grid-cols-[120px_1fr_minmax(0,1fr)_104px] gap-2 px-1 text-xs font-medium text-fg-2 md:grid">
            <span>
              {t("providerForm.modelRoleLabel", {
                defaultValue: "模型角色",
              })}
            </span>
            <span>
              {t("providerForm.modelDisplayNameLabel", {
                defaultValue: "显示名称",
              })}
            </span>
            <span>
              {t("providerForm.requestModelLabel", {
                defaultValue: "实际请求模型",
              })}
            </span>
            <span>
              {t("providerForm.modelOneMHeader", {
                defaultValue: "声明支持 1M",
              })}
            </span>
          </div>

          {roleRows.map((row) => {
            const modelBase = stripClaudeOneMMarker(row.model);
            const usesOneM = hasClaudeOneMMarker(row.model);
            return (
              <div
                key={row.role}
                className="grid grid-cols-1 gap-2 md:grid-cols-[120px_1fr_minmax(0,1fr)_104px]"
              >
                <label
                  htmlFor={row.inputId}
                  className="flex h-9 items-center rounded-md border border-input bg-subtle px-3 text-sm font-medium text-fg-2"
                >
                  {row.label}
                </label>
                {row.displayNameField ? (
                  <Input
                    aria-label={`${row.label} ${t("providerForm.modelDisplayNameLabel", { defaultValue: "显示名称" })}`}
                    value={row.displayName ?? ""}
                    disabled={useNativeDisplayNames}
                    onChange={(event) =>
                      onUpdate({
                        model: primaryModel,
                        envModels: {
                          ...envModels,
                          [row.displayNameField!]: event.target.value,
                        },
                      })
                    }
                    placeholder={
                      modelBase ||
                      t("providerForm.modelDisplayNamePlaceholder", {
                        defaultValue: "例如 DeepSeek V4 Pro",
                      })
                    }
                    autoComplete="off"
                  />
                ) : (
                  <div className="flex h-9 items-center rounded-md border border-input bg-subtle px-3 text-sm text-fg-2">
                    {t("providerForm.modelNoDisplayName", {
                      defaultValue: "不显示在 /model 菜单",
                    })}
                  </div>
                )}
                <ModelInputWithFetch
                  id={row.inputId}
                  value={modelBase}
                  onChange={(value) =>
                    handleRoleModelChange(
                      row,
                      applyClaudeModelInput(value, row.model),
                    )
                  }
                  placeholder={
                    channelPrefix ? `${channelPrefix}/...` : modelPlaceholder
                  }
                  fetchedModels={fetchedModels}
                  isLoading={isLoadingModels}
                />
                <label
                  className={cn(
                    "flex h-9 cursor-pointer items-center gap-2 text-sm text-fg-2",
                    !modelBase.trim() && "cursor-not-allowed opacity-50",
                  )}
                  title={
                    modelBase.trim()
                      ? t("providerForm.modelOneMHeader", {
                          defaultValue: "声明支持 1M",
                        })
                      : t("cpaGateway.oneMNeedsModel", {
                          defaultValue: "请先选择或输入模型",
                        })
                  }
                >
                  <Checkbox
                    aria-label={`${row.label} ${t("providerForm.modelOneMLabel", { defaultValue: "1M" })}`}
                    checked={usesOneM}
                    disabled={!modelBase.trim()}
                    onCheckedChange={(checked) => {
                      const base = stripClaudeOneMMarker(row.model).trim();
                      if (!base) return;
                      handleRoleModelChange(
                        row,
                        setClaudeOneMMarker(base, checked === true),
                      );
                    }}
                  />
                  {t("providerForm.modelOneMLabel", {
                    defaultValue: "1M",
                  })}
                </label>
              </div>
            );
          })}
        </div>
      )}

      {/* Primary / fallback model input */}
      <div className={cn("space-y-2", !unified && "border-t border-border pt-4")}>
        <div className="flex items-center gap-0.5">
          <label
            htmlFor={`${idPrefix}-model`}
            className="text-caption font-medium text-fg-1"
          >
            {unified
              ? t("cpaGateway.defaultModelLabel", {
                  defaultValue: "默认模型（留空跟随客户端默认）",
                })
              : t("providerForm.fallbackModelLabel", {
                  defaultValue: "默认兜底模型",
                })}
          </label>
          <HelpTip
            title={
              unified
                ? t("cpaGateway.defaultModelLabel", {
                    defaultValue: "默认模型（留空跟随客户端默认）",
                  })
                : t("providerForm.fallbackModelLabel", {
                    defaultValue: "默认兜底模型",
                  })
            }
          >
            {t("providerForm.fallbackModelHelp", {
              defaultValue:
                "没落到 Sonnet、Opus、Fable、Haiku 任一档的请求，改用这个模型发给上游。",
            })}
          </HelpTip>
        </div>
        <div className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_minmax(0,104px)]">
          <ModelInputWithFetch
            id={`${idPrefix}-model`}
            value={primaryBase}
            onChange={(value) =>
              handlePrimaryChange(applyClaudeModelInput(value, primaryModel))
            }
            placeholder={modelPlaceholder}
            fetchedModels={fetchedModels}
            isLoading={isLoadingModels}
          />
          <label
            className={cn(
              "flex h-9 cursor-pointer items-center gap-2 text-sm text-fg-2",
              !primaryBase.trim() && "cursor-not-allowed opacity-50",
            )}
            title={
              primaryBase.trim()
                ? t("providerForm.modelOneMHeader", {
                    defaultValue: "声明支持 1M",
                  })
                : t("cpaGateway.oneMNeedsModel", {
                    defaultValue: "请先选择或输入模型",
                  })
            }
          >
            <Checkbox
              aria-label={`ANTHROPIC_MODEL ${t("providerForm.modelOneMLabel", { defaultValue: "1M" })}`}
              checked={primaryUsesOneM}
              disabled={!primaryBase.trim()}
              onCheckedChange={(checked) => {
                const base = stripClaudeOneMMarker(primaryModel).trim();
                if (!base) return;
                handlePrimaryChange(setClaudeOneMMarker(base, checked === true));
              }}
            />
            {t("providerForm.modelOneMLabel", {
              defaultValue: "1M",
            })}
          </label>
        </div>
      </div>
    </div>
  );
}
