import { Provider, UsageScript } from "@/types";
import { type AppId } from "@/lib/api";
import { TEMPLATE_TYPES } from "@/config/constants";
/**
 * 火山引擎账号级 AccessKey 的密钥管理页（IAM）。
 * 用量查询走控制面 OpenAPI，需要 AK/SK 签名，与推理 API Key 是两套凭据，
 * 直接给用户一个可点击的直达地址，省得在控制台里翻菜单。
 */
export const VOLCENGINE_KEY_CONSOLE_URL =
  "https://console.volcengine.com/iam/keymanage";
// 智谱团队套餐用量页（组织 ID / 项目 ID 在此页 URL 或管理后台可见）
export const ZHIPU_TEAM_USAGE_URL =
  "https://bigmodel.cn/coding-plan/team/usage-stats";

export interface UsageScriptModalProps {
  provider: Provider;
  appId: AppId;
  isOpen: boolean;
  onClose: () => void;
  onSave: (script: UsageScript) => void;
}

// 生成预设模板的函数（支持国际化）
export const generatePresetTemplates = (
  t: (key: string) => string,
): Record<string, string> => ({
  [TEMPLATE_TYPES.CUSTOM]: `({
  request: {
    url: "",
    method: "GET",
    headers: {}
  },
  extractor: function(response) {
    return {
      remaining: 0,
      unit: "USD"
    };
  }
})`,

  [TEMPLATE_TYPES.GENERAL]: `({
  request: {
    url: "{{baseUrl}}/user/balance",
    method: "GET",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "agent-party/1.0"
    }
  },
  extractor: function(response) {
    return {
      isValid: response.is_active || true,
      remaining: response.balance,
      unit: "USD"
    };
  }
})`,

  [TEMPLATE_TYPES.NEW_API]: `({
  request: {
    url: "{{baseUrl}}/api/user/self",
    method: "GET",
    headers: {
      "Content-Type": "application/json",
      "Authorization": "Bearer {{accessToken}}",
      "User-Agent": "agent-party/1.0",
      "New-Api-User": "{{userId}}"
    },
  },
  extractor: function (response) {
    if (response.success && response.data) {
      return {
        planName: response.data.group || "${t("usageScript.defaultPlan")}",
        remaining: response.data.quota / 500000,
        used: response.data.used_quota / 500000,
        total: (response.data.quota + response.data.used_quota) / 500000,
        unit: "USD",
      };
    }
    return {
      isValid: false,
      invalidMessage: response.message || "${t("usageScript.queryFailedMessage")}"
    };
  },
})`,

  // Sub2API 的 /v1/usage 用 API Key 认证；供应商地址带不带 /v1 都能拼出同一个地址。
  // 订阅分组不限量时 remaining 为 -1，不当作余额显示
  [TEMPLATE_TYPES.SUB2API]: `({
  request: {
    url: "{{baseUrl}}".replace(/\\/+$/, "").replace(/\\/v1$/, "") + "/v1/usage",
    method: "GET",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "agent-party/1.0"
    }
  },
  extractor: function (response) {
    var quota = response.quota || {};
    var result = {
      isValid: response.isValid !== false,
      unit: response.unit || quota.unit || "USD"
    };
    if (typeof response.planName === "string") result.planName = response.planName;
    if (typeof response.remaining === "number" && response.remaining >= 0) {
      result.remaining = response.remaining;
    }
    if (quota.limit > 0) {
      result.used = quota.used;
      result.total = quota.limit;
    }
    if (!result.isValid) {
      result.invalidMessage = response.status
        ? String(response.status)
        : "${t("usageScript.queryFailedMessage")}";
    }
    return result;
  },
})`,

  // GitHub Copilot 模板不需要脚本，使用专用 API
  [TEMPLATE_TYPES.GITHUB_COPILOT]: "",

  // Coding Plan 模板不需要脚本，使用专用 Rust 查询
  [TEMPLATE_TYPES.TOKEN_PLAN]: "",

  // 官方余额查询模板不需要脚本，使用专用 Rust 查询
  [TEMPLATE_TYPES.BALANCE]: "",

  // 官方订阅额度查询不需要脚本，使用 CLI/OAuth 凭据调用官方 API
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]: "",
});

// 模板名称国际化键映射
export const TEMPLATE_NAME_KEYS: Record<string, string> = {
  [TEMPLATE_TYPES.CUSTOM]: "usageScript.templateCustom",
  [TEMPLATE_TYPES.GENERAL]: "usageScript.templateGeneral",
  [TEMPLATE_TYPES.NEW_API]: "usageScript.templateNewAPI",
  [TEMPLATE_TYPES.SUB2API]: "usageScript.templateSub2API",
  [TEMPLATE_TYPES.GITHUB_COPILOT]: "usageScript.templateCopilot",
  [TEMPLATE_TYPES.TOKEN_PLAN]: "usageScript.templateTokenPlan",
  [TEMPLATE_TYPES.BALANCE]: "usageScript.templateBalance",
  [TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION]:
    "usageScript.templateOfficialSubscription",
};
export const NATIVE_USAGE_TEMPLATES = new Set<string>([
  TEMPLATE_TYPES.GITHUB_COPILOT,
  TEMPLATE_TYPES.TOKEN_PLAN,
  TEMPLATE_TYPES.BALANCE,
  TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION,
]);
