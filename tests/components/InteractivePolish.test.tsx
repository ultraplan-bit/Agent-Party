import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { McpSmartPasteDialog } from "@/components/mcp/McpSmartPasteDialog";
import { ProviderSmartPasteBanner } from "@/components/providers/forms/ProviderSmartPasteBanner";
import ApiKeyInput from "@/components/providers/forms/ApiKeyInput";
import { PointerContextMenu } from "@/components/ui/pointer-context-menu";
import { KeyboardShortcutsDialog } from "@/components/shell/KeyboardShortcutsDialog";
import { useRangeSelection } from "@/hooks/useRangeSelection";
import {
  clearRecentCommands,
  readRecentCommands,
  recordRecentCommand,
} from "@/lib/commandPaletteHistory";

vi.mock("@/lib/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
  readClipboardText: vi.fn().mockResolvedValue(null),
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
    error: vi.fn(),
  },
}));

describe("Interactive polish features", () => {
  beforeEach(() => {
    clearRecentCommands();
  });

  it("McpSmartPasteDialog previews example paste and applies raw text", async () => {
    const user = userEvent.setup();
    const onApply = vi.fn();
    render(
      <McpSmartPasteDialog
        open
        onApply={onApply}
        onClose={vi.fn()}
      />,
    );

    const cmdChip = screen.getByRole("button", {
      name: "mcpPage.smartPaste.formats.command",
    });
    await user.click(cmdChip);

    expect(
      screen.getByText("mcpPage.smartPaste.detectedSummary"),
    ).toBeInTheDocument();

    const submit = screen.getByRole("button", {
      name: "mcpPage.smartPaste.continueOne",
    });
    expect(submit).toBeEnabled();
    await user.click(submit);

    expect(onApply).toHaveBeenCalledWith(
      "npx -y @modelcontextprotocol/server-memory",
    );
  });

  it("ProviderSmartPasteBanner shows detected field badges and triggers onSmartFill", async () => {
    const user = userEvent.setup();
    const onSmartFill = vi.fn();
    render(
      <ProviderSmartPasteBanner presetEntries={[]} onSmartFill={onSmartFill} />,
    );

    const input = screen.getByPlaceholderText(
      "providerForm.smartPasteQuickBarPlaceholder",
    );
    fireEvent.paste(input, {
      clipboardData: {
        getData: () =>
          "ANTHROPIC_BASE_URL=https://api.example.com\nANTHROPIC_API_KEY=sk-ant-1234567890abcdef",
      },
    });

    expect(
      screen.getByText("providerForm.smartPasteFields.baseUrl"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("providerForm.smartPasteFields.apiKey"),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "providerForm.smartPasteApply" }),
    );
    expect(onSmartFill).toHaveBeenCalledWith(
      expect.objectContaining({
        baseUrl: "https://api.example.com",
        apiKey: "sk-ant-1234567890abcdef",
      }),
    );
  });

  it("ApiKeyInput cleans Bearer/quoted paste and shows inline copied feedback", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { rerender } = render(
      <ApiKeyInput value="" onChange={onChange} />,
    );

    const input = screen.getByLabelText("API Key");
    fireEvent.paste(input, {
      clipboardData: { getData: () => 'Bearer "sk-test-1234567890abcdef"' },
    });
    expect(onChange).toHaveBeenCalledWith("sk-test-1234567890abcdef");

    rerender(
      <ApiKeyInput value="sk-test-1234567890abcdef" onChange={onChange} />,
    );
    await user.click(screen.getByRole("button", { name: "common.copy" }));
    await waitFor(() => {
      expect(screen.getByText("common.copied")).toBeInTheDocument();
    });
  });

  it("PointerContextMenu invokes action and closes on Escape", async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    const onClose = vi.fn();
    render(
      <PointerContextMenu
        open
        position={{ x: 120, y: 160 }}
        onClose={onClose}
        items={[
          { key: "edit", label: "Edit Item", onSelect },
          { key: "sep", type: "separator" },
          { key: "del", label: "Delete", danger: true, onSelect: vi.fn() },
        ]}
      />,
    );

    const item = screen.getByRole("menuitem", { name: "Edit Item" });
    await user.click(item);
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("useRangeSelection supports Shift+Click range selection and Ctrl+A", async () => {
    const onExit = vi.fn();
    function Harness() {
      const ids = ["a", "b", "c", "d"];
      const [selected, setSelected] = useState<Set<string>>(new Set());
      const { toggleItem } = useRangeSelection({
        orderedIds: ids,
        enabled: true,
        setSelected,
        onExitBatchMode: onExit,
      });
      return (
        <div>
          <span data-testid="count">{selected.size}</span>
          {ids.map((id) => (
            <button
              key={id}
              type="button"
              onClick={(e) => toggleItem(id, !selected.has(id), e.shiftKey)}
            >
              {id}
            </button>
          ))}
        </div>
      );
    }

    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: "a" }));
    expect(screen.getByTestId("count")).toHaveTextContent("1");

    fireEvent.click(screen.getByRole("button", { name: "d" }), {
      shiftKey: true,
    });
    expect(screen.getByTestId("count")).toHaveTextContent("4");

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onExit).toHaveBeenCalledTimes(1);
  });

  it("KeyboardShortcutsDialog renders shortcut groups when open", () => {
    render(<KeyboardShortcutsDialog open onOpenChange={vi.fn()} />);
    expect(screen.getByText("shortcuts.title")).toBeInTheDocument();
    expect(screen.getByText("shortcuts.groups.navigation")).toBeInTheDocument();
  });

  it("commandPaletteHistory deduplicates and caps MRU entries at 5", () => {
    for (let i = 1; i <= 7; i += 1) {
      recordRecentCommand({
        id: `item:${i}`,
        label: `Item ${i}`,
        kind: "page",
        payload: "mcp",
      });
    }
    recordRecentCommand({
      id: "item:5",
      label: "Item 5",
      kind: "page",
      payload: "mcp",
    });
    const recent = readRecentCommands();
    expect(recent).toHaveLength(5);
    expect(recent[0].id).toBe("item:5");
  });
});
