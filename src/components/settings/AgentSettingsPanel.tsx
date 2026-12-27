import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2 } from "lucide-react";
import { settingsApi, type AppId } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { useSettings, type SettingsFormState } from "@/hooks/useSettings";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { adaptPathPlaceholder } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { DirectoryInput } from "@/components/settings/DirectorySettings";
import {
  DIRECTORY_APP,
  DIRECTORY_APPS,
  type DirectoryAppId,
  sanitizeDir,
} from "@/config/directoryApps";
import { CodexAuthSettings } from "@/components/settings/CodexAuthSettings";
import { ClaudeSettingsControls } from "@/components/providers/forms/ClaudeSettingsControls";
import JsonEditor from "@/components/JsonEditor";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "@/components/settings/SettingsLayout";

interface AgentSettingsPanelProps {
  app: AppId;
}

/**
 * 单个 Agent 工作台内的「设置」页签：承载该 Agent 专属开关与配置目录。
 */
export function AgentSettingsPanel({ app }: AgentSettingsPanelProps) {
  const { t } = useTranslation();
  const {
    settings,
    isLoading,
    isSaving,
    resolvedDirs,
    updateSettings,
    updateDirectory,
    browseDirectory,
    resetDirectory,
    saveSettings,
    autoSaveSettings,
    directorySyncError,
    retryDirectorySync,
  } = useSettings();
  const { data: savedSettings } = useSettingsQuery();

  const handleAutoSave = useCallback(
    async (updates: Partial<SettingsFormState>): Promise<boolean> => {
      if (!settings) return false;
      const previousValues = Object.fromEntries(
        Object.keys(updates).map((key) => [
          key,
          settings[key as keyof SettingsFormState],
        ]),
      ) as Partial<SettingsFormState>;
      updateSettings(updates);
      try {
        await autoSaveSettings(updates);
        return true;
      } catch (error) {
        console.error(
          "[AgentSettingsPanel] Failed to autosave settings",
          error,
        );
        updateSettings(previousValues);
        toast.error(
          t("settings.saveFailedGeneric", {
            defaultValue: "保存失败，请重试",
          }),
        );
        return false;
      }
    },
    [autoSaveSettings, settings, t, updateSettings],
  );

  const directoryEntry = DIRECTORY_APPS.find((entry) => entry.app === app);
  const directoryApp: DirectoryAppId | undefined = directoryEntry?.app;
  const directoryDirty =
    Boolean(directoryEntry && settings) &&
    sanitizeDir(settings![directoryEntry!.field]) !==
      sanitizeDir(savedSettings?.[directoryEntry!.field]);

  const handleSaveDirectory = useCallback(async () => {
    try {
      await saveSettings(undefined, { silent: false });
    } catch (error) {
      console.error("[AgentSettingsPanel] Failed to save directory", error);
    }
  }, [saveSettings]);

  if (isLoading && !settings) {
    return (
      <div className="flex h-full items-center justify-center py-12">
        <Loader2 className="h-6 w-6 animate-spin text-fg-3" />
      </div>
    );
  }

  if (!settings) return null;

  const blockTitle = (
    <span className="flex items-center gap-2">
      <AppGlyph app={app} size={16} badgeClassName="bg-app" />
      {APP_DISPLAY_NAME[app]}
    </span>
  );

  return (
    <div
      className={cn(
        WORKSPACE_CONTAINER_CLASS,
        "flex flex-col gap-6 pb-10 pt-4",
      )}
    >
      {directorySyncError && (
        <div
          role="alert"
          className="space-y-2 rounded-panel border border-border p-4 text-body"
        >
          <p>{t("settings.directorySyncFailed")}</p>
          <p className="whitespace-pre-wrap break-all text-sm text-fg-2">
            {directorySyncError}
          </p>
          <Button
            variant="neutral"
            size="compact"
            onClick={() => void retryDirectorySync()}
          >
            {t("common.retry")}
          </Button>
        </div>
      )}

      <SettingsBlock
        id={`agent-settings-${app}`}
        className="rounded-panel"
        title={blockTitle}
        actions={
          directoryDirty ? (
            <Button
              variant="solid"
              size="compact"
              disabled={isSaving}
              onClick={() => void handleSaveDirectory()}
            >
              {isSaving && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
              {t("settings.appConfig.saveDirectories")}
            </Button>
          ) : null
        }
      >
        <SettingsCard>
          {app === "claude" && (
            <>
              <SettingsSwitchRow
                label={t("settings.enableClaudePluginIntegration")}
                help={{
                  title: t("settings.enableClaudePluginIntegration"),
                  body: t("settings.enableClaudePluginIntegrationDescription"),
                }}
                checked={!!settings.enableClaudePluginIntegration}
                onCheckedChange={(value) =>
                  void handleAutoSave({ enableClaudePluginIntegration: value })
                }
              />
              <SettingsSwitchRow
                label={t("settings.skipClaudeOnboarding")}
                help={{
                  title: t("settings.skipClaudeOnboarding"),
                  body: t("settings.skipClaudeOnboardingDescription"),
                }}
                checked={!!settings.skipClaudeOnboarding}
                onCheckedChange={(value) =>
                  void handleAutoSave({ skipClaudeOnboarding: value })
                }
              />
              <ClaudeGlobalPrefSwitches
                claudeConfigDir={savedSettings?.claudeConfigDir}
              />
            </>
          )}
          {app === "codex" && (
            <CodexAuthSettings
              settings={settings}
              onChange={handleAutoSave}
              codexConfigDir={savedSettings?.codexConfigDir}
            />
          )}
          {directoryApp ? (
            <SettingsRow
              label={t("settings.appConfig.configDir")}
              help={{
                title: t("settings.appConfig.configDir"),
                body: t("settings.configDirectoryDescription"),
              }}
            >
              <DirectoryInput
                label=""
                ariaLabel={`${APP_DISPLAY_NAME[directoryApp]} ${t("settings.appConfig.configDir")}`}
                value={settings[DIRECTORY_APP[directoryApp].field]}
                resolvedValue={resolvedDirs[directoryApp]}
                placeholder={adaptPathPlaceholder(
                  t(DIRECTORY_APP[directoryApp].placeholderKey),
                  DIRECTORY_APP[directoryApp].defaultFolder,
                )}
                onChange={(value) => updateDirectory(directoryApp, value)}
                onBrowse={() => browseDirectory(directoryApp)}
                onReset={() => resetDirectory(directoryApp)}
              />
            </SettingsRow>
          ) : (
            <p className="px-4 py-5 text-body text-fg-2">
              {t("settings.appConfig.empty")}
            </p>
          )}
        </SettingsCard>
      </SettingsBlock>
    </div>
  );
}

function ClaudeGlobalPrefSwitches({
  claudeConfigDir,
}: {
  claudeConfigDir?: string;
}) {
  const { t } = useTranslation();
  const [prefs, setPrefs] = useState<Record<string, unknown>>({});
  const [advancedText, setAdvancedText] = useState("{}");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void settingsApi
      .getClaudeGlobalPrefs()
      .then((loaded) => {
        if (!cancelled) {
          setPrefs(loaded);
          setAdvancedText(JSON.stringify(loaded, null, 2));
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPrefs({});
        }
      });
    return () => {
      cancelled = true;
    };
  }, [claudeConfigDir]);

  const updatePrefs = async (next: Record<string, unknown>) => {
    setSaving(true);
    try {
      const saved = await settingsApi.setClaudeGlobalPrefs(next);
      setPrefs(saved);
      setAdvancedText(JSON.stringify(saved, null, 2));
    } catch (error) {
      console.error("Failed to update Claude global preference:", error);
      toast.error(t("common.error"));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-3 border-t border-border px-4 py-4">
      <div className="flex items-center gap-1.5 text-sm font-medium">
        <span>
          {t("claudeSettings.globalTitle", { defaultValue: "全局默认" })}
        </span>
        <HelpTip
          title={t("claudeSettings.globalTitle", { defaultValue: "全局默认" })}
        >
          {t("claudeSettings.globalHint", {
            defaultValue:
              "应用到 Claude Code 用户级 settings.json。当前供应商可单独覆盖这些默认值。",
          })}
        </HelpTip>
      </div>
      <p className="text-xs leading-relaxed text-fg-2">
        {t("claudeSettings.globalHint", {
          defaultValue:
            "应用到 Claude Code 用户级 settings.json。当前供应商可单独覆盖这些默认值。",
        })}
      </p>
      <ClaudeSettingsControls
        scope="global"
        value={prefs}
        disabled={saving}
        onChange={(next) => void updatePrefs(next)}
      />
      <details>
        <summary className="cursor-pointer py-2 text-sm font-medium">
          <span className="inline-flex items-center gap-1.5">
            {t("claudeSettings.advanced", {
              defaultValue: "高级 Claude Code 设置",
            })}
            <HelpTip
              title={t("claudeSettings.advanced", {
                defaultValue: "高级 Claude Code 设置",
              })}
            >
              {t("claudeSettings.globalHint", {
                defaultValue:
                  "应用到 Claude Code 用户级 settings.json。当前供应商可单独覆盖这些默认值。",
              })}
            </HelpTip>
          </span>
        </summary>
        <div className="pt-2">
          <JsonEditor
            value={advancedText}
            onChange={(nextText) => {
              setAdvancedText(nextText);
              try {
                JSON.parse(nextText);
              } catch {
                // Keep incomplete JSON in the editor until it becomes valid.
              }
            }}
            ariaLabel={t("claudeSettings.advanced", {
              defaultValue: "高级 Claude Code 设置",
            })}
            rows={8}
            showValidation={true}
            language="json"
            darkMode={document.documentElement.classList.contains("dark")}
          />
          <div className="mt-2 flex justify-end">
            <Button
              variant="solid"
              size="compact"
              disabled={saving}
              onClick={() => {
                try {
                  const next = JSON.parse(advancedText) as unknown;
                  if (
                    next &&
                    typeof next === "object" &&
                    !Array.isArray(next)
                  ) {
                    void updatePrefs(next as Record<string, unknown>);
                  }
                } catch (error) {
                  console.error("Invalid Claude Code preferences JSON", error);
                  toast.error(t("common.error"));
                }
              }}
            >
              {t("common.save")}
            </Button>
          </div>
        </div>
      </details>
    </div>
  );
}
