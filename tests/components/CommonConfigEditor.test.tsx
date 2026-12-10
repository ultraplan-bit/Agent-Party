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

describe("CommonConfigEditor profile context", () => {
  it("keeps native behavior editable in JSON without Agent-wide preference toggles", () => {
    const onChange = renderEditor("{}");
    const editor = screen.getByRole("textbox", {
      name: "settings-json-editor",
    });

    expect(
      screen.queryByRole("checkbox", { name: "claudeConfig.hideAttribution" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", {
        name: "claudeConfig.disableAutoUpgrade",
      }),
    ).not.toBeInTheDocument();

    fireEvent.change(editor, {
      target: { value: JSON.stringify({ permissions: { allow: ["Read"] } }) },
    });
    expect(onChange).toHaveBeenCalledWith(
      JSON.stringify({ permissions: { allow: ["Read"] } }),
    );
  });

  it("keeps Agent-wide preference toggles out of provider configuration too", () => {
    renderEditor("{}", vi.fn(), [], "provider");
    expect(
      screen.queryByRole("checkbox", { name: "claudeConfig.hideAttribution" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", {
        name: "claudeConfig.disableAutoUpgrade",
      }),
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
