import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CodexProviderAdvancedFields } from "@/components/providers/forms/codex/CodexProviderAdvancedFields";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
import { GrokBuildNativeFields } from "@/components/providers/forms/grok/GrokBuildNativeFields";
import { readCodexProviderConfigFields } from "@/utils/codexConfigUtils";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="mock-codex-config"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const getProviderOptionsTrigger = (expanded: boolean) => {
  const trigger = screen
    .getAllByRole("button", { name: /Provider request options/ })
    .find(
      (button) =>
        !button.hasAttribute("aria-haspopup") &&
        button.getAttribute("aria-expanded") === String(expanded),
    );
  if (!trigger) throw new Error("Provider options trigger not found");
  return trigger;
};

describe("Codex provider advanced fields", () => {
  it("edits a provider-scoped environment key and preserves raw TOML comments", () => {
    const onConfigChange = vi.fn();
    const config = `# Keep this comment\nmodel_provider = "custom"\n\n[model_providers.custom]\nname = "Example"\nwire_api = "responses"\n`;
    render(
      <CodexProviderAdvancedFields
        configText={config}
        onConfigChange={onConfigChange}
      />,
    );

    fireEvent.click(getProviderOptionsTrigger(false));
    fireEvent.change(screen.getByRole("textbox", { name: "env_key" }), {
      target: { value: "AGENT_PARTY_CODEX_KEY" },
    });

    const updated = onConfigChange.mock.calls.at(-1)?.[0] as string;
    expect(readCodexProviderConfigFields(updated).env_key).toBe(
      "AGENT_PARTY_CODEX_KEY",
    );
    expect(updated).toContain("# Keep this comment");
    expect(updated).toContain('name = "Example"');
  });

  it("edits the native provider name separately from the card display name", () => {
    const onConfigChange = vi.fn();
    render(
      <CodexProviderAdvancedFields
        configText={`model_provider = "custom"\n\n[model_providers.custom]\nname = "Native Name"\n`}
        onConfigChange={onConfigChange}
      />,
    );
    fireEvent.click(getProviderOptionsTrigger(false));
    fireEvent.change(screen.getByRole("textbox", { name: "name" }), {
      target: { value: "OpenAI" },
    });
    expect(
      readCodexProviderConfigFields(
        onConfigChange.mock.calls.at(-1)?.[0] as string,
      ).name,
    ).toBe("OpenAI");
  });

  it("shows field-specific help for Codex provider request options", () => {
    render(
      <CodexProviderAdvancedFields
        configText={`model_provider = "custom"\n\n[model_providers.custom]\n`}
        onConfigChange={() => {}}
      />,
    );
    fireEvent.click(getProviderOptionsTrigger(false));

    for (const label of [
      "name",
      "wire_api",
      "env_key",
      "requires_openai_auth",
      "request_max_retries",
    ]) {
      expect(screen.getByRole("button", { name: label })).toHaveAttribute(
        "aria-describedby",
      );
    }
  });

  it("does not show provider request options for the built-in OpenAI route", () => {
    render(
      <CodexProviderAdvancedFields
        configText={'model_provider = "openai"\n'}
        onConfigChange={() => {}}
      />,
    );
    expect(
      screen
        .queryAllByRole("button", { name: /Provider request options/ })
        .filter((button) => !button.hasAttribute("aria-haspopup")),
    ).toHaveLength(0);
  });

  it("shows the structured fields in a provider config section", () => {
    render(
      <CodexConfigSection
        value={`model_provider = "custom"\n\n[model_providers.custom]\nname = "Example"\n`}
        onChange={() => {}}
      />,
    );
    expect(getProviderOptionsTrigger(false)).toBeInTheDocument();
  });

  it("keeps project profile config outside the provider request editor", () => {
    render(
      <CodexConfigSection
        context="profile"
        value={'model_provider = "custom"\n'}
        onChange={() => {}}
      />,
    );
    expect(
      screen
        .queryAllByRole("button", { name: /Provider request options/ })
        .filter((button) => !button.hasAttribute("aria-haspopup")),
    ).toHaveLength(0);
  });

  it("uses the themed surface and exposes its scope hint while collapsed", () => {
    const { container } = render(
      <CodexProviderAdvancedFields
        configText={`model_provider = "custom"\n\n[model_providers.custom]\n`}
        onConfigChange={() => {}}
      />,
    );

    expect(getProviderOptionsTrigger(false)).toBeInTheDocument();
    expect(
      screen
        .getAllByRole("button", { name: /Provider request options/ })
        .some((button) => button.hasAttribute("aria-describedby")),
    ).toBe(true);
    expect(
      container.querySelector(".rounded-panel.bg-surface.shadow-v7-card"),
    ).toBeInTheDocument();
  });

  it("uses the themed surface and exposes the model-options hint for Grok Build", () => {
    const { container } = render(
      <GrokBuildNativeFields configText="" onConfigChange={() => {}} />,
    );
    const buttons = screen.getAllByRole("button", {
      name: /Grok Build model options/,
    });

    expect(
      buttons.some(
        (button) =>
          !button.hasAttribute("aria-haspopup") &&
          button.getAttribute("aria-expanded") === "false",
      ),
    ).toBe(true);
    expect(
      buttons.some((button) => button.hasAttribute("aria-describedby")),
    ).toBe(true);
    expect(
      container.querySelector(".rounded-panel.bg-surface.shadow-v7-card"),
    ).toBeInTheDocument();
  });
});
