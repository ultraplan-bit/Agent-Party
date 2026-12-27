import { fireEvent, screen } from "@testing-library/react";
import { renderWithQueryClient as render } from "../utils/testQueryClient";
import userEvent from "@testing-library/user-event";
import { parse as parseToml } from "smol-toml";
import { describe, expect, it, vi } from "vitest";
import { GrokBuildProviderForm } from "@/components/providers/forms/GrokBuildProviderForm";
import {
  PresetStepContext,
  type PresetStepState,
} from "@/components/providers/forms/presetStep";
import type { ReusableProviderItem } from "@/components/providers/forms/helpers/providerReuse";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="raw-config"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

describe("GrokBuildProviderForm", () => {
  const getNativeOptionsTrigger = () =>
    screen
      .getAllByRole("button", { name: /Grok Build model options/ })
      .find((button) => !button.hasAttribute("aria-haspopup"))!;

  it("reuses another Agent connection and saves the imported credentials", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const host = document.createElement("div");
    document.body.append(host);
    const reusableProvider: ReusableProviderItem = {
      sourceApp: "claude",
      providerId: "shared-relay",
      name: "Shared Relay",
      baseUrl: "https://relay.example.com/v1",
      apiKey: "shared-secret",
      websiteUrl: "https://relay.example.com",
    };
    const step: PresetStepState = {
      appId: "grokbuild",
      step: "pick",
      setStep: vi.fn(),
      host,
      registerSelector: () => () => undefined,
      reusableProviders: [reusableProvider],
    };
    const { container, unmount } = render(
      <PresetStepContext.Provider value={step}>
        <GrokBuildProviderForm
          submitLabel="Save"
          onSubmit={onSubmit}
          onCancel={() => {}}
        />
      </PresetStepContext.Provider>,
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
    expect(
      container.querySelector<HTMLInputElement>("#codexBaseUrl"),
    ).toHaveValue("https://relay.example.com/v1");
    expect(screen.getByLabelText("API Key")).toHaveValue("shared-secret");

    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onSubmit).toHaveBeenCalledOnce();
    const settings = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    const config = parseToml(settings.config) as any;
    expect(config.model[config.models.default]).toMatchObject({
      base_url: "https://relay.example.com/v1",
      api_key: "shared-secret",
      name: "Shared Relay",
    });

    unmount();
    host.remove();
  });

  it("offers official login after removing third-party presets", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    // 国产官方直连（cn_official）不在 Grok Build 预设列表里
    expect(screen.queryByRole("button", { name: /BytePlus/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Kimi/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /PatewayAI/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /88API/ })).toBeNull();
    expect(
      screen.queryByRole("button", {
        name: /providerPreset\.group\.thirdparty/,
      }),
    ).toBeNull();

    await user.click(screen.getByRole("button", { name: "Grok Official" }));

    const baseUrlInput =
      container.querySelector<HTMLInputElement>("#codexBaseUrl");
    const nameInput =
      container.querySelector<HTMLInputElement>('input[name="name"]');
    expect(baseUrlInput).toBeNull();
    expect(nameInput?.value).toBe("Grok Official");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onSubmit).toHaveBeenCalledOnce();
    expect(onSubmit.mock.calls[0][0].presetCategory).toBe("official");
    expect(JSON.parse(onSubmit.mock.calls[0][0].settingsConfig)).toEqual({
      config: "",
    });
  });

  it("keeps existing third-party providers editable", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const configToml = `[models]
default = "grok-4.7"

[model."grok-4.7"]
model = "grok-4.7"
base_url = "https://88api.ai/v1"
name = "88API"
api_key = "existing-key"
api_backend = "responses"
context_window = 500000
`;
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        providerId="existing-88api"
        initialData={{
          name: "88API",
          category: "third_party",
          websiteUrl: "https://88api.ai",
          settingsConfig: { config: configToml },
          meta: { apiFormat: "openai_responses" },
        }}
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    const websiteInput = container.querySelector<HTMLInputElement>(
      'input[name="websiteUrl"]',
    );
    expect(websiteInput?.value).toBe("https://88api.ai");
    expect(screen.getByRole("link", { name: /API Key/ })).toHaveAttribute(
      "href",
      "https://88api.ai",
    );
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "updated-key" },
    });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onSubmit).toHaveBeenCalledOnce();
    const submitted = onSubmit.mock.calls[0][0];
    expect(submitted.presetCategory).toBe("third_party");
    const settings = JSON.parse(submitted.settingsConfig);
    const config = parseToml(settings.config) as any;
    expect(config.model[config.models.default]).toMatchObject({
      model: "grok-4.7",
      base_url: "https://88api.ai/v1",
      name: "88API",
      api_key: "updated-key",
      api_backend: "responses",
      context_window: 500000,
    });
  });

  it("submits a complete config.toml payload with Grok defaults", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    const nameInput =
      container.querySelector<HTMLInputElement>('input[name="name"]');
    const baseUrlInput =
      container.querySelector<HTMLInputElement>("#codexBaseUrl");
    expect(nameInput).not.toBeNull();
    expect(baseUrlInput).not.toBeNull();

    fireEvent.change(nameInput!, { target: { value: "Example Relay" } });
    fireEvent.change(baseUrlInput!, {
      target: { value: "https://relay.example.com/v1" },
    });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "secret-key" },
    });
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    const submitted = onSubmit.mock.calls[0][0];
    expect(submitted.icon).toBe("");
    const settings = JSON.parse(submitted.settingsConfig);
    const config = parseToml(settings.config) as any;

    expect(config.models.default).toBe("grok-4.7");
    expect(config.model["grok-4.7"]).toEqual({
      model: "grok-4.7",
      base_url: "https://relay.example.com/v1",
      name: "Example Relay",
      api_key: "secret-key",
      context_window: 500000,
    });
  });

  it("uses the Codex-style advanced section without redundant Grok fields", () => {
    const { container } = render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
      />,
    );

    expect(container.querySelector("#grokbuild-profile")).toBeNull();
    expect(getNativeOptionsTrigger()).toBeInTheDocument();
    expect(screen.getByText("高级选项")).toBeInTheDocument();
    expect(container.querySelector("#grokbuild-context-window")).toHaveValue(
      500000,
    );
    // 直连表单不再展示旧本地代理的「上游格式」控件，高级选项保留计费倍率。
    expect(screen.queryByText("上游格式")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /高级选项/ }));
    expect(screen.queryByText("上游格式")).toBeNull();
    expect(document.getElementById("codex-billing-multiplier")).not.toBeNull();
  });

  it("preserves the native Chat Completions backend on save", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const configToml = `[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "grok-4.5"
base_url = "https://relay.example.com/v1"
name = "Chat Relay"
api_key = "secret-key"
api_backend = "chat_completions"
context_window = 500000
`;
    render(
      <GrokBuildProviderForm
        providerId="chat-relay"
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
        initialData={{
          name: "Chat Relay",
          category: "custom",
          settingsConfig: { config: configToml },
          meta: { apiFormat: "openai_chat" },
        }}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    const submitted = onSubmit.mock.calls[0][0];
    const settings = JSON.parse(submitted.settingsConfig);
    const config = parseToml(settings.config) as any;
    expect(submitted.meta.apiFormat).toBe("openai_chat");
    const selected = config.model[config.models.default];
    expect(selected.api_backend).toBeUndefined();
    expect(selected.model).toBe("grok-4.5");
    expect(selected.base_url).toBe("https://relay.example.com/v1");
  });

  it("edits the Grok-native backend, env key, output cap and reasoning menu", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const configToml = `[models]
default = "relay"

[model.relay]
model = "upstream-model"
base_url = "https://relay.example.com/v1"
name = "Relay"
api_key = "secret-key"
api_backend = "responses"
context_window = 200000
`;
    render(
      <GrokBuildProviderForm
        providerId="grok-native-fields"
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
        initialData={{
          name: "Relay",
          category: "custom",
          settingsConfig: { config: configToml },
        }}
      />,
    );

    await user.click(getNativeOptionsTrigger());
    await user.click(screen.getByRole("combobox", { name: "api_backend" }));
    await user.click(await screen.findByRole("option", { name: "messages" }));
    fireEvent.change(screen.getByLabelText("env_key"), {
      target: { value: "PRIMARY_KEY, FALLBACK_KEY" },
    });
    fireEvent.change(screen.getByLabelText("max_completion_tokens"), {
      target: { value: "8192" },
    });
    await user.click(screen.getByRole("button", { name: "Add option" }));
    fireEvent.change(document.getElementById("grok-reasoning-id-0")!, {
      target: { value: "deep" },
    });
    fireEvent.change(document.getElementById("grok-reasoning-label-0")!, {
      target: { value: "Deep" },
    });

    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(onSubmit).toHaveBeenCalledOnce();
    const settings = JSON.parse(onSubmit.mock.calls[0][0].settingsConfig);
    const submitted = parseToml(settings.config) as any;
    expect(submitted.model.relay).toMatchObject({
      api_backend: "messages",
      env_key: ["PRIMARY_KEY", "FALLBACK_KEY"],
      max_completion_tokens: 8192,
      reasoning_efforts: [
        { id: "deep", value: "high", label: "Deep", default: false },
      ],
    });
  });

  it("renders localized validation feedback for malformed TOML", async () => {
    const onSubmit = vi.fn();
    render(
      <GrokBuildProviderForm
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    fireEvent.change(screen.getByLabelText("raw-config"), {
      target: { value: "[models" },
    });

    expect(screen.getByText(/Invalid config\.toml:/)).toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("loads edit-mode values and does not resubmit stale custom endpoints", async () => {
    const user = userEvent.setup();
    const onSubmit = vi.fn();
    const config = `[models]
default = "existing-profile"

[model."existing-profile"]
model = "grok-upstream"
base_url = "https://existing.example.com/v1"
name = "Existing Relay"
api_key = "existing-key"
api_backend = "responses"
context_window = 250000
`;
    const { container } = render(
      <GrokBuildProviderForm
        providerId="existing-provider"
        submitLabel="Save"
        onSubmit={onSubmit}
        onCancel={() => {}}
        initialData={{
          name: "Existing Relay",
          settingsConfig: { config },
          meta: {
            custom_endpoints: {
              "https://deleted.example.com/v1": {
                url: "https://deleted.example.com/v1",
                addedAt: 1,
              },
            },
          },
        }}
      />,
    );

    expect(container.querySelector("#grokbuild-profile")).toBeNull();
    expect(
      container.querySelector<HTMLInputElement>("#codexDefaultModel")?.value,
    ).toBe("grok-upstream");
    expect(
      container.querySelector<HTMLInputElement>("#codexBaseUrl")?.value,
    ).toBe("https://existing.example.com/v1");

    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit.mock.calls[0][0].meta.custom_endpoints).toBeUndefined();
  });

  // #6427 复用 Codex 表单时把 Codex 专属文案原样带进了 Grok Build 表单。
  // 按 appId 分流后，Grok 表单不得再出现 Codex 字样或不适用条款（模型映射）。
  it("uses Grok-specific copy for the model field and collapsed advanced section", async () => {
    const user = userEvent.setup();
    const configToml = `[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "grok-4.5"
base_url = "https://relay.example.com/v1"
name = "Chat Relay"
api_key = "secret-key"
api_backend = "chat_completions"
context_window = 500000
`;
    const { container } = render(
      <GrokBuildProviderForm
        providerId="chat-relay"
        submitLabel="Save"
        onSubmit={() => {}}
        onCancel={() => {}}
        initialData={{
          name: "Chat Relay",
          category: "custom",
          settingsConfig: { config: configToml },
          meta: { apiFormat: "openai_chat" },
        }}
      />,
    );

    const modelInput =
      container.querySelector<HTMLInputElement>("#codexDefaultModel");
    expect(modelInput?.placeholder).toBe("例如: grok-4.7");
    expect(screen.getByText(/Grok Build 默认请求的模型/)).toBeInTheDocument();
    expect(screen.queryByText(/Codex 默认请求的模型/)).toBeNull();
    // Grok 没有模型映射目录，不应出现"映射第一行"条款
    expect(screen.queryByText(/映射第一行/)).toBeNull();

    // 高级区默认折叠，不再显示旧本地代理的思考能力转换/自定义 UA/最大输出 tokens 控件
    expect(screen.queryByText(/思考能力与自定义 User-Agent/)).toBeNull();

    await user.click(screen.getByRole("button", { name: /高级选项/ }));
    expect(screen.queryByText("上游格式")).toBeNull();
    expect(
      screen.queryByText(/把请求中的 reasoning effort 转成上游 Chat 参数/),
    ).toBeNull();
    expect(document.getElementById("codex-billing-multiplier")).not.toBeNull();
  });
});
