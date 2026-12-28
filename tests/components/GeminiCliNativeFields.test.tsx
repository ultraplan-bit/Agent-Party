import { fireEvent, render, screen } from "@testing-library/react";
import { useForm } from "react-hook-form";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import {
  GeminiCliNativeFields,
  validateGeminiCliNativeConfig,
} from "@/components/providers/forms/gemini/GeminiCliNativeFields";
import { ProviderConfigEditors } from "@/components/providers/forms/ProviderConfigEditors";
import { Form } from "@/components/ui/form";
import type { ProviderFormData } from "@/lib/schemas/provider";
import { hasGeminiCliCredentialReference } from "@/utils/geminiCliConfig";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="raw-gemini-json"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

describe("Gemini CLI native fields", () => {
  it("edits Vertex auth, env references and a custom model alias while preserving unknown settings", () => {
    let current = {
      env: "GEMINI_API_KEY=key\nOTHER_SETTING=keep",
      config: JSON.stringify({
        ui: { theme: "dark" },
        security: { auth: { selectedType: "gemini-api-key", keepAuth: true } },
      }),
    };
    function Harness() {
      const [state, setState] = useState(current);
      current = state;
      return (
        <GeminiCliNativeFields
          envValue={state.env}
          onEnvChange={(env) => setState((prev) => ({ ...prev, env }))}
          configValue={state.config}
          onConfigChange={(config) => setState((prev) => ({ ...prev, config }))}
        />
      );
    }
    const view = render(<Harness />);

    expect(
      screen.getByRole("button", { name: "security.auth.selectedType" }),
    ).toHaveAttribute("aria-describedby");
    expect(
      screen.getByRole("button", { name: "GOOGLE_CLOUD_PROJECT" }),
    ).toHaveAttribute("aria-describedby");

    fireEvent.click(
      screen.getByRole("combobox", { name: "security.auth.selectedType" }),
    );
    fireEvent.click(screen.getByRole("option", { name: "vertex-ai" }));
    fireEvent.change(
      screen.getByLabelText("GOOGLE_CLOUD_PROJECT", { selector: "input" }),
      { target: { value: "example-project" } },
    );
    fireEvent.change(
      screen.getByLabelText("GOOGLE_CLOUD_LOCATION", { selector: "input" }),
      { target: { value: "us-central1" } },
    );
    fireEvent.change(
      screen.getByLabelText("GOOGLE_APPLICATION_CREDENTIALS", {
        selector: "input",
      }),
      { target: { value: "/credentials/account.json" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect(screen.getByRole("button", { name: "alias" })).toHaveAttribute(
      "aria-describedby",
    );
    expect(screen.getByRole("button", { name: "extends" })).toHaveAttribute(
      "aria-describedby",
    );
    expect(
      screen.getByRole("button", { name: "modelConfig.model" }),
    ).toHaveAttribute("aria-describedby");
    fireEvent.change(document.getElementById("gemini-alias-extends-0")!, {
      target: { value: "chat-base" },
    });
    fireEvent.change(document.getElementById("gemini-alias-model-0")!, {
      target: { value: "gemini-2.5-pro" },
    });

    const parsed = JSON.parse(current.config);
    expect(parsed.ui.theme).toBe("dark");
    expect(parsed.security.auth).toEqual({
      selectedType: "vertex-ai",
      keepAuth: true,
    });
    expect(parsed.modelConfigs.customAliases["custom-model-1"]).toEqual({
      modelConfig: { model: "gemini-2.5-pro" },
      extends: "chat-base",
    });
    expect(current.env).toContain("OTHER_SETTING=keep");
    expect(current.env).toContain("GOOGLE_CLOUD_PROJECT=example-project");
    expect(current.env).toContain(
      "GOOGLE_APPLICATION_CREDENTIALS=/credentials/account.json",
    );
    expect(validateGeminiCliNativeConfig(current.config)).toBeUndefined();
    view.unmount();
  });

  it("validates selected auth and custom alias schema", () => {
    expect(
      validateGeminiCliNativeConfig(
        JSON.stringify({
          security: { auth: { selectedType: "vertex-ai" } },
          modelConfigs: {
            customAliases: {
              custom: {
                extends: "chat-base",
                modelConfig: { model: "gemini-2.5-pro" },
              },
            },
          },
        }),
      ),
    ).toBeUndefined();
    expect(
      validateGeminiCliNativeConfig(
        JSON.stringify({
          security: { auth: { selectedType: "unknown-auth" } },
        }),
      ),
    ).toContain("selectedType");
    expect(
      validateGeminiCliNativeConfig(
        JSON.stringify({
          modelConfigs: { customAliases: { bad: { extends: 4 } } },
        }),
      ),
    ).toContain("extends");
  });

  it("recognizes Gemini CLI keyless auth and env credential references", () => {
    expect(
      hasGeminiCliCredentialReference(
        "GOOGLE_CLOUD_PROJECT=example\nGOOGLE_CLOUD_LOCATION=us-central1",
        JSON.stringify({
          security: { auth: { selectedType: "vertex-ai" } },
        }),
      ),
    ).toBe(true);
    expect(
      hasGeminiCliCredentialReference(
        "GOOGLE_APPLICATION_CREDENTIALS=/credentials/account.json",
        "{}",
      ),
    ).toBe(true);
    expect(
      hasGeminiCliCredentialReference(
        "GOOGLE_CLOUD_PROJECT=example\nGOOGLE_CLOUD_LOCATION=us-central1",
        "{}",
      ),
    ).toBe(false);
  });

  it("is mounted for Gemini CLI and absent from the shared AGY settings editor", () => {
    function Harness({ appId }: { appId: "gemini" | "agy" }) {
      const form = useForm<ProviderFormData>({
        defaultValues: {
          settingsConfig: JSON.stringify({ env: {}, config: {} }),
        },
      });
      return (
        <Form {...form}>
          <ProviderConfigEditors
            form={form}
            appId={appId}
            category="custom"
            connectionsOnly={false}
            useStackLayout={false}
            codexEditor={{
              codexAuth: "{}",
              codexConfig: "",
              setCodexAuth: () => {},
              handleCodexConfigChange: () => {},
              codexAuthError: "",
              codexConfigError: "",
            }}
            geminiEditor={{
              geminiEnv: "",
              geminiConfig: "{}",
              handleGeminiEnvChange: () => {},
              handleGeminiConfigChange: () => {},
              envError: "",
              geminiConfigError: "",
            }}
            isDarkMode={false}
            isProxyTakeover={false}
            setConnectionConfigValid={() => {}}
            handleSettingsConfigChange={() => {}}
            isNativeOpencode={false}
            omoDraft={{ mergedOmoJsonPreview: "{}" }}
            openclawForm={{ syncOpenclawUserAgentFromConfig: () => {} }}
          />
        </Form>
      );
    }

    const { rerender } = render(<Harness appId="gemini" />);
    fireEvent.click(
      screen.getByRole("button", { name: /providerForm.rawConfigToggle/ }),
    );
    expect(screen.getByText("Gemini CLI settings")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Gemini CLI settings" }),
    ).toHaveAttribute("aria-describedby");
    expect(
      document.querySelector(".rounded-panel.bg-surface.shadow-v7-card"),
    ).toBeInTheDocument();
    rerender(<Harness appId="agy" />);
    expect(screen.queryByText("Gemini CLI settings")).not.toBeInTheDocument();
    expect(
      screen.getByText("provider.form.agy.configJson"),
    ).toBeInTheDocument();
  });
});
