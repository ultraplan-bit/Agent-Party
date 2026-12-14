import { useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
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
  return (
    <div
      hidden={hidden}
      className="mt-5 space-y-4 rounded-panel border border-border bg-surface p-4"
    >
      <p className="text-sm leading-relaxed text-fg-2">
        {t("profiles.editor.behaviorScopeHint")}
      </p>
      {fields.length > 0 && (
        <div className="grid gap-4 sm:grid-cols-2">
          {fields.map((field) => (
            <div key={field.key} className="min-w-0 space-y-2">
              <label className="block space-y-2 text-sm font-medium">
                <span>{t(field.label)}</span>
                <select
                  className="h-9 w-full rounded-control border border-border bg-surface px-2 font-normal disabled:text-fg-2"
                  disabled={!field.editable}
                  value={field.value ?? "advanced"}
                  onChange={(event) => {
                    const value = event.target.value;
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
                  {field.value === null && (
                    <option value="advanced">
                      {t("guidedPermissions.advanced")}
                    </option>
                  )}
                  {field.options.map((option) => (
                    <option key={option.value} value={option.value}>
                      {t(option.label)}
                    </option>
                  ))}
                </select>
              </label>
              <p className="text-xs leading-relaxed text-fg-2">
                {t(
                  field.editable
                    ? field.selectedLabel + "Hint"
                    : "guidedPermissions.advancedHint",
                )}
              </p>
            </div>
          ))}
        </div>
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
