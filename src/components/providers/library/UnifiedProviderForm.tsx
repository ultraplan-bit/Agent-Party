import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input, fieldClass } from "@/components/ui/input";
import ApiKeyInput from "@/components/providers/forms/ApiKeyInput";
import { InlineEndpoints } from "@/components/providers/forms/InlineEndpoints";
import { generateUUID } from "@/utils/uuid";
import type { EndpointChanges } from "@/lib/api/providers";
import type {
  ProviderAuth,
  ProviderProtocol,
  UnifiedProvider,
} from "@/types";

const PROTOCOL_OPTIONS: { value: ProviderProtocol; label: string }[] = [
  { value: "anthropic", label: "Anthropic Messages" },
  { value: "openai_responses", label: "OpenAI Responses" },
  { value: "openai_chat", label: "OpenAI Chat Completions" },
  { value: "gemini", label: "Google Gemini" },
  { value: "bedrock", label: "AWS Bedrock" },
  { value: "vertex", label: "Google Vertex AI" },
  { value: "azure", label: "Azure OpenAI" },
  { value: "mistral", label: "Mistral" },
  { value: "official", label: "Official / Managed Login" },
];

const MANAGED_AUTH_PROVIDERS = [
  { value: "claude_official", label: "Claude Official" },
  { value: "codex_oauth", label: "Codex / ChatGPT OAuth" },
  { value: "github_copilot", label: "GitHub Copilot" },
  { value: "xai_oauth", label: "xAI OAuth" },
  { value: "kimi_oauth", label: "Kimi OAuth" },
  { value: "agy_oauth", label: "Antigravity OAuth" },
  { value: "workbuddy_account", label: "WorkBuddy Account" },
];

function isValidHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return (
      ["http:", "https:"].includes(parsed.protocol) &&
      !parsed.username &&
      !parsed.password
    );
  } catch {
    return false;
  }
}

export function UnifiedProviderForm({
  provider,
  isSaving,
  onCancel,
  onSave,
}: {
  provider: UnifiedProvider | null;
  isSaving: boolean;
  onCancel: () => void;
  onSave: (
    next: UnifiedProvider,
    endpointChanges?: EndpointChanges,
  ) => Promise<void> | void;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const initialEndpoints = Object.keys(provider?.endpoints ?? {});
  const initialAuth = provider?.connection.auth ?? {
    type: "static_key" as const,
    secret: "",
    authScheme: "bearer",
  };

  const [name, setName] = useState(provider?.name ?? "");
  const [protocol, setProtocol] = useState<ProviderProtocol>(
    provider?.protocol ?? "anthropic",
  );
  const [authType, setAuthType] = useState<ProviderAuth["type"]>(
    initialAuth.type,
  );
  const [authScheme, setAuthScheme] = useState<string>(
    initialAuth.type === "static_key"
      ? (initialAuth.authScheme ?? "bearer")
      : "bearer",
  );
  const [secret, setSecret] = useState<string>(
    initialAuth.type === "static_key" ? initialAuth.secret : "",
  );
  const [managedProvider, setManagedProvider] = useState<string>(
    initialAuth.type === "managed_account"
      ? initialAuth.authProvider
      : "codex_oauth",
  );
  const [managedAccountId, setManagedAccountId] = useState<string>(
    initialAuth.type === "managed_account"
      ? (initialAuth.accountId ?? "")
      : "",
  );
  const [baseUrl, setBaseUrl] = useState(provider?.connection.baseUrl ?? "");
  const [isFullUrl, setIsFullUrl] = useState(
    provider?.connection.isFullUrl ?? false,
  );
  const [urls, setUrls] = useState<string[]>(initialEndpoints);
  const [autoSelect, setAutoSelect] = useState(
    provider?.connection.endpointAutoSelect ?? true,
  );
  const [defaultModel, setDefaultModel] = useState(
    provider?.connection.defaultModel ?? "",
  );
  const [websiteUrl, setWebsiteUrl] = useState(provider?.websiteUrl ?? "");
  const [notes, setNotes] = useState(provider?.notes ?? "");
  const [submitted, setSubmitted] = useState(false);

  const needsEndpoint = protocol !== "official" && authType === "static_key";
  const urlInvalid =
    (needsEndpoint && !isValidHttpUrl(baseUrl)) ||
    (baseUrl.trim() !== "" && !isValidHttpUrl(baseUrl));
  const endpointsInvalid = !urls.every((u) => isValidHttpUrl(u));
  const secretInvalid = authType === "static_key" && !secret.trim();
  const invalid = !name.trim() || urlInvalid || endpointsInvalid || secretInvalid;

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    setSubmitted(true);
    if (invalid || isSaving) return;

    const auth: ProviderAuth =
      authType === "static_key"
        ? {
            type: "static_key",
            secret: secret.trim(),
            authScheme:
              protocol === "gemini"
                ? "google_api_key"
                : authScheme || "bearer",
          }
        : authType === "managed_account"
          ? {
              type: "managed_account",
              authProvider: managedProvider,
              ...(managedAccountId.trim()
                ? { accountId: managedAccountId.trim() }
                : {}),
            }
          : { type: "native_login" };

    const normalizedUrls = urls.map((u) => u.trim().replace(/\/+$/, ""));
    const prevSet = new Set(initialEndpoints);
    const nextSet = new Set(normalizedUrls);
    const add = normalizedUrls.filter((u) => !prevSet.has(u));
    const remove = initialEndpoints.filter((u) => !nextSet.has(u));
    const endpointChanges =
      provider && (add.length > 0 || remove.length > 0)
        ? { add, remove }
        : undefined;

    const next: UnifiedProvider = {
      id: provider?.id ?? generateUUID(),
      name: name.trim(),
      protocol,
      category:
        provider?.category ??
        (protocol === "official" ? "official" : "third_party"),
      connection: {
        ...(provider?.connection ?? { baseUrl: "", isFullUrl: false, auth }),
        baseUrl: baseUrl.trim(),
        isFullUrl,
        endpointAutoSelect: autoSelect,
        auth,
        defaultModel: defaultModel.trim() || undefined,
      },
      endpoints: Object.fromEntries(
        normalizedUrls.map((url) => [
          url,
          provider?.endpoints?.[url] ?? { url, addedAt: Date.now() },
        ]),
      ),
      websiteUrl: websiteUrl.trim() || undefined,
      notes: notes.trim() || undefined,
      icon: provider?.icon,
      iconColor: provider?.iconColor,
      sortIndex: provider?.sortIndex,
      createdAt: provider?.createdAt ?? Date.now(),
      updatedAt: Date.now(),
      billingMultiplier: provider?.billingMultiplier,
      limitDailyUsd: provider?.limitDailyUsd,
      limitMonthlyUsd: provider?.limitMonthlyUsd,
      usageScript: provider?.usageScript,
      meta: provider?.meta,
    };

    await onSave(next, endpointChanges);
  };

  return (
    <form
      noValidate
      aria-labelledby={titleId}
      className="space-y-4 rounded-panel border border-border bg-surface p-5"
      onSubmit={(event) => void handleSubmit(event)}
    >
      <div className="flex items-center justify-between gap-2">
        <h2 id={titleId} className="text-base font-semibold text-fg-1">
          {t(
            provider
              ? "providerLibrary.editTitle"
              : "providerLibrary.createTitle",
            {
              defaultValue: provider ? "编辑统一供应商" : "新建统一供应商",
            },
          )}
        </h2>
      </div>

      <div className="grid gap-4 sm:grid-cols-2">
        <label className="space-y-1.5 text-caption font-medium">
          <span>{t("providerForm.supplierName")}</span>
          <Input
            value={name}
            autoFocus
            onChange={(e) => setName(e.target.value)}
            placeholder="Anthropic / OpenRouter / Relay..."
            aria-required
          />
        </label>

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerLibrary.protocol", { defaultValue: "上游协议" })}
          </span>
          <select
            className={`${fieldClass} h-control`}
            value={protocol}
            onChange={(e) => {
              const next = e.target.value as ProviderProtocol;
              setProtocol(next);
              if (next === "official" && authType === "static_key") {
                setAuthType("native_login");
              }
            }}
          >
            {PROTOCOL_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerLibrary.authType", { defaultValue: "认证方式" })}
          </span>
          <select
            className={`${fieldClass} h-control`}
            value={authType}
            onChange={(e) => setAuthType(e.target.value as ProviderAuth["type"])}
          >
            <option value="static_key">
              {t("providerLibrary.authStaticKey", {
                defaultValue: "静态 API Key / Token",
              })}
            </option>
            <option value="managed_account">
              {t("providerLibrary.authManagedAccount", {
                defaultValue: "托管 OAuth 账号",
              })}
            </option>
            <option value="native_login">
              {t("providerLibrary.authNativeLogin", {
                defaultValue: "官方客户端原生登录",
              })}
            </option>
          </select>
        </label>

        {authType === "static_key" && protocol === "anthropic" && (
          <label className="space-y-1.5 text-caption font-medium">
            <span>
              {t("profiles.editor.projectAuth", { defaultValue: "认证字段" })}
            </span>
            <select
              className={`${fieldClass} h-control`}
              value={authScheme}
              onChange={(e) => setAuthScheme(e.target.value)}
            >
              <option value="bearer">Auth Token (ANTHROPIC_AUTH_TOKEN)</option>
              <option value="api_key">API Key (ANTHROPIC_API_KEY)</option>
            </select>
          </label>
        )}

        {authType === "managed_account" && (
          <>
            <label className="space-y-1.5 text-caption font-medium">
              <span>
                {t("providerLibrary.managedAuthProvider", {
                  defaultValue: "托管账号来源",
                })}
              </span>
              <select
                className={`${fieldClass} h-control`}
                value={managedProvider}
                onChange={(e) => setManagedProvider(e.target.value)}
              >
                {MANAGED_AUTH_PROVIDERS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="space-y-1.5 text-caption font-medium">
              <span>
                {t("providerLibrary.managedAccountId", {
                  defaultValue: "指定账号 ID（留空跟随默认账号）",
                })}
              </span>
              <Input
                value={managedAccountId}
                onChange={(e) => setManagedAccountId(e.target.value)}
                placeholder=""
              />
            </label>
          </>
        )}

        {authType === "static_key" && (
          <>
            <label className="space-y-1.5 text-caption font-medium">
              <span>{t("providerForm.apiEndpoint")}</span>
              <Input
                type="url"
                value={baseUrl}
                placeholder={
                  protocol === "anthropic"
                    ? "https://api.anthropic.com"
                    : protocol === "gemini"
                      ? "https://generativelanguage.googleapis.com"
                      : "https://api.openai.com/v1"
                }
                onChange={(e) => setBaseUrl(e.target.value)}
              />
            </label>

            <ApiKeyInput
              value={secret}
              onChange={setSecret}
              required
              label={
                protocol === "anthropic" && authScheme === "bearer"
                  ? "Auth Token"
                  : "API Key"
              }
            />
          </>
        )}

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerLibrary.defaultModel", {
              defaultValue: "推荐默认模型（可选）",
            })}
          </span>
          <Input
            value={defaultModel}
            onChange={(e) => setDefaultModel(e.target.value)}
            placeholder="claude-sonnet-4-6 / gpt-5 / gemini-2.5-pro"
          />
        </label>

        <label className="space-y-1.5 text-caption font-medium">
          <span>
            {t("providerForm.websiteUrl", { defaultValue: "官网 / 控制台链接" })}
          </span>
          <Input
            type="url"
            value={websiteUrl}
            onChange={(e) => setWebsiteUrl(e.target.value)}
            placeholder="https://"
          />
        </label>

        <label className="space-y-1.5 text-caption font-medium sm:col-span-2">
          <span>{t("provider.notes", { defaultValue: "备注" })}</span>
          <Input
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder={t("providerLibrary.notesPlaceholder", {
              defaultValue: "例如：团队中转 / 仅用于项目 A",
            })}
          />
        </label>
      </div>

      {authType === "static_key" && (
        <div className="space-y-3">
          <label className="flex items-center gap-2 text-xs text-fg-2">
            <input
              type="checkbox"
              checked={isFullUrl}
              onChange={(e) => setIsFullUrl(e.target.checked)}
            />
            <span>
              {t("providerLibrary.isFullUrl", {
                defaultValue: "完整请求 URL（不做路径拼接，需经本地路由转发）",
              })}
            </span>
          </label>
          <InlineEndpoints
            project
            url={baseUrl}
            urls={urls}
            autoSelect={autoSelect}
            onUrlChange={setBaseUrl}
            onUrlsChange={setUrls}
            onAutoSelectChange={setAutoSelect}
          />
        </div>
      )}

      {submitted && invalid && (
        <p role="alert" className="text-xs text-danger-text">
          {t("providerLibrary.validationError", {
            defaultValue: "请填写有效的供应商名称、HTTP/HTTPS 地址与密钥。",
          })}
        </p>
      )}

      <div className="flex justify-end gap-2 pt-2">
        <Button
          type="button"
          variant="outline"
          disabled={isSaving}
          onClick={onCancel}
        >
          {t("common.cancel")}
        </Button>
        <Button type="submit" disabled={isSaving}>
          {isSaving ? t("common.saving") : t("common.save")}
        </Button>
      </div>
    </form>
  );
}
