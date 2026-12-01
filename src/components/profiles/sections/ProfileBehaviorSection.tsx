import type { Dispatch, SetStateAction } from "react";
import { CommonConfigEditor } from "@/components/providers/forms/CommonConfigEditor";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
import type { ProfileConfig, ProfileScope } from "@/lib/api/profiles";

interface ProfileBehaviorSectionProps {
  hidden: boolean;
  scope: ProfileScope;
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
}

/** 「行为」页签：编辑 Agent 的原生配置（Codex TOML 或通用 JSON）。 */
export function ProfileBehaviorSection({
  hidden,
  scope,
  config,
  setConfig,
}: ProfileBehaviorSectionProps) {
  const update = (nativeConfig: string) =>
    setConfig((current) => ({ ...current, nativeConfig }));
  return (
    <div
      hidden={hidden}
      className="space-y-4 rounded-panel border border-border bg-surface p-4"
    >
      {scope === "codex" ? (
        <CodexConfigSection
          context="profile"
          value={config.nativeConfig ?? ""}
          onChange={update}
        />
      ) : (
        <CommonConfigEditor
          context="profile"
          showQuickToggles={scope === "claude"}
          value={config.nativeConfig ?? "{}"}
          onChange={update}
        />
      )}
    </div>
  );
}
