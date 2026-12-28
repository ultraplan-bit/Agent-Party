import { type ComponentProps } from "react";
import { useWatch, type Control } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { FormField, FormItem, FormMessage } from "@/components/ui/form";
import { type ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory } from "@/types";
import { usesGeminiStyleForm } from "@/config/appConfig";
import CodexConfigEditor from "./CodexConfigEditor";
import { CommonConfigEditor } from "./CommonConfigEditor";
import { ConnectionConfigEditor } from "./ConnectionConfigEditor";
import GeminiConfigEditor from "./GeminiConfigEditor";
import { GeminiCliNativeFields } from "./gemini/GeminiCliNativeFields";
import { ClaudeSettingsControls } from "./ClaudeSettingsControls";
import JsonEditor from "@/components/JsonEditor";
import { Label } from "@/components/ui/label";
import { RawConfigCollapsible } from "./shared";
import { useOmoDraftState, useOpenclawFormState } from "./hooks";

import type { ProviderFormProps } from "./providerFormTypes";
import type { UseFormReturn } from "react-hook-form";
import type { useCodexProviderEditor } from "./hooks/useCodexProviderEditor";
import type { useGeminiProviderEditor } from "./hooks/useGeminiProviderEditor";
/**
 * Codex 配置编辑器要显示供应商名称。名称用 useWatch 在这里读：在 ProviderForm 里
 * form.watch("name") 会让整张表单跟着名称框的每次按键重渲染。
 */
function CodexConfigEditorWithName({
  control,
  ...props
}: Omit<ComponentProps<typeof CodexConfigEditor>, "providerName"> & {
  control: Control<ProviderFormData>;
}) {
  const providerName = useWatch({ control, name: "name" });
  return <CodexConfigEditor {...props} providerName={providerName} />;
}

function ConnectionConfigEditorWithName({
  control,
  ...props
}: Omit<ComponentProps<typeof ConnectionConfigEditor>, "providerName"> & {
  control: Control<ProviderFormData>;
}) {
  const providerName = useWatch({ control, name: "name" });
  return <ConnectionConfigEditor {...props} providerName={providerName} />;
}

interface Props extends Pick<ProviderFormProps, "appId" | "inactiveFields"> {
  form: UseFormReturn<ProviderFormData>;
  category: ProviderCategory | undefined;
  connectionsOnly: boolean;
  useStackLayout: boolean;
  codexEditor: Pick<
    ReturnType<typeof useCodexProviderEditor>,
    | "codexAuth"
    | "codexConfig"
    | "setCodexAuth"
    | "handleCodexConfigChange"
    | "codexAuthError"
    | "codexConfigError"
  >;
  geminiEditor: Pick<
    ReturnType<typeof useGeminiProviderEditor>,
    | "geminiEnv"
    | "geminiConfig"
    | "handleGeminiEnvChange"
    | "handleGeminiConfigChange"
    | "envError"
    | "geminiConfigError"
  >;
  isDarkMode: boolean;
  isProxyTakeover: boolean;
  setConnectionConfigValid: (valid: boolean) => void;
  handleSettingsConfigChange: (value: string) => void;
  isNativeOpencode: boolean;
  omoDraft: Pick<ReturnType<typeof useOmoDraftState>, "mergedOmoJsonPreview">;
  openclawForm: Pick<
    ReturnType<typeof useOpenclawFormState>,
    "syncOpenclawUserAgentFromConfig"
  >;
}
export function ProviderConfigEditors({
  form,
  appId,
  category,
  connectionsOnly,
  useStackLayout,
  codexEditor,
  geminiEditor,
  isDarkMode,
  isProxyTakeover,
  inactiveFields,
  setConnectionConfigValid,
  handleSettingsConfigChange,
  isNativeOpencode,
  omoDraft,
  openclawForm,
}: Props) {
  const { t } = useTranslation();
  const watchedSettingsConfig =
    useWatch({ control: form.control, name: "settingsConfig" }) || "{}";
  const {
    codexAuth,
    codexConfig,
    setCodexAuth,
    handleCodexConfigChange,
    codexAuthError,
    codexConfigError,
  } = codexEditor;
  const {
    geminiEnv,
    geminiConfig,
    handleGeminiEnvChange,
    handleGeminiConfigChange,
    envError,
    geminiConfigError,
  } = geminiEditor;
  const settingsConfigErrorField = (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );
  const claudeProviderSettings =
    appId === "claude" && category !== "official" ? (
      <ClaudeProviderSettingsEditor
        settingsConfigText={watchedSettingsConfig}
        onChange={handleSettingsConfigChange}
      />
    ) : null;

  return (
    <>
      {" "}
      {/* 配置编辑器：Codex、Claude、Gemini 分别使用不同的编辑器 */}
      {connectionsOnly &&
      !useStackLayout &&
      (appId === "claude" || appId === "codex") ? (
        <>
          <RawConfigCollapsible
            fileLabel={appId === "codex" ? "config.toml" : "settings.json"}
          >
            {appId === "claude" && claudeProviderSettings}
            <ConnectionConfigEditorWithName
              control={form.control}
              app={appId}
              showRemoteCompaction={category !== "official"}
              value={
                appId === "codex"
                  ? {
                      auth: JSON.parse(codexAuth || "{}"),
                      config: codexConfig,
                    }
                  : JSON.parse(watchedSettingsConfig)
              }
              onChange={(settings) => {
                if (appId === "codex") {
                  setCodexAuth(JSON.stringify(settings.auth ?? {}, null, 2));
                  handleCodexConfigChange(String(settings.config ?? ""));
                } else {
                  handleSettingsConfigChange(JSON.stringify(settings, null, 2));
                }
              }}
              onValidityChange={setConnectionConfigValid}
              darkMode={isDarkMode}
            />
          </RawConfigCollapsible>
          {settingsConfigErrorField}
        </>
      ) : useStackLayout ? (
        settingsConfigErrorField
      ) : appId === "codex" ? (
        <>
          <RawConfigCollapsible
            fileLabel="auth.json / config.toml"
            hasError={Boolean(codexAuthError || codexConfigError)}
          >
            <CodexConfigEditorWithName
              control={form.control}
              authValue={codexAuth}
              configValue={codexConfig}
              showRemoteCompaction={category !== "official"}
              isProxyTakeover={isProxyTakeover}
              onAuthChange={setCodexAuth}
              onConfigChange={handleCodexConfigChange}
              authError={codexAuthError}
              configError={codexConfigError}
              inactiveFields={inactiveFields}
            />
          </RawConfigCollapsible>
          {settingsConfigErrorField}
        </>
      ) : usesGeminiStyleForm(appId) ? (
        <>
          <RawConfigCollapsible
            fileLabel=".env / settings.json"
            hasError={Boolean(envError || geminiConfigError)}
          >
            {appId === "gemini" && (
              <GeminiCliNativeFields
                envValue={geminiEnv}
                onEnvChange={handleGeminiEnvChange}
                configValue={geminiConfig}
                onConfigChange={handleGeminiConfigChange}
                authSelectionFixed={category === "official"}
              />
            )}
            <GeminiConfigEditor
              isAgy={appId === "agy"}
              envValue={geminiEnv}
              configValue={geminiConfig}
              onEnvChange={handleGeminiEnvChange}
              onConfigChange={handleGeminiConfigChange}
              envError={envError}
              configError={geminiConfigError}
              inactiveFields={inactiveFields}
            />
          </RawConfigCollapsible>
          {settingsConfigErrorField}
        </>
      ) : appId === "opencode" &&
        (category === "omo" || category === "omo-slim") ? (
        <RawConfigCollapsible fileLabel="opencode.json">
          <div className="space-y-2">
            <Label>{t("provider.configJson")}</Label>
            <JsonEditor
              value={omoDraft.mergedOmoJsonPreview}
              onChange={() => {}}
              rows={3}
              showValidation={false}
              language="json"
              darkMode={isDarkMode}
            />
          </div>
        </RawConfigCollapsible>
      ) : appId === "opencode" &&
        category !== "omo" &&
        category !== "omo-slim" ? (
        <>
          <RawConfigCollapsible fileLabel="opencode.json">
            <div className="space-y-2">
              <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
              {isNativeOpencode && (
                <p className="text-sm text-fg-2">
                  {t("opencode.nativeConfigHint")}
                </p>
              )}
              <JsonEditor
                value={form.getValues("settingsConfig")}
                onChange={handleSettingsConfigChange}
                placeholder={
                  isNativeOpencode
                    ? "{}"
                    : `{
  "npm": "@ai-sdk/openai-compatible",
  "options": {
    "baseURL": "https://your-api-endpoint.com",
    "apiKey": "your-api-key-here"
  },
  "models": {}
}`
                }
                rows={3}
                showValidation={true}
                language="json"
                darkMode={isDarkMode}
              />
            </div>
          </RawConfigCollapsible>
          {settingsConfigErrorField}
        </>
      ) : appId === "openclaw" || appId === "hermes" ? (
        <>
          <RawConfigCollapsible
            fileLabel={appId === "hermes" ? "config.yaml" : "openclaw.json"}
          >
            <div className="space-y-2">
              <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
              <JsonEditor
                value={form.getValues("settingsConfig")}
                onChange={(config) => {
                  handleSettingsConfigChange(config);
                  if (appId === "openclaw") {
                    openclawForm.syncOpenclawUserAgentFromConfig(config);
                  }
                }}
                placeholder={
                  appId === "hermes"
                    ? `{
  "name": "my-provider",
  "base_url": "https://api.example.com/v1",
  "api_key": ""
}`
                    : `{
  "baseUrl": "https://api.example.com/v1",
  "apiKey": "your-api-key-here",
  "api": "openai-completions",
  "models": []
}`
                }
                rows={3}
                showValidation={true}
                language="json"
                darkMode={isDarkMode}
              />
            </div>
          </RawConfigCollapsible>
          <FormField
            control={form.control}
            name="settingsConfig"
            render={() => (
              <FormItem className="space-y-0">
                <FormMessage />
              </FormItem>
            )}
          />
        </>
      ) : (
        <>
          <RawConfigCollapsible fileLabel="settings.json">
            {claudeProviderSettings}
            <CommonConfigEditor
              value={watchedSettingsConfig}
              onChange={handleSettingsConfigChange}
              inactiveFields={inactiveFields}
            />
          </RawConfigCollapsible>
          {settingsConfigErrorField}
        </>
      )}
    </>
  );
}

function ClaudeProviderSettingsEditor({
  settingsConfigText,
  onChange,
}: {
  settingsConfigText: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  let settingsConfig: Record<string, unknown> = {};
  try {
    const parsed: unknown = JSON.parse(settingsConfigText);
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      settingsConfig = parsed as Record<string, unknown>;
    }
  } catch {
    // Keep settings controls usable while the raw JSON editor contains invalid text.
  }

  return (
    <section className="space-y-2 border-b border-border pb-4">
      <div className="text-caption font-medium text-fg-2">
        {t("claudeSettings.providerTitle", {
          defaultValue: "供应商行为设置",
        })}
      </div>
      <p className="text-xs leading-relaxed text-fg-2">
        {t("claudeSettings.providerHint", {
          defaultValue:
            "保存到这张供应商卡。供应商启用时覆盖用户级默认，项目配置仍按 Claude Code 优先级生效。",
        })}
      </p>
      <ClaudeSettingsControls
        scope="provider"
        value={settingsConfig}
        onChange={(next) => onChange(JSON.stringify(next, null, 2))}
      />
    </section>
  );
}
