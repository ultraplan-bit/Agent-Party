import { useTranslation } from "react-i18next";
import { Switch } from "@/components/ui/switch";
import { BillingMultiplierField } from "../BillingMultiplierField";
import type { CodexFieldValues } from "./codexFieldValues";
import { labelWithHelp } from "./CodexFieldLabel";

export function CodexBillingField({
  isCopilotPreset,
  billingMultiplier,
  onBillingMultiplierChange,
}: Pick<
  CodexFieldValues,
  "isCopilotPreset" | "billingMultiplier" | "onBillingMultiplierChange"
>) {
  if (isCopilotPreset || !onBillingMultiplierChange) return null;
  return (
    <BillingMultiplierField
      id="codex-billing-multiplier"
      value={billingMultiplier}
      onChange={onBillingMultiplierChange}
    />
  );
}

export function CodexOfficialSpeedTiers({
  isCopilotPreset,
  officialSpeedTiers,
  onOfficialSpeedTiersChange,
}: Pick<
  CodexFieldValues,
  "isCopilotPreset" | "officialSpeedTiers" | "onOfficialSpeedTiersChange"
>) {
  const { t } = useTranslation();
  return (
    onOfficialSpeedTiersChange &&
    !isCopilotPreset && (
      <div className="flex items-center justify-between gap-4">
        {labelWithHelp(
          t("codexConfig.officialSpeedTiersLabel", {
            defaultValue: "保留官方 Fast 档",
          }),
          t("codexConfig.officialSpeedTiersHint", {
            defaultValue:
              "让模型列表里的 GPT 模型保留官方的 Fast 速度档，Codex 选了 Fast 后请求会带 service_tier=priority。只有转发官方 ChatGPT 账号的中转（如 CPA）才认，会更快消耗额度；其他上游可能报错或按更高价计费。打开后，之前在官方卡下选过的 Fast 会立刻在这家生效。改完需要重启 Codex。",
          }),
          "codexOfficialSpeedTiers",
        )}
        <Switch
          id="codexOfficialSpeedTiers"
          checked={officialSpeedTiers}
          onCheckedChange={onOfficialSpeedTiersChange}
          aria-label={t("codexConfig.officialSpeedTiersLabel", {
            defaultValue: "保留官方 Fast 档",
          })}
        />
      </div>
    )
  );
}
