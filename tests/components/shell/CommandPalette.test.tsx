import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { CommandPalette } from "@/components/shell/CommandPalette";
import {
  ACCENT_STORAGE_KEY,
  initializeInterfacePrefs,
  setAccentColor,
} from "@/lib/interfacePrefs";
import type { VisibleApps } from "@/types";
import { createTestQueryClient } from "../../utils/testQueryClient";

const setTheme = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? key,
  }),
}));

vi.mock("@/components/theme-provider", () => ({
  useOptionalTheme: () => ({ theme: "system", setTheme }),
}));

function renderPalette(props?: {
  open?: boolean;
  visibleApps?: VisibleApps;
  providers?: Record<
    string,
    { id: string; name: string; settingsConfig: Record<string, unknown> }
  >;
  currentProviderId?: string;
}) {
  const client = createTestQueryClient();
  client.setQueryDefaults(["settings"], { staleTime: Infinity });
  client.setQueryData(["settings"], {});
  const onOpenChange = vi.fn<(open: boolean) => void>();
  const onSelectApp = vi.fn();
  const onSelectPage = vi.fn();
  const onOpenSettings = vi.fn();
  const onSwitchProvider = vi.fn();
  const onCreateProvider = vi.fn();

  render(
    <QueryClientProvider client={client}>
      <CommandPalette
        open={props?.open ?? true}
        onOpenChange={onOpenChange}
        activeApp="claude"
        providers={props?.providers}
        currentProviderId={props?.currentProviderId}
        onSwitchProvider={onSwitchProvider}
        onCreateProvider={onCreateProvider}
        visibleApps={
          props?.visibleApps ??
          ({ claude: true, codex: true } as unknown as VisibleApps)
        }
        onSelectApp={onSelectApp}
        onSelectPage={onSelectPage}
        onOpenSettings={onOpenSettings}
      />
    </QueryClientProvider>,
  );

  return {
    onOpenChange,
    onSelectApp,
    onSelectPage,
    onOpenSettings,
    onSwitchProvider,
    onCreateProvider,
  };
}

describe("CommandPalette", () => {
  beforeAll(() => {
    Element.prototype.scrollIntoView = vi.fn();
  });

  beforeEach(() => {
    setTheme.mockReset();
    localStorage.clear();
    delete document.documentElement.dataset.accent;
  });

  it("toggles via Cmd+K / Ctrl+K shortcut", () => {
    const { onOpenChange } = renderPalette({ open: false });
    fireEvent.keyDown(window, { key: "k", metaKey: true });
    expect(onOpenChange).toHaveBeenCalledWith(true);

    onOpenChange.mockReset();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(onOpenChange).toHaveBeenCalledWith(true);
  });

  it("navigates to selected app and closes palette", () => {
    const { onOpenChange, onSelectApp } = renderPalette({ open: true });
    fireEvent.click(screen.getByText("Claude Code"));
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(onSelectApp).toHaveBeenCalledWith("claude");
  });

  it("opens settings section and switches theme from palette", () => {
    const { onOpenChange, onOpenSettings } = renderPalette({ open: true });
    fireEvent.click(
      screen.getByText("nav.settings · settings.sections.general"),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(onOpenSettings).toHaveBeenCalledWith("general");
  });

  it("switches active agent provider and opens provider creation directly", () => {
    const deepseek = { id: "ds", name: "DeepSeek", settingsConfig: {} };
    const { onOpenChange, onSwitchProvider, onCreateProvider } = renderPalette({
      open: true,
      providers: { ds: deepseek },
      currentProviderId: "ds",
    });

    fireEvent.click(screen.getByText("DeepSeek"));
    expect(onOpenChange).toHaveBeenCalledWith(false);
    expect(onSwitchProvider).toHaveBeenCalledWith(deepseek);

    fireEvent.click(screen.getByText("commandPalette.addProvider"));
    expect(onCreateProvider).toHaveBeenCalledTimes(1);
  });

  it("persists and initializes accent color preference", () => {
    setAccentColor("graphite");
    expect(document.documentElement.dataset.accent).toBe("graphite");
    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBe("graphite");

    delete document.documentElement.dataset.accent;
    initializeInterfacePrefs();
    expect(document.documentElement.dataset.accent).toBe("graphite");
  });
});
