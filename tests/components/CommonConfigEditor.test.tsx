import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  CommonConfigEditor,
  applyClaudeCompatToggle,
  readClaudeCompatToggles,
} from "@/components/providers/forms/CommonConfigEditor";
import type { ProviderEditorInactiveField } from "@/lib/api/providers";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="settings-json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

function renderEditor(
  value: string,
  onChange = vi.fn(),
  inactiveFields: ProviderEditorInactiveField[] = [],
  context: "provider" | "profile" = "profile",
) {
  render(
    <CommonConfigEditor
      context={context}
      value={value}
      onChange={onChange}
      inactiveFields={inactiveFields}
    />,
  );
  return onChange;
}

const hideAttributionCheckbox = () =>
  screen.getByRole("checkbox", { name: "claudeConfig.hideAttribution" });

describe("CommonConfigEditor hide attribution toggle (profile context)", () => {
  it("requires sessionUrl=false to treat attribution as hidden", () => {
    renderEditor(
      JSON.stringify({ attribution: { commit: "", pr: "" } }, null, 2),
    );

    expect(hideAttributionCheckbox()).not.toBeChecked();
  });

  it("disables commit, PR, and session URL attribution", () => {
    const onChange = renderEditor("{}");

    fireEvent.click(hideAttributionCheckbox());

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({
      attribution: {
        commit: "",
        pr: "",
        sessionUrl: false,
      },
    });
  });

  it("hides quick toggles in provider context (moved to App Settings and Advanced/Compat)", () => {
    renderEditor("{}", vi.fn(), [], "provider");
    expect(
      screen.queryByRole("checkbox", { name: "claudeConfig.hideAttribution" }),
    ).not.toBeInTheDocument();
  });
});

describe("CommonConfigEditor inactive row fields", () => {
  const timeout: ProviderEditorInactiveField = {
    path: ["env", "API_TIMEOUT_MS"],
    value: "3000000",
  };

  it("offers row fields that never reach live and adds one on click", () => {
    const onChange = renderEditor(
      JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://a.example" } }),
      vi.fn(),
      [timeout],
      "provider",
    );

    fireEvent.click(
      screen.getByRole("button", { name: /env\.API_TIMEOUT_MS/ }),
    );

    expect(JSON.parse(onChange.mock.calls[0][0])).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://a.example",
        API_TIMEOUT_MS: "3000000",
      },
    });
  });

  it("hides a field once the JSON already carries its value", () => {
    renderEditor(
      JSON.stringify({ env: { API_TIMEOUT_MS: "3000000" } }),
      vi.fn(),
      [timeout],
      "provider",
    );

    expect(
      screen.queryByRole("button", { name: /env\.API_TIMEOUT_MS/ }),
    ).not.toBeInTheDocument();
  });
});

describe("Claude compat toggle helpers", () => {
  it("reads CLAUDE_CODE_AUTO_MODE_SERVER=0 as checked", () => {
    const state = readClaudeCompatToggles(
      JSON.stringify({ env: { CLAUDE_CODE_AUTO_MODE_SERVER: "0" } }),
    );
    expect(state.disableAutoModeServer).toBe(true);
  });

  it("writes and removes the env key", () => {
    const updated = applyClaudeCompatToggle(
      JSON.stringify({ env: { ANTHROPIC_BASE_URL: "https://gw.example" } }),
      "disableAutoModeServer",
      true,
    );
    expect(JSON.parse(updated!)).toEqual({
      env: {
        ANTHROPIC_BASE_URL: "https://gw.example",
        CLAUDE_CODE_AUTO_MODE_SERVER: "0",
      },
    });
  });

  it("drops an emptied env when unchecked", () => {
    const updated = applyClaudeCompatToggle(
      JSON.stringify({ env: { CLAUDE_CODE_AUTO_MODE_SERVER: "0" } }),
      "disableAutoModeServer",
      false,
    );
    expect(JSON.parse(updated!)).toEqual({});
  });
});

describe("CommonConfigEditor quick toggle help (profile context)", () => {
  it("gives global preference toggles a help button that does not toggle them", () => {
    const onChange = renderEditor("{}");

    for (const key of ["hideAttribution", "disableAutoUpgrade"]) {
      const help = screen.getByRole("button", { name: `claudeConfig.${key}` });
      expect(help).toHaveAccessibleDescription(`claudeConfig.${key}Help`);
      fireEvent.click(help);
      expect(
        screen.getByRole("checkbox", { name: `claudeConfig.${key}` }),
      ).not.toBeChecked();
    }
    expect(onChange).not.toHaveBeenCalled();
  });
});
