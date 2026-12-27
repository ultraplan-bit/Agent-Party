import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ClaudeDesktopProviderForm } from "@/components/providers/forms/ClaudeDesktopProviderForm";
import {
  PresetStepContext,
  type PresetStepState,
} from "@/components/providers/forms/presetStep";
import type { ReusableProviderItem } from "@/components/providers/forms/helpers/providerReuse";
import { createTestQueryClient } from "../utils/testQueryClient";

const authState = vi.hoisted(() => ({
  codexReauthRequired: false,
}));
const toastMocks = vi.hoisted(() => ({
  error: vi.fn(),
}));
const modelFetchMocks = vi.hoisted(() => ({
  fetchCodexOauthModels: vi.fn(),
}));

vi.mock("@/lib/api/model-fetch", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api/model-fetch")>();
  return {
    ...actual,
    fetchCodexOauthModels: modelFetchMocks.fetchCodexOauthModels,
  };
});

vi.mock("sonner", () => ({
  toast: {
    error: toastMocks.error,
    success: vi.fn(),
  },
}));

vi.mock("@/components/providers/forms/hooks", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/components/providers/forms/hooks")>();
  return {
    ...actual,
    useCopilotAuth: () => ({
      isAuthenticated: false,
      accounts: [],
    }),
    useCodexOauth: () => ({
      isAuthenticated: true,
      defaultAccountId: "acct-managed",
      accounts: [
        {
          id: "acct-managed",
          is_default: true,
          reauth_required: authState.codexReauthRequired,
          requires_reauth: false,
        },
      ],
    }),
    useXaiOauth: () => ({
      isAuthenticated: false,
      accounts: [],
    }),
  };
});

vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => <div data-testid="codex-oauth-section" />,
}));

vi.mock("@/components/providers/forms/CopilotAuthSection", () => ({
  CopilotAuthSection: () => <div data-testid="copilot-auth-section" />,
}));

vi.mock("@/components/providers/forms/XaiOAuthSection", () => ({
  XaiOAuthSection: () => <div data-testid="xai-oauth-section" />,
}));

vi.mock("@/lib/api/providers", () => ({
  providersApi: {
    getClaudeDesktopDefaultRoutes: () => Promise.resolve([]),
  },
}));

function renderForm(
  initialData: ComponentProps<typeof ClaudeDesktopProviderForm>["initialData"],
  onSubmit = vi.fn(),
) {
  const queryClient = createTestQueryClient();
  const view = render(
    <QueryClientProvider client={queryClient}>
      <ClaudeDesktopProviderForm
        submitLabel="保存"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData}
      />
    </QueryClientProvider>,
  );
  return { ...view, onSubmit };
}

describe("ClaudeDesktopProviderForm", () => {
  beforeEach(() => {
    authState.codexReauthRequired = false;
    toastMocks.error.mockReset();
    modelFetchMocks.fetchCodexOauthModels.mockReset();
  });

  it("新建自定义供应商默认使用直连并显示模型列表", () => {
    renderForm(undefined);

    expect(
      screen.getByRole("combobox", { name: "接入方式" }),
    ).toHaveTextContent("直连");
    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(screen.queryByText("模型角色")).not.toBeInTheDocument();
  });

  it("新建时可复用其他 Agent 的供应商连接", async () => {
    const user = userEvent.setup();
    const host = document.createElement("div");
    document.body.append(host);
    const reusableProvider: ReusableProviderItem = {
      sourceApp: "claude",
      providerId: "shared-relay",
      name: "Shared Relay",
      baseUrl: "https://relay.example.com/anthropic",
      apiKey: "shared-secret",
      websiteUrl: "https://relay.example.com",
    };
    const step: PresetStepState = {
      appId: "claude-desktop",
      step: "pick",
      setStep: vi.fn(),
      host,
      registerSelector: () => () => undefined,
      reusableProviders: [reusableProvider],
    };
    const queryClient = createTestQueryClient();
    const { container, unmount } = render(
      <QueryClientProvider client={queryClient}>
        <PresetStepContext.Provider value={step}>
          <ClaudeDesktopProviderForm
            submitLabel="保存"
            onSubmit={vi.fn()}
            onCancel={vi.fn()}
          />
        </PresetStepContext.Provider>
      </QueryClientProvider>,
    );

    await user.click(
      screen.getAllByRole("button", {
        name: /providerPreset\.group\.reuse/,
      })[0],
    );
    await user.click(
      await screen.findByRole("button", { name: "Shared Relay" }),
    );

    expect(
      container.querySelector<HTMLInputElement>('input[name="name"]'),
    ).toHaveValue("Shared Relay");
    expect(
      container.querySelector<HTMLInputElement>('input[name="websiteUrl"]'),
    ).toHaveValue("https://relay.example.com");
    expect(screen.getByLabelText("API Key")).toHaveValue("shared-secret");
    expect(container.querySelector<HTMLInputElement>("#baseUrl")).toHaveValue(
      "https://relay.example.com/anthropic",
    );

    unmount();
    host.remove();
  });

  it("编辑已有第三方直连供应商时保留模型列表", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "PackyCode",
        category: "third_party",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://www.packyapi.ai",
            ANTHROPIC_AUTH_TOKEN: "",
          },
        },
        meta: {
          claudeDesktopMode: "direct",
          claudeDesktopModelRoutes: {
            "claude-sonnet-5": { model: "claude-sonnet-5" },
            "claude-opus-5": { model: "claude-opus-5" },
            "claude-haiku-4-5": { model: "claude-haiku-4-5" },
          },
        },
      },
      onSubmit,
    );

    expect(screen.getByDisplayValue("claude-sonnet-5")).toBeInTheDocument();
    expect(screen.getByDisplayValue("claude-opus-5")).toBeInTheDocument();
    expect(screen.getByDisplayValue("claude-haiku-4-5")).toBeInTheDocument();

    await user.click(
      screen.getAllByRole("button", { name: "common.delete" })[0],
    );
    await user.type(screen.getByLabelText("API Key"), "sk-test");
    await user.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(
      onSubmit.mock.calls[0][0].meta.claudeDesktopModelRoutes,
    ).toMatchObject({
      "claude-opus-5": { model: "claude-opus-5" },
      "claude-haiku-4-5": { model: "claude-haiku-4-5" },
    });
    expect(
      onSubmit.mock.calls[0][0].meta.claudeDesktopModelRoutes,
    ).not.toHaveProperty("claude-sonnet-5");
  });

  it("直连与模型映射分别保留自己的模型列表", async () => {
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
      configurable: true,
      value: vi.fn(),
    });
    const user = userEvent.setup();
    renderForm({
      name: "Proxy Provider",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-test",
        },
      },
      meta: {
        claudeDesktopMode: "proxy",
        claudeDesktopModelRoutes: {
          "claude-sonnet-5": {
            model: "upstream-sonnet",
          },
        },
      },
    });

    expect(screen.getByDisplayValue("upstream-sonnet")).toBeInTheDocument();

    await user.click(screen.getByRole("combobox", { name: "接入方式" }));
    await user.click(await screen.findByRole("option", { name: "直连" }));

    expect(screen.getByText("模型列表")).toBeInTheDocument();
    expect(
      screen.queryByPlaceholderText("claude-sonnet-4-6"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByDisplayValue("claude-sonnet-5"),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("combobox", { name: "接入方式" }));
    await user.click(await screen.findByRole("option", { name: "模型映射" }));

    expect(screen.getByDisplayValue("upstream-sonnet")).toBeInTheDocument();
  });

  it("编辑模型映射的菜单显示名时保持输入框焦点", () => {
    renderForm({
      name: "Proxy Provider",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-test",
        },
      },
      meta: {
        claudeDesktopMode: "proxy",
        claudeDesktopModelRoutes: {
          "claude-old": {
            model: "upstream-old",
          },
        },
      },
    });

    // 固定四档（Sonnet / Opus / Fable / Haiku）下有四个菜单显示名输入，取 Sonnet（首个）。
    const input = screen.getAllByPlaceholderText(
      "DeepSeek V4 Pro",
    )[0] as HTMLInputElement;
    input.focus();

    fireEvent.change(input, { target: { value: "DeepSeek V4 Pro" } });

    const currentInput = screen.getAllByPlaceholderText(
      "DeepSeek V4 Pro",
    )[0] as HTMLInputElement;
    expect(currentInput).toHaveValue("DeepSeek V4 Pro");
    expect(document.activeElement).toBe(currentInput);
  });

  it("编辑直连模型列表的模型 ID 时保持输入框焦点", () => {
    renderForm({
      name: "Direct Provider",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-test",
        },
      },
      meta: {
        claudeDesktopMode: "direct",
        claudeDesktopModelRoutes: {
          "claude-old": {
            model: "claude-old",
          },
        },
      },
    });

    const input = screen.getByPlaceholderText(
      "claude-sonnet-4-6",
    ) as HTMLInputElement;
    input.focus();

    fireEvent.change(input, { target: { value: "claude-12345" } });

    const currentInput = screen.getByPlaceholderText(
      "claude-sonnet-4-6",
    ) as HTMLInputElement;
    expect(currentInput).toHaveValue("claude-12345");
    expect(document.activeElement).toBe(currentInput);
  });

  it("代理模式始终渲染 Sonnet / Opus / Fable / Haiku 四档（即使只配了一档）", () => {
    renderForm({
      name: "Proxy Provider",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-test",
        },
      },
      meta: {
        claudeDesktopMode: "proxy",
        claudeDesktopModelRoutes: {
          "claude-sonnet-4-6": { model: "upstream-sonnet" },
        },
      },
    });

    // 固定四档：每档各一个「菜单显示名」输入框，无论初始只配了几档。
    // Haiku 档的占位示例是 "DeepSeek V4 Flash"、其余三档是 "DeepSeek V4 Pro"
    // （见组件的 role-consistent 占位逻辑），故用正则同时匹配两种占位、数满四档。
    expect(
      screen.getAllByPlaceholderText(/DeepSeek V4 (Pro|Flash)/),
    ).toHaveLength(4);
  });

  it("代理模式初始无路由且默认路由未就绪时不渲染空四档", () => {
    // mock 的 getClaudeDesktopDefaultRoutes 返回 []，模拟默认路由尚未就绪。
    // 修复前：normalizeProxyRows([]) 会渲染空行并把 routes.length 撑起来，
    // 永久挡住 seed effect 的默认路由回填。修复后应保持空、等待 seed。
    renderForm({
      name: "Proxy Provider",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://api.example.com",
          ANTHROPIC_AUTH_TOKEN: "sk-test",
        },
      },
      meta: {
        claudeDesktopMode: "proxy",
        claudeDesktopModelRoutes: {},
      },
    });

    expect(screen.queryAllByPlaceholderText("DeepSeek V4 Pro")).toHaveLength(0);
  });

  it("保存模型映射时补齐固定四档并把留空档回填为 Sonnet 模型", async () => {
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "Proxy Provider",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-test",
          },
        },
        meta: {
          claudeDesktopMode: "proxy",
          claudeDesktopModelRoutes: {
            "claude-old": {
              model: "upstream-old",
            },
          },
        },
      },
      onSubmit,
    );

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const submitted = onSubmit.mock.calls[0][0];
    // claude-old 迁移到 Sonnet；留空的 Opus / Fable / Haiku 回填为 Sonnet 的
    // 上游模型，保证落库四档齐全，子 agent 调用的各档始终可解析。
    expect(submitted.meta.claudeDesktopModelRoutes).toMatchObject({
      "claude-sonnet-5": {
        model: "upstream-old",
        labelOverride: "upstream-old",
      },
      "claude-opus-5": { model: "upstream-old" },
      "claude-fable-5": { model: "upstream-old" },
      "claude-haiku-4-5": { model: "upstream-old" },
    });
    expect(Object.keys(submitted.meta.claudeDesktopModelRoutes).sort()).toEqual(
      [
        "claude-fable-5",
        "claude-haiku-4-5",
        "claude-opus-5",
        "claude-sonnet-5",
      ],
    );
  });

  it("编辑映射卡只改实际请求模型时，自动填出的菜单显示名跟着更新（#9203）", async () => {
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "Proxy Provider",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-test",
          },
        },
        meta: {
          claudeDesktopMode: "proxy",
          claudeDesktopModelRoutes: {
            "claude-sonnet-5": {
              model: "old-model",
              labelOverride: "old-model",
            },
            "claude-opus-5": {
              model: "old-model",
              labelOverride: "My Opus",
            },
          },
        },
      },
      onSubmit,
    );

    // 前三档（Sonnet / Opus / Fable）的实际请求模型占位都是 deepseek-v4-pro。
    const [sonnetModel, opusModel] =
      screen.getAllByPlaceholderText("deepseek-v4-pro");
    fireEvent.change(sonnetModel, { target: { value: "new-model" } });
    fireEvent.change(opusModel, { target: { value: "new-opus" } });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const routes = onSubmit.mock.calls[0][0].meta.claudeDesktopModelRoutes;
    // 显示名原本就是自动回落出来的模型名：跟着换成新模型。
    expect(routes["claude-sonnet-5"]).toMatchObject({
      model: "new-model",
      labelOverride: "new-model",
    });
    // 用户自己起的显示名保持不动。
    expect(routes["claude-opus-5"]).toMatchObject({
      model: "new-opus",
      labelOverride: "My Opus",
    });
  });

  it("回填空档时继承 Sonnet 的 1M 声明", async () => {
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "Proxy Provider",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-test",
          },
        },
        meta: {
          claudeDesktopMode: "proxy",
          claudeDesktopModelRoutes: {
            "claude-sonnet-4-6": { model: "deepseek-v4-pro", supports1m: true },
          },
        },
      },
      onSubmit,
    );

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const routes = onSubmit.mock.calls[0][0].meta.claudeDesktopModelRoutes;
    // 留空的 Opus / Haiku 回填同一上游模型，1M 声明应与 Sonnet 一致。
    expect(routes["claude-sonnet-5"]).toMatchObject({
      model: "deepseek-v4-pro",
      supports1m: true,
    });
    expect(routes["claude-opus-5"]).toMatchObject({
      model: "deepseek-v4-pro",
      supports1m: true,
    });
    expect(routes["claude-haiku-4-5"]).toMatchObject({
      model: "deepseek-v4-pro",
      supports1m: true,
    });
  });

  it("保存直连模型列表时不会保留旧 route 作为隐藏映射目标", async () => {
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "Direct Provider",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-test",
          },
        },
        meta: {
          claudeDesktopMode: "direct",
          claudeDesktopModelRoutes: {
            "claude-old": {
              model: "claude-old",
            },
          },
        },
      },
      onSubmit,
    );

    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const submitted = onSubmit.mock.calls[0][0];
    expect(submitted.meta.claudeDesktopModelRoutes).toMatchObject({
      "claude-sonnet-5": {
        model: "claude-sonnet-5",
      },
    });
  });

  it("勾选固定原生模型名后锁定菜单显示名且不受实际请求模型变更影响", async () => {
    const onSubmit = vi.fn();
    renderForm(
      {
        name: "Proxy Provider",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://api.example.com",
            ANTHROPIC_AUTH_TOKEN: "sk-test",
          },
        },
        meta: {
          claudeDesktopMode: "proxy",
          claudeDesktopModelRoutes: {
            "claude-sonnet-5": {
              model: "deepseek-v4-pro",
              labelOverride: "deepseek-v4-pro",
            },
            "claude-opus-5": {
              model: "deepseek-v4-pro",
              labelOverride: "deepseek-v4-pro",
            },
            "claude-fable-5": {
              model: "deepseek-v4-pro",
              labelOverride: "deepseek-v4-pro",
            },
            "claude-haiku-4-5": {
              model: "deepseek-v4-flash",
              labelOverride: "deepseek-v4-flash",
            },
          },
        },
      },
      onSubmit,
    );

    const nativeToggle = screen.getByRole("checkbox", {
      name: "显示名称固定为 Agent 原生模型名",
    });
    expect(nativeToggle).not.toBeChecked();

    fireEvent.click(nativeToggle);
    expect(nativeToggle).toBeChecked();

    // 四个显示名称框均被填充为对应原生名且锁定
    expect(screen.getByDisplayValue("Claude Sonnet")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Opus")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Fable")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Haiku")).toBeDisabled();

    // 修改 Opus 实际请求模型不应覆盖显示名称
    const [, opusModel] = screen.getAllByPlaceholderText("deepseek-v4-pro");
    fireEvent.change(opusModel, { target: { value: "gpt-5.4" } });
    expect(screen.getByDisplayValue("Claude Opus")).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0][0].meta.claudeDesktopModelRoutes).toMatchObject(
      {
        "claude-sonnet-5": {
          model: "deepseek-v4-pro",
          labelOverride: "Claude Sonnet",
        },
        "claude-opus-5": {
          model: "gpt-5.4",
          labelOverride: "Claude Opus",
        },
        "claude-fable-5": {
          model: "deepseek-v4-pro",
          labelOverride: "Claude Fable",
        },
        "claude-haiku-4-5": {
          model: "deepseek-v4-flash",
          labelOverride: "Claude Haiku",
        },
      },
    );

    // 取消勾选后恢复跟随实际请求模型且重新可编辑
    fireEvent.click(nativeToggle);
    expect(nativeToggle).not.toBeChecked();
    expect(screen.queryByDisplayValue("Claude Opus")).toBeNull();
    const [sonnetLabel, opusLabel] =
      screen.getAllByPlaceholderText("DeepSeek V4 Pro");
    expect(sonnetLabel).toBeEnabled();
    expect(opusLabel).toHaveValue("gpt-5.4");
  });
});
