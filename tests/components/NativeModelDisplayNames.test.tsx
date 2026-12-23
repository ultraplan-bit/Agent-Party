import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { useForm } from "react-hook-form";
import { describe, expect, it, vi } from "vitest";
import { Form } from "@/components/ui/form";
import { ClaudeRoleModels } from "@/components/providers/forms/claude/ClaudeRoleModels";
import {
  buildUnifiedClaudeUpdate,
  CpaClaudeRoleModels,
} from "@/components/providers/mode/CpaClaudeRoleModels";
import type { ClaudeModelEnvField } from "@/components/providers/forms/hooks/useModelState";

function ClaudeRoleModelsHarness({
  initialEnv,
}: {
  initialEnv: Partial<Record<ClaudeModelEnvField, string>>;
}) {
  const form = useForm();
  const [env, setEnv] = useState<Partial<Record<ClaudeModelEnvField, string>>>(
    initialEnv,
  );

  return (
    <Form {...form}>
      <ClaudeRoleModels
        fields={{
          category: "third_party",
          isCopilotPreset: false,
          isCodexOauthPreset: false,
          isXaiOauthPreset: false,
          claudeModel: env.ANTHROPIC_MODEL ?? "",
          defaultHaikuModel: env.ANTHROPIC_DEFAULT_HAIKU_MODEL ?? "",
          defaultHaikuModelName: env.ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME ?? "",
          defaultSonnetModel: env.ANTHROPIC_DEFAULT_SONNET_MODEL ?? "",
          defaultSonnetModelName:
            env.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME ?? "",
          defaultOpusModel: env.ANTHROPIC_DEFAULT_OPUS_MODEL ?? "",
          defaultOpusModelName: env.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME ?? "",
          defaultFableModel: env.ANTHROPIC_DEFAULT_FABLE_MODEL ?? "",
          defaultFableModelName: env.ANTHROPIC_DEFAULT_FABLE_MODEL_NAME ?? "",
          subagentModel: env.CLAUDE_CODE_SUBAGENT_MODEL ?? "",
          onModelChange: (field, value) =>
            setEnv((prev) => ({ ...prev, [field]: value })),
          variant: "connections",
          modelSuggestions: [],
          directModeFormatNotice: undefined,
        }}
        modelFetch={{
          copilotModels: [],
          modelsLoading: false,
          codexOauthModels: [],
          codexOauthModelsLoading: false,
          xaiOauthModels: [],
          xaiOauthModelsLoading: false,
          fetchedModels: [],
          isFetchingModels: false,
          withSuggestions: (models) => models,
          modelFetchLoading: false,
          fetchUnavailable: false,
          handleModelFetchClick: vi.fn(),
        }}
      />
      <pre data-testid="claude-env">{JSON.stringify(env)}</pre>
    </Form>
  );
}

function CpaClaudeRoleModelsHarness({
  initialModel = "",
  initialEnv = {},
}: {
  initialModel?: string;
  initialEnv?: Record<string, string>;
}) {
  const [state, setState] = useState({
    model: initialModel,
    envModels: initialEnv,
  });

  return (
    <>
      <CpaClaudeRoleModels
        idPrefix="test-cpa"
        primaryModel={state.model}
        envModels={state.envModels}
        channelPrefix=""
        fetchedModels={[]}
        isLoadingModels={false}
        onUpdate={setState}
      />
      <pre data-testid="cpa-state">{JSON.stringify(state)}</pre>
    </>
  );
}

describe("Native Agent model display names toggle", () => {
  it("ClaudeRoleModels 勾选后固定原生模型名，且在单独/统一模式下修改实际请求模型均不覆盖", () => {
    render(
      <ClaudeRoleModelsHarness
        initialEnv={{
          ANTHROPIC_MODEL: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_FABLE_MODEL: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_FABLE_MODEL_NAME: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_OPUS_MODEL: "deepseek-v4-pro[1m]",
          ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_SONNET_MODEL: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "deepseek-v4-pro",
          ANTHROPIC_DEFAULT_HAIKU_MODEL: "deepseek-v4-flash",
          ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME: "deepseek-v4-flash",
        }}
      />,
    );

    const toggle = screen.getByRole("checkbox", {
      name: /useNativeDisplayNames|显示名称固定为 Agent 原生模型名/,
    });
    expect(toggle).not.toBeChecked();

    // 勾选固定原生名
    fireEvent.click(toggle);
    expect(toggle).toBeChecked();
    expect(screen.getByDisplayValue("Claude Fable")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Opus")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Sonnet")).toBeDisabled();
    expect(screen.getByDisplayValue("Claude Haiku")).toBeDisabled();

    // 修改 Opus 实际请求模型后，显示名称保持 Claude Opus
    const opusInput = document.getElementById(
      "claudeDefaultOpusModel",
    ) as HTMLInputElement;
    fireEvent.change(opusInput, { target: { value: "gpt-5.4" } });

    let saved = JSON.parse(screen.getByTestId("claude-env").textContent ?? "{}");
    expect(saved.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("gpt-5.4[1m]");
    expect(saved.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe("Claude Opus");

    // 切到统一模型并改主模型，显示名称仍保持原生名
    fireEvent.click(
      screen.getByRole("button", { name: /guidedModels\.unified|所有角色使用同一个模型/ }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: /guidedModels\.confirm|确认/ }),
    );
    const primaryInput = document.getElementById(
      "claudeModel",
    ) as HTMLInputElement;
    fireEvent.change(primaryInput, { target: { value: "kimi-k3" } });

    saved = JSON.parse(screen.getByTestId("claude-env").textContent ?? "{}");
    expect(saved.ANTHROPIC_MODEL).toBe("kimi-k3");
    expect(saved.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("kimi-k3");
    expect(saved.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe("Claude Opus");
    expect(saved.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME).toBe("Claude Sonnet");
    expect(saved.ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME).toBe("Claude Haiku");
    expect(saved.ANTHROPIC_DEFAULT_FABLE_MODEL_NAME).toBe("Claude Fable");

    // 切回按角色并取消勾选，显示名称恢复跟随实际请求模型并可编辑
    fireEvent.click(
      screen.getByRole("button", { name: /guidedModels\.separate|按角色分别设置/ }),
    );
    fireEvent.click(toggle);
    expect(toggle).not.toBeChecked();

    saved = JSON.parse(screen.getByTestId("claude-env").textContent ?? "{}");
    expect(saved.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe("kimi-k3");
    expect(screen.queryByDisplayValue("Claude Opus")).toBeNull();
  });

  it("ClaudeRoleModels 重新打开已保存原生显示名的配置时自动处于勾选状态", () => {
    render(
      <ClaudeRoleModelsHarness
        initialEnv={{
          ANTHROPIC_DEFAULT_FABLE_MODEL: "gpt-5.4",
          ANTHROPIC_DEFAULT_FABLE_MODEL_NAME: "Claude Fable",
          ANTHROPIC_DEFAULT_OPUS_MODEL: "gpt-5.4",
          ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "Claude Opus",
          ANTHROPIC_DEFAULT_SONNET_MODEL: "gpt-5.4",
          ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "Claude Sonnet",
          ANTHROPIC_DEFAULT_HAIKU_MODEL: "gpt-5.4-mini",
          ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME: "Claude Haiku",
        }}
      />,
    );

    const toggle = screen.getByRole("checkbox", {
      name: /useNativeDisplayNames|显示名称固定为 Agent 原生模型名/,
    });
    expect(toggle).toBeChecked();
    expect(screen.getByDisplayValue("Claude Opus")).toBeDisabled();
  });

  it("CpaClaudeRoleModels 勾选后锁定原生显示名且 buildUnifiedClaudeUpdate 保留原生名", () => {
    render(
      <CpaClaudeRoleModelsHarness
        initialModel="relay/deepseek-v4-pro"
        initialEnv={{
          ANTHROPIC_DEFAULT_FABLE_MODEL: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_FABLE_MODEL_NAME: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_OPUS_MODEL: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_SONNET_MODEL: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "relay/deepseek-v4-pro",
          ANTHROPIC_DEFAULT_HAIKU_MODEL: "relay/deepseek-v4-flash",
          ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME: "relay/deepseek-v4-flash",
        }}
      />,
    );

    const toggle = screen.getByRole("checkbox", {
      name: /useNativeDisplayNames|显示名称固定为 Agent 原生模型名/,
    });
    expect(toggle).not.toBeChecked();

    fireEvent.click(toggle);
    expect(toggle).toBeChecked();

    // 修改 Opus 实际请求模型不影响显示名
    const opusInput = document.getElementById(
      "test-cpa-ANTHROPIC_DEFAULT_OPUS_MODEL",
    ) as HTMLInputElement;
    fireEvent.change(opusInput, { target: { value: "team/gpt-5.4" } });

    const state = JSON.parse(screen.getByTestId("cpa-state").textContent ?? "{}");
    expect(state.envModels.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("team/gpt-5.4");
    expect(state.envModels.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe(
      "Claude Opus",
    );

    // 切换 CPA 渠道前缀 / 统一更新模型时同样保留原生显示名
    const unified = buildUnifiedClaudeUpdate("team/kimi-k3", state.envModels);
    expect(unified.model).toBe("team/kimi-k3");
    expect(unified.envModels.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe("team/kimi-k3");
    expect(unified.envModels.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe(
      "Claude Opus",
    );
    expect(unified.envModels.ANTHROPIC_DEFAULT_SONNET_MODEL_NAME).toBe(
      "Claude Sonnet",
    );
    expect(unified.envModels.ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME).toBe(
      "Claude Haiku",
    );
    expect(unified.envModels.ANTHROPIC_DEFAULT_FABLE_MODEL_NAME).toBe(
      "Claude Fable",
    );

    // 取消勾选后恢复跟随实际请求模型
    fireEvent.click(toggle);
    expect(toggle).not.toBeChecked();
    const afterUncheck = JSON.parse(
      screen.getByTestId("cpa-state").textContent ?? "{}",
    );
    expect(afterUncheck.envModels.ANTHROPIC_DEFAULT_OPUS_MODEL_NAME).toBe(
      "team/gpt-5.4",
    );
    expect(afterUncheck.envModels.ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME).toBe(
      "relay/deepseek-v4-flash",
    );
  });
});
