import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import {
  Form,
  FormControl,
  FormField,
  FormItem,
  FormMessage,
} from "@/components/ui/form";
import { BasicFormFields } from "./BasicFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { FormSectionCard } from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import { normalizeModelTestProtocol } from "@/utils/modelConnectivity";
import { ClaudeDesktopProviderFormProps } from "./claude-desktop/desktopFormState";
export type { ClaudeDesktopProviderFormProps } from "./claude-desktop/desktopFormState";
import { useDesktopProviderDraft } from "./claude-desktop/useDesktopProviderDraft";
import { useDesktopProviderActions } from "./claude-desktop/useDesktopProviderActions";
import { DesktopConnectionFields } from "./claude-desktop/DesktopConnectionFields";
import { DesktopModelRoutes } from "./claude-desktop/DesktopModelRoutes";
import type { SmartFillPayload } from "./presetStep";
export function ClaudeDesktopProviderForm({
  submitLabel,
  onSubmit,
  onCancel,
  onSubmittingChange,
  initialData,
  showButtons = true,
  inlineEdit,
}: ClaudeDesktopProviderFormProps) {
  const { t } = useTranslation();
  const draft = useDesktopProviderDraft(initialData, onSubmittingChange);
  const actions = useDesktopProviderActions({ initialData, onSubmit }, draft);
  const {
    selectedPresetId,
    activePreset,
    form,
    presetEntries,
    presetCategoryLabels,
    isOfficial,
    apiFormat,
    effectiveMode,
    baseUrl,
    apiKey,
    apiKeyField,
    routes,
    setBaseUrl,
    setApiKey,
    handlePresetChange,
  } = draft;
  const { handleSubmit } = actions;
  const handleSmartFill = (payload: SmartFillPayload) => {
    if (payload.presetId) handlePresetChange(payload.presetId);
    if (payload.name) {
      form.setValue("name", payload.name, { shouldDirty: true });
    }
    if (payload.websiteUrl) {
      form.setValue("websiteUrl", payload.websiteUrl, { shouldDirty: true });
    }
    if (payload.baseUrl) setBaseUrl(payload.baseUrl);
    if (payload.apiKey) setApiKey(payload.apiKey);
  };
  const connectionFields = <DesktopConnectionFields draft={draft} />;
  const desktopProtocol =
    normalizeModelTestProtocol(
      effectiveMode === "proxy" ? apiFormat : "anthropic",
    ) ?? "anthropic";
  const desktopModels = routes
    .map((route) => route.model.trim())
    .filter(Boolean);
  return (
    <Form {...form}>
      <form
        id="provider-form"
        onSubmit={form.handleSubmit(handleSubmit, inlineEdit?.showDetails)}
        className={inlineEdit ? "space-y-3" : "space-y-4"}
      >
        {!initialData && (
          <ProviderPresetSelector
            selectedPresetId={selectedPresetId}
            presetEntries={presetEntries}
            presetCategoryLabels={presetCategoryLabels}
            onPresetChange={handlePresetChange}
            category={activePreset?.category}
            onSmartFill={handleSmartFill}
          />
        )}

        {(!inlineEdit || inlineEdit.detailsOpen) &&
          (inlineEdit ? (
            <BasicFormFields form={form} inline />
          ) : (
            <FormSectionCard>
              <BasicFormFields form={form} />
            </FormSectionCard>
          ))}

        {isOfficial && (
          <div className="rounded-lg border border-border bg-subtle p-3 text-sm text-fg-2">
            {t("claudeDesktop.officialNotice", {
              defaultValue:
                "Claude Desktop 官方供应商使用应用内置的 1P 登录，无需配置 API Key 和接口地址。",
            })}
          </div>
        )}

        {!isOfficial && (
          <>
            {inlineEdit ? (
              <div className="grid gap-3 sm:grid-cols-2">
                {connectionFields}
              </div>
            ) : (
              <FormSectionCard>{connectionFields}</FormSectionCard>
            )}
            {(!inlineEdit || inlineEdit.detailsOpen) &&
              (inlineEdit ? (
                <DesktopModelRoutes draft={draft} actions={actions} />
              ) : (
                <FormSectionCard>
                  <DesktopModelRoutes draft={draft} actions={actions} />
                </FormSectionCard>
              ))}
            {!inlineEdit && (
              <InlineModelConnectivityTest
                target={{
                  protocol: desktopProtocol,
                  baseUrl,
                  apiKey,
                  authScheme:
                    desktopProtocol === "anthropic"
                      ? apiKeyField === "ANTHROPIC_API_KEY"
                        ? "api_key"
                        : "bearer"
                      : desktopProtocol === "gemini"
                        ? "google_api_key"
                        : "bearer",
                  defaultModel: desktopModels[0] ?? "",
                  modelOptions: desktopModels,
                }}
                scopeKey={`claude-desktop:${selectedPresetId ?? "edit"}`}
              />
            )}

            <FormField
              control={form.control}
              name="settingsConfig"
              render={() => (
                <FormItem className="space-y-0">
                  <FormControl>
                    <input type="hidden" />
                  </FormControl>
                  <FormMessage />
                </FormItem>
              )}
            />
          </>
        )}

        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button variant="outline" type="button" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={form.formState.isSubmitting}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
