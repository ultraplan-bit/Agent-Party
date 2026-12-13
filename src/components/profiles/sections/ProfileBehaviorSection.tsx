import type { Dispatch, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
import type { ProfileConfig, ProfileScope } from "@/lib/api/profiles";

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
      <details
        open={Boolean(
          config.nativeConfig?.trim() && config.nativeConfig.trim() !== "{}",
        )}
      >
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
