import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { FormLabel } from "@/components/ui/form";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { BillingMultiplierField } from "../BillingMultiplierField";
import type { ClaudeApiKeyField } from "@/types";
import type { ClaudeFieldValues } from "./claudeFieldValues";

export function ClaudeAuthField({
  apiKeyField,
  onApiKeyFieldChange,
}: Pick<ClaudeFieldValues, "apiKeyField" | "onApiKeyFieldChange">) {
  const { t } = useTranslation();
  const authFieldLabel = t("providerForm.authField", {
    defaultValue: "认证字段",
  });
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-0.5">
        <FormLabel>{authFieldLabel}</FormLabel>
        <HelpTip title={authFieldLabel}>
          {t("providerForm.authFieldHint", {
            defaultValue:
              "直连时写进 settings.json 的变量名：ANTHROPIC_AUTH_TOKEN（Bearer）或 ANTHROPIC_API_KEY（x-api-key）。",
          })}
        </HelpTip>
      </div>
      <Select
        value={apiKeyField}
        onValueChange={(v) => onApiKeyFieldChange(v as ClaudeApiKeyField)}
      >
        <SelectTrigger>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="ANTHROPIC_AUTH_TOKEN">
            {t("providerForm.authFieldAuthToken", {
              defaultValue: "ANTHROPIC_AUTH_TOKEN（默认）",
            })}
          </SelectItem>
          <SelectItem value="ANTHROPIC_API_KEY">
            {t("providerForm.authFieldApiKey", {
              defaultValue: "ANTHROPIC_API_KEY",
            })}
          </SelectItem>
        </SelectContent>
      </Select>
    </div>
  );
}

export function ClaudeBillingField({
  billingMultiplier,
  onBillingMultiplierChange,
}: Pick<ClaudeFieldValues, "billingMultiplier" | "onBillingMultiplierChange">) {
  if (!onBillingMultiplierChange) return null;
  return (
    <BillingMultiplierField
      id="claude-billing-multiplier"
      value={billingMultiplier}
      onChange={onBillingMultiplierChange}
    />
  );
}
