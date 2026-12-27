import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { CodexProviderAdvancedFields } from "@/components/providers/forms/codex/CodexProviderAdvancedFields";
import { CodexConfigSection } from "@/components/providers/forms/CodexConfigSections";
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

    fireEvent.click(
      screen.getByRole("button", { name: /Provider request options/ }),
    );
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
    fireEvent.click(
      screen.getByRole("button", { name: /Provider request options/ }),
    );
    fireEvent.change(screen.getByRole("textbox", { name: "name" }), {
      target: { value: "OpenAI" },
    });
    expect(
      readCodexProviderConfigFields(
        onConfigChange.mock.calls.at(-1)?.[0] as string,
      ).name,
    ).toBe("OpenAI");
  });

  it("does not show provider request options for the built-in OpenAI route", () => {
    render(
      <CodexProviderAdvancedFields
        configText={'model_provider = "openai"\n'}
        onConfigChange={() => {}}
      />,
    );
    expect(
      screen.queryByRole("button", { name: /Provider request options/ }),
    ).not.toBeInTheDocument();
  });

  it("shows the structured fields in a provider config section", () => {
    render(
      <CodexConfigSection
        value={`model_provider = "custom"\n\n[model_providers.custom]\nname = "Example"\n`}
        onChange={() => {}}
      />,
    );
    expect(
      screen.getByRole("button", { name: /Provider request options/ }),
    ).toBeInTheDocument();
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
      screen.queryByRole("button", { name: /Provider request options/ }),
    ).not.toBeInTheDocument();
  });
});
