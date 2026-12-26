import { useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { ClaudeSettingsControls } from "@/components/providers/forms/ClaudeSettingsControls";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import type { ProfileConfig, ProfileScope } from "@/lib/api/profiles";
import { changePermission, readPermissionFields } from "../profilePermissions";

interface ProfileBehaviorSectionProps {
  hidden: boolean;
  scope: ProfileScope;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
}

/** 编辑当前方案的原生配置（Codex TOML 或通用 JSON）。 */
export function ProfileBehaviorSection({
  hidden,
  scope,
  config,
  setConfig,
}: ProfileBehaviorSectionProps) {
  const { t } = useTranslation();
  const [initiallyExpanded] = useState(() =>
    Boolean(config.nativeConfig?.trim() && config.nativeConfig.trim() !== "{}"),
  );
  const fields = readPermissionFields(scope, config.nativeConfig);
  const update = (nativeConfig: string) =>
    setConfig((current) => ({ ...current, nativeConfig }));
  let claudeSettings: Record<string, unknown> | null = null;
  if (scope === "claude") {
    try {
      const parsed = JSON.parse(config.nativeConfig || "{}") as unknown;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        claudeSettings = parsed as Record<string, unknown>;
      }
    } catch {
      claudeSettings = null;
    }
  }
  return (
    <div
      hidden={hidden}
      className={cn("mt-5 space-y-4 p-5", SURFACE_CARD_CLASS)}
    >
      <p className="text-body leading-relaxed text-fg-2">
        {t("profiles.editor.behaviorScopeHint")}
      </p>
      {scope === "claude" && (
        <p className="text-xs leading-relaxed text-fg-2">
          {t("claudeSettings.projectHint", {
            defaultValue:
              "Claude Code 项目设置写入当前项目的 .claude/settings.local.json，仅对该项目生效。项目值按 Claude Code 的设置优先级覆盖用户级默认。",
          })}
        </p>
      )}
      {fields.length > 0 && (
        <div className="grid gap-4 sm:grid-cols-2">
          {fields.map((field) => {
            const fieldId = `profile-behavior-${field.key}`;
            const currentVal =
              field.value === null
                ? "advanced"
                : field.value === ""
                  ? "__empty__"
                  : field.value;
            return (
              <div key={field.key} className="min-w-0 space-y-2">
                <div className="space-y-2 text-body font-medium">
                  <label htmlFor={fieldId} className="block">
                    {t(field.label)}
                  </label>
                  <Select
                    disabled={!field.editable}
                    value={currentVal}
                    onValueChange={(raw) => {
                      const value = raw === "__empty__" ? "" : raw;
                      setConfig((current) => ({
                        ...current,
                        nativeConfig: changePermission(
                          scope,
                          current.nativeConfig,
                          field.key,
                          value,
                        ),
                      }));
                    }}
                  >
                    <SelectTrigger
                      id={fieldId}
                      aria-label={t(field.label)}
                      className="font-normal disabled:text-fg-2"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {field.value === null && (
                        <SelectItem value="advanced">
                          {t("guidedPermissions.advanced")}
                        </SelectItem>
                      )}
                      {field.options.map((option) => (
                        <SelectItem
                          key={option.value || "__empty__"}
                          value={option.value || "__empty__"}
                        >
                          {t(option.label)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                <p className="text-caption leading-relaxed text-fg-2">
                  {t(
                    field.editable
                      ? field.selectedLabel + "Hint"
                      : "guidedPermissions.advancedHint",
                  )}
                </p>
              </div>
            );
          })}
        </div>
      )}
      {claudeSettings && (
        <ClaudeSettingsControls
          scope="project"
          value={claudeSettings}
          onChange={(next) => update(JSON.stringify(next, null, 2))}
        />
      )}
      <details open={initiallyExpanded}>
        <summary className="cursor-pointer py-2 text-sm font-medium">
          {t("profiles.editor.advancedNativeConfig")}
        </summary>
        <div className="pt-3">
          {scope === "codex" ? (
            <CodexConfigSection
              context="profile"
              value={config.nativeConfig ?? ""}
              onChange={update}
            />
          ) : (
            <CommonConfigEditor
              context="profile"
              value={config.nativeConfig ?? "{}"}
              onChange={update}
            />
          )}
        </div>
      </details>
    </div>
  );
}
