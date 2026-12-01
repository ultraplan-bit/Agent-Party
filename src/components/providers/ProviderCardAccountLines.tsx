import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import type { Provider } from "@/types";
import type { ManagedAuthAccount } from "@/lib/api/auth";
import type { CodexOfficialIdentity } from "@/utils/providerCapabilities";

/** 账号状态与套餐仍由卡片查询；这里只画对应账号的副标题。 */
export function CodexCardAccountLine({
  provider,
  codexOfficialIdentity,
  managedCodexAccount,
  isCodexAuthStatusSuccess,
  isCodexAuthStatusError,
  plan,
  onEdit,
}: {
  provider: Provider;
  codexOfficialIdentity: CodexOfficialIdentity | null;
  managedCodexAccount: ManagedAuthAccount | undefined;
  isCodexAuthStatusSuccess: boolean;
  isCodexAuthStatusError: boolean;
  plan: ReactNode;
  onEdit: (provider: Provider) => void;
}) {
  const { t } = useTranslation();
  const manualNote = provider.notes?.trim() || undefined;
  const providerNameIncludesAccountLogin = Boolean(
    managedCodexAccount?.login &&
      (provider.name.trim() === managedCodexAccount.login ||
        provider.name.trim() ===
          `OpenAI Official (${managedCodexAccount.login})`),
  );

  return (
    <div className="mt-0.5 flex min-w-0 items-center gap-2 text-caption text-fg-2">
      {codexOfficialIdentity === "native_login" ? (
        <>
          <span className="min-w-0 truncate" title={manualNote}>
            {manualNote ??
              t("codex.followCodexLoginDescription", {
                defaultValue: "账号会随 Codex CLI 当前登录变化",
              })}
          </span>
          {plan}
        </>
      ) : managedCodexAccount ? (
        <>
          <span
            className="min-w-0 truncate"
            title={manualNote ?? managedCodexAccount.login}
          >
            {manualNote ??
              (providerNameIncludesAccountLogin
                ? t("codex.openAiAccount", {
                    defaultValue: "OpenAI 账号",
                  })
                : managedCodexAccount.login)}
          </span>
          {plan}
          {managedCodexAccount.reauth_required && (
            <span className="inline-flex shrink-0 items-center gap-1 text-warning-text">
              <AlertTriangle className="h-3.5 w-3.5" />
              {t("codexOauth.reauthBadge", "需要重新登录")}
            </span>
          )}
        </>
      ) : isCodexAuthStatusError ? (
        <span className="inline-flex min-w-0 items-center gap-1 text-warning-text">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
          <span className="truncate">
            {t("codex.accountStatusUnavailable", {
              defaultValue: "无法读取账号信息",
            })}
          </span>
        </span>
      ) : isCodexAuthStatusSuccess ? (
        <>
          <span className="inline-flex min-w-0 items-center gap-1 text-sm text-warning-text">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span className="truncate">
              {t("codex.boundAccountUnavailable", {
                defaultValue: "绑定的账号不可用",
              })}
            </span>
          </span>
          <button
            type="button"
            className="shrink-0 text-body font-medium text-action-text hover:underline"
            onClick={() => onEdit(provider)}
          >
            {t("codex.chooseAccount", {
              defaultValue: "选择账号",
            })}
          </button>
        </>
      ) : (
        <span className="min-w-0 truncate">
          {t("codex.accountLoading", {
            defaultValue: "正在加载账号…",
          })}
        </span>
      )}
    </div>
  );
}

export function CopilotCardAccountLine({
  provider,
  copilotAccount,
  plan,
}: {
  provider: Provider;
  copilotAccount: ManagedAuthAccount;
  plan: ReactNode;
}) {
  const { t } = useTranslation();
  const manualNote = provider.notes?.trim() || undefined;
  const providerNameIncludesCopilotLogin = Boolean(
    copilotAccount?.login && provider.name.includes(copilotAccount.login),
  );
  return (
    <div className="mt-0.5 flex min-w-0 items-center gap-2 text-caption text-fg-2">
      <span
        className="min-w-0 truncate"
        title={manualNote ?? copilotAccount.login}
      >
        {manualNote ??
          (providerNameIncludesCopilotLogin
            ? t("copilot.githubAccount", {
                defaultValue: "GitHub 账号",
              })
            : copilotAccount.login)}
      </span>
      {plan}
    </div>
  );
}

export function XaiCardAccountLine({
  provider,
  xaiAccount,
  plan,
}: {
  provider: Provider;
  xaiAccount: ManagedAuthAccount;
  plan: ReactNode;
}) {
  const { t } = useTranslation();
  const manualNote = provider.notes?.trim() || undefined;
  const providerNameIncludesXaiLogin = Boolean(
    xaiAccount?.login && provider.name.includes(xaiAccount.login),
  );
  return (
    <div className="mt-0.5 flex min-w-0 items-center gap-2 text-caption text-fg-2">
      <span className="min-w-0 truncate" title={manualNote ?? xaiAccount.login}>
        {manualNote ??
          (providerNameIncludesXaiLogin
            ? t("xaiOauth.account")
            : xaiAccount.login)}
      </span>
      {plan}
      {xaiAccount.requires_reauth && (
        <span className="inline-flex shrink-0 items-center gap-1 text-warning-text">
          <AlertTriangle className="h-3.5 w-3.5" />
          {t("xaiOauth.reauthRequired")}
        </span>
      )}
    </div>
  );
}
