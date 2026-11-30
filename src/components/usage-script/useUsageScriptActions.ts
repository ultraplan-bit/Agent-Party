import { toast } from "@/lib/toast";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Provider, UsageData } from "@/types";
import { usageApi, type AppId } from "@/lib/api";
import {
  copilotCliSignedInAccount,
  copilotGetUsage,
  copilotGetUsageForAccount,
} from "@/lib/api/copilot";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { extractErrorMessage } from "@/utils/errorUtils";
import * as prettier from "prettier/standalone";
import * as parserBabel from "prettier/parser-babel";
import * as pluginEstree from "prettier/plugins/estree";
import {
  TEMPLATE_TYPES,
  PROVIDER_TYPES,
  type TemplateType,
} from "@/config/constants";
import { formatUsageDataSummary } from "@/utils/usageDisplay";
import type { UsageScriptDraft } from "./useUsageScriptDraft";
export function useUsageScriptActions(
  provider: Provider,
  appId: AppId,
  draft: Pick<
    UsageScriptDraft,
    | "providerCredentials"
    | "isBoundCodexOfficial"
    | "isCopilotCliOfficial"
    | "copilotBoundAccountId"
    | "claudeBoundAccountId"
    | "script"
    | "setScript"
    | "setTesting"
    | "selectedTemplate"
  >,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const {
    providerCredentials,
    isBoundCodexOfficial,
    isCopilotCliOfficial,
    copilotBoundAccountId,
    claudeBoundAccountId,
    script,
    setScript,
    setTesting,
    selectedTemplate,
  } = draft;
  const handleTest = async () => {
    setTesting(true);
    try {
      // 官方订阅额度模板使用 CLI/OAuth 凭据和官方 API
      if (selectedTemplate === TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION) {
        const { subscriptionApi } = await import("@/lib/api/subscription");
        const accountId = isBoundCodexOfficial
          ? (resolveManagedAccountId(
              provider.meta,
              PROVIDER_TYPES.CODEX_OAUTH,
            ) ?? null)
          : null;
        const quota = isBoundCodexOfficial
          ? await subscriptionApi.getCodexOauthQuota(accountId)
          : claudeBoundAccountId
            ? await subscriptionApi.getClaudeAccountQuota(claudeBoundAccountId)
            : await subscriptionApi.getQuota(appId);
        if (quota.success && quota.tiers.length > 0) {
          const summary = quota.tiers
            .map((tier) => `${tier.name}: ${Math.round(tier.utilization)}%`)
            .join(",");
          toast.success(`${t("usageScript.testSuccess")}${summary}`, {
            duration: 3000,
            closeButton: true,
          });
          queryClient.setQueryData(
            isBoundCodexOfficial
              ? ["codex_oauth", "quota", accountId ?? "default"]
              : claudeBoundAccountId
                ? ["claude_official", "quota", claudeBoundAccountId]
                : ["subscription", "quota", appId],
            quota,
          );
        } else {
          toast.error(
            `${t("usageScript.testFailed")}: ${quota.error || t("endpointTest.noResult")}`,
            { duration: 5000 },
          );
        }
        return;
      }

      // 官方余额查询模板使用专用 API
      if (selectedTemplate === TEMPLATE_TYPES.BALANCE) {
        const baseUrl = providerCredentials.baseUrl ?? "";
        const apiKey = providerCredentials.apiKey ?? "";
        const { subscriptionApi } = await import("@/lib/api/subscription");
        const result = await subscriptionApi.getBalance(baseUrl, apiKey);
        if (result.success && result.data && result.data.length > 0) {
          const summary = result.data
            .map((d) =>
              formatUsageDataSummary(d, {
                invalid: t("usage.invalid"),
                remaining: t("usage.remaining"),
                used: t("usage.used"),
              }),
            )
            .join(",");
          toast.success(`${t("usageScript.testSuccess")}${summary}`, {
            duration: 3000,
            closeButton: true,
          });
          queryClient.setQueryData(["usage", provider.id, appId], result);
        } else {
          toast.error(
            `${t("usageScript.testFailed")}: ${result.error || t("endpointTest.noResult")}`,
            { duration: 5000 },
          );
        }
        return;
      }

      // Coding Plan 模板使用专用 API
      if (selectedTemplate === TEMPLATE_TYPES.TOKEN_PLAN) {
        // ZenMux 手填 baseUrl/apiKey；火山是 native 供应商，baseUrl 走推理配置，
        // 另用账号 AK/SK 签名查询控制面用量。
        const isZenMux = script.codingPlanProvider === "zenmux";
        const isVolcengine = script.codingPlanProvider === "volcengine";
        const isZhipuTeam = script.codingPlanProvider === "zhipu_team";
        const baseUrl = isZenMux
          ? (script.baseUrl ?? "")
          : (providerCredentials.baseUrl ?? "");
        const apiKey = isZenMux
          ? (script.apiKey ?? "")
          : (providerCredentials.apiKey ?? "");
        const { subscriptionApi } = await import("@/lib/api/subscription");
        const quota = await subscriptionApi.getCodingPlanQuota(
          baseUrl,
          apiKey,
          isVolcengine ? script.accessKeyId : undefined,
          isVolcengine ? script.secretAccessKey : undefined,
          isZhipuTeam ? script.codingPlanProvider : undefined,
          isZhipuTeam ? script.teamOrganizationId : undefined,
          isZhipuTeam ? script.teamProjectId : undefined,
        );
        if (quota.success && quota.tiers.length > 0) {
          const summary = quota.tiers
            .map((tier) => `${tier.name}: ${Math.round(tier.utilization)}%`)
            .join(",");
          toast.success(`${t("usageScript.testSuccess")}${summary}`, {
            duration: 3000,
            closeButton: true,
          });
          // 将结果转换为 UsageResult 格式更新缓存
          const usageData = quota.tiers.map((tier) => ({
            planName: tier.name,
            remaining: 100 - tier.utilization,
            total: 100,
            used: tier.utilization,
            unit: "%",
          }));
          queryClient.setQueryData(["usage", provider.id, appId], {
            success: true,
            data: usageData,
          });
        } else {
          toast.error(
            `${t("usageScript.testFailed")}: ${quota.error || t("endpointTest.noResult")}`,
            { duration: 5000 },
          );
        }
        return;
      }

      // Copilot 模板使用专用 API
      if (selectedTemplate === TEMPLATE_TYPES.GITHUB_COPILOT) {
        let accountId = copilotBoundAccountId;
        if (isCopilotCliOfficial && !accountId) {
          // 没绑账号的 Copilot CLI 官方卡跟着 CLI 当前登录的账号查，和卡片一致。
          const signedIn = await copilotCliSignedInAccount();
          if (!signedIn?.accountId) {
            toast.error(
              signedIn
                ? t("copilot.quota.accountNotInAuthCenter", {
                    login: signedIn.login,
                  })
                : t("copilot.quota.notSignedIn"),
              { duration: 5000 },
            );
            return;
          }
          accountId = signedIn.accountId;
        }
        const usage = accountId
          ? await copilotGetUsageForAccount(accountId)
          : await copilotGetUsage();
        const premium = usage.quota_snapshots.premium_interactions;
        const used = premium.entitlement - premium.remaining;
        const summary = `[${usage.copilot_plan}] ${t("usage.remaining")} ${premium.remaining}/${premium.entitlement} (${t("usageScript.resetDate")}: ${usage.quota_reset_date})`;
        toast.success(`${t("usageScript.testSuccess")}${summary}`, {
          duration: 3000,
          closeButton: true,
        });
        // 更新缓存
        queryClient.setQueryData(["usage", provider.id, appId], {
          success: true,
          data: [
            {
              planName: usage.copilot_plan,
              remaining: premium.remaining,
              total: premium.entitlement,
              used: used,
              unit: t("usageScript.premiumRequests"),
            },
          ],
        });
        return;
      }

      const result = await usageApi.testScript(
        provider.id,
        appId,
        script.code,
        script.timeout,
        script.apiKey,
        script.baseUrl,
        script.accessToken,
        script.userId,
        (selectedTemplate ?? undefined) as TemplateType | undefined,
      );
      if (result.success && result.data && result.data.length > 0) {
        const summary = result.data
          .map((plan: UsageData) =>
            formatUsageDataSummary(plan, {
              invalid: t("usage.invalid"),
              remaining: t("usage.remaining"),
              used: t("usage.used"),
            }),
          )
          .join(",");
        toast.success(`${t("usageScript.testSuccess")}${summary}`, {
          duration: 3000,
          closeButton: true,
        });

        // 🔧 测试成功后，更新主界面列表的用量查询缓存
        queryClient.setQueryData(["usage", provider.id, appId], result);
      } else {
        toast.error(
          `${t("usageScript.testFailed")}: ${result.error || t("endpointTest.noResult")}`,
          {
            duration: 5000,
          },
        );
      }
    } catch (error: any) {
      // 后端命令 Err(String) 时 invoke 以裸字符串 reject（如瞬时网络失败），
      // 直接读 .message 会得到 undefined。
      toast.error(
        `${t("usageScript.testFailed")}: ${extractErrorMessage(error) || t("common.unknown")}`,
        {
          duration: 5000,
        },
      );
    } finally {
      setTesting(false);
    }
  };

  const handleFormat = async () => {
    try {
      const formatted = await prettier.format(script.code, {
        parser: "babel",
        plugins: [parserBabel as any, pluginEstree as any],
        semi: true,
        singleQuote: false,
        tabWidth: 2,
        printWidth: 80,
      });
      setScript({ ...script, code: formatted.trim() });
      toast.success(t("usageScript.formatSuccess"), {
        duration: 1000,
        closeButton: true,
      });
    } catch (error: any) {
      toast.error(
        `${t("usageScript.formatFailed")}: ${error?.message || t("jsonEditor.invalidJson")}`,
        {
          duration: 3000,
        },
      );
    }
  };
  return { handleTest, handleFormat };
}
