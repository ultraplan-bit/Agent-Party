import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Loader2, Pencil, Plus, RefreshCw } from "lucide-react";
import type {
  AgentPromptTakeoverConfig,
  AgentPromptTakeoverStatus,
  AppId,
  Prompt,
  PromptTakeoverMode,
} from "@/lib/api";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "@/components/settings/SettingsLayout";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";

interface PromptTakeoverPanelProps {
  app: AppId;
  prompts: Record<string, Prompt>;
  status?: AgentPromptTakeoverStatus;
  isLoading: boolean;
  isError: boolean;
  isSaving: boolean;
  onRetry: () => void;
  onUpdate: (config: AgentPromptTakeoverConfig) => Promise<unknown>;
  onReapply: () => Promise<unknown>;
  onCreatePrompt: () => void;
  onEditPrompt: (prompt: Prompt) => void;
}

const MODE_OPTIONS: PromptTakeoverMode[] = ["replace", "strict", "append"];

export function PromptTakeoverPanel({
  app,
  prompts,
  status,
  isLoading,
  isError,
  isSaving,
  onRetry,
  onUpdate,
  onReapply,
  onCreatePrompt,
  onEditPrompt,
}: PromptTakeoverPanelProps) {
  const { t } = useTranslation();
  const promptList = useMemo(
    () =>
      Object.values(prompts).sort((a, b) =>
        (b.updatedAt ?? 0) - (a.updatedAt ?? 0),
      ),
    [prompts],
  );

  if (isLoading && !status) {
    return (
      <div className="flex items-center justify-center py-12 text-fg-3">
        <Loader2 className="h-5 w-5 animate-spin" />
      </div>
    );
  }

  if (isError && !status) {
    return (
      <div role="alert" className="py-10 text-center text-body text-fg-2">
        <p>{t("prompts.takeover.loadFailed")}</p>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          className="mt-3"
          onClick={onRetry}
        >
          {t("common.retry")}
        </Button>
      </div>
    );
  }

  if (!status || !status.supported) {
    return null;
  }

  const { config, capabilities, installed, needsReapply, warning } = status;
  const appName = APP_DISPLAY_NAME[app];
  const selectedPrompt = config.promptId
    ? prompts[config.promptId]
    : undefined;
  const fallbackPromptId = promptList[0]?.id ?? null;

  const commit = (patch: Partial<AgentPromptTakeoverConfig>) => {
    void onUpdate({
      ...config,
      ...patch,
    });
  };

  const handleToggleEnabled = (nextEnabled: boolean) => {
    if (nextEnabled) {
      const targetPromptId =
        config.promptId && prompts[config.promptId]
          ? config.promptId
          : fallbackPromptId;
      if (!targetPromptId) {
        onCreatePrompt();
        return;
      }
      commit({ enabled: true, promptId: targetPromptId });
    } else {
      commit({ enabled: false });
    }
  };

  const hasSecondGroup =
    config.enabled &&
    (capabilities.slashCommand ||
      capabilities.dshNoiseFilter ||
      capabilities.dshAutoApprove ||
      capabilities.cliShim);

  const secondGroupTitle = capabilities.dshNoiseFilter
    ? t("prompts.takeover.groups.dshRuntime")
    : capabilities.cliShim
      ? t("prompts.takeover.groups.cliAccess")
      : t("prompts.takeover.groups.sessionControl");

  const statusBadge = config.enabled ? (
    needsReapply ? (
      <span className="inline-flex items-center rounded-full bg-warning-soft px-2 py-0.5 text-caption font-medium text-warning-text">
        {t("prompts.takeover.badgeNeedsReapply")}
      </span>
    ) : installed ? (
      <span className="inline-flex items-center rounded-full bg-success-soft px-2 py-0.5 text-caption font-medium text-success-text">
        {capabilities.hotReload
          ? t("prompts.takeover.badgeHotActive")
          : t("prompts.takeover.badgeActive")}
      </span>
    ) : (
      <span className="inline-flex items-center rounded-full bg-subtle px-2 py-0.5 text-caption text-fg-2">
        {t("prompts.takeover.badgePending")}
      </span>
    )
  ) : null;

  return (
    <div className="flex flex-col gap-5 pb-6">
      <SettingsBlock
        title={t("prompts.takeover.groups.systemPrompt")}
        actions={statusBadge}
      >
        <SettingsCard>
          <SettingsSwitchRow
            label={t("prompts.takeover.enableLabel")}
            description={t("prompts.takeover.enableDesc", { app: appName })}
            checked={config.enabled}
            disabled={isSaving}
            onCheckedChange={handleToggleEnabled}
          />

          {config.enabled && (
            <>
              <SettingsRow
                label={t("prompts.takeover.promptLabel")}
                description={t("prompts.takeover.promptDesc")}
                control={
                  promptList.length === 0 ? (
                    <Button
                      type="button"
                      variant="neutral"
                      size="compact"
                      disabled={isSaving}
                      onClick={onCreatePrompt}
                    >
                      <Plus className="h-3.5 w-3.5" />
                      {t("prompts.add")}
                    </Button>
                  ) : (
                    <div className="flex items-center gap-2">
                      <Select
                        value={
                          selectedPrompt ? selectedPrompt.id : undefined
                        }
                        disabled={isSaving}
                        onValueChange={(nextId) =>
                          commit({ promptId: nextId })
                        }
                      >
                        <SelectTrigger
                          aria-label={t("prompts.takeover.promptLabel")}
                          className="h-8 w-[220px]"
                        >
                          <SelectValue
                            placeholder={t(
                              "prompts.takeover.selectPromptPlaceholder",
                            )}
                          />
                        </SelectTrigger>
                        <SelectContent>
                          {promptList.map((item) => (
                            <SelectItem key={item.id} value={item.id}>
                              {item.name}
                            </SelectItem>
                          ))}
                        </SelectContent>
                      </Select>
                      {selectedPrompt && (
                        <Button
                          type="button"
                          variant="quiet"
                          size="compact"
                          disabled={isSaving}
                          onClick={() => onEditPrompt(selectedPrompt)}
                        >
                          <Pencil className="h-3.5 w-3.5" />
                          {t("common.edit")}
                        </Button>
                      )}
                    </div>
                  )
                }
              />

              <SettingsRow
                label={t("prompts.takeover.modeLabel")}
                description={t(`prompts.takeover.modeDesc.${config.mode}`)}
                control={
                  <SegmentedControl<PromptTakeoverMode>
                    size="sm"
                    aria-label={t("prompts.takeover.modeLabel")}
                    value={config.mode}
                    onValueChange={(nextMode) => {
                      if (!isSaving && nextMode !== config.mode) {
                        commit({ mode: nextMode });
                      }
                    }}
                    items={MODE_OPTIONS.map((mode) => ({
                      value: mode,
                      label: t(`prompts.takeover.modes.${mode}`),
                      disabled: isSaving,
                    }))}
                  />
                }
              />

              {(warning || needsReapply) && (
                <div className="flex flex-wrap items-center gap-2.5 bg-warning-soft/50 px-4 py-2.5 text-caption text-warning-text">
                  <AlertTriangle
                    aria-hidden="true"
                    className="h-4 w-4 shrink-0"
                  />
                  <span className="min-w-0 flex-1">
                    {warning || t("prompts.takeover.reapplyHint")}
                  </span>
                  {needsReapply && (
                    <Button
                      type="button"
                      variant="neutral"
                      size="compact"
                      disabled={isSaving}
                      onClick={() => void onReapply()}
                    >
                      <RefreshCw
                        className={cn(
                          "h-3.5 w-3.5",
                          isSaving && "animate-spin",
                        )}
                      />
                      {t("prompts.takeover.reapply")}
                    </Button>
                  )}
                </div>
              )}
            </>
          )}
        </SettingsCard>
      </SettingsBlock>

      {hasSecondGroup && (
        <SettingsBlock title={secondGroupTitle}>
          <SettingsCard>
            {capabilities.slashCommand && (
              <SettingsSwitchRow
                label={t("prompts.takeover.slashLabel")}
                description={t("prompts.takeover.slashDesc")}
                checked={config.slashEnabled}
                disabled={isSaving}
                onCheckedChange={(checked) =>
                  commit({ slashEnabled: checked })
                }
              />
            )}

            {capabilities.dshNoiseFilter && (
              <SettingsSwitchRow
                label={t("prompts.takeover.dshNoiseLabel")}
                description={t("prompts.takeover.dshNoiseDesc")}
                checked={config.dshStripNoise}
                disabled={isSaving}
                onCheckedChange={(checked) =>
                  commit({ dshStripNoise: checked })
                }
              />
            )}

            {capabilities.dshAutoApprove && (
              <SettingsRow
                label={
                  <span className="inline-flex items-center gap-1.5">
                    {t("prompts.takeover.dshAutoApproveLabel")}
                    <span className="rounded bg-danger-soft px-1.5 py-0.5 text-[11px] font-medium text-danger-text">
                      {t("prompts.takeover.highRiskTag")}
                    </span>
                  </span>
                }
                description={t("prompts.takeover.dshAutoApproveDesc")}
                control={
                  <Switch
                    checked={config.dshAutoApprove}
                    disabled={isSaving}
                    aria-label={t("prompts.takeover.dshAutoApproveLabel")}
                    onCheckedChange={(checked) =>
                      commit({ dshAutoApprove: checked })
                    }
                  />
                }
              />
            )}

            {capabilities.cliShim && (
              <SettingsSwitchRow
                label={t("prompts.takeover.shimLabel")}
                description={t("prompts.takeover.shimDesc", { app: appName })}
                checked={config.shimEnabled}
                disabled={isSaving}
                onCheckedChange={(checked) =>
                  commit({ shimEnabled: checked })
                }
              />
            )}
          </SettingsCard>
        </SettingsBlock>
      )}
    </div>
  );
}
