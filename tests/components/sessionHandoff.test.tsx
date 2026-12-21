import { describe, expect, it, vi, beforeEach } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import {
  defaultHandoffTarget,
  supportsNativeFork,
} from "@/components/sessions/handoff/useSessionHandoff";
import { SessionHandoffBanner } from "@/components/sessions/handoff/SessionHandoffBanner";

describe("session handoff helpers & banner", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("picks opposite agent by default and honors stored preference across all 4 targets", () => {
    expect(defaultHandoffTarget("claude")).toBe("codex");
    expect(defaultHandoffTarget("codex")).toBe("claude");
    expect(defaultHandoffTarget("gemini")).toBe("claude");

    window.localStorage.setItem(
      "agent-party.sessionHandoff.lastTarget",
      "gemini",
    );
    expect(defaultHandoffTarget("claude")).toBe("gemini");
    // Same as source falls back to opposite agent
    expect(defaultHandoffTarget("gemini")).toBe("claude");

    expect(supportsNativeFork("claude")).toBe(true);
    expect(supportsNativeFork("codex")).toBe(true);
    expect(supportsNativeFork("opencode")).toBe(true);
    expect(supportsNativeFork("gemini")).toBe(false);
  });

  it("shows cancel button while running when handoffId is present", () => {
    const onCancel = vi.fn();

    render(
      <SessionHandoffBanner
        state={{
          phase: "running",
          handoffId: "ho_running_1",
          targetProvider: "gemini",
          statusText: "Starting Gemini CLI session…",
          streamedReply: "Partial confirmation…",
        }}
        onDismiss={vi.fn()}
        onCancel={onCancel}
        onCopy={vi.fn()}
        onLaunchTerminal={vi.fn()}
        onOpenNewSession={vi.fn()}
        onOpenPreview={vi.fn()}
      />,
    );

    expect(screen.getByText("Partial confirmation…")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /取消/ }));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("renders completed banner with switch-back label, terminal takeover and view session actions", () => {
    const onLaunchTerminal = vi.fn();
    const onOpenNewSession = vi.fn();
    const onCopy = vi.fn();

    render(
      <SessionHandoffBanner
        state={{
          phase: "completed",
          result: {
            success: true,
            handoffId: "ho_123",
            threadId: "lt_1",
            targetProvider: "codex",
            targetSessionId: "thr_999",
            resumeCommand: "codex resume thr_999",
            replyPreview: "Understood. Ready to continue.",
            promptText: "# Handoff",
            stats: {
              estimatedTokens: 1200,
              payloadBytes: 3600,
              totalTurns: 5,
              includedTurns: 5,
              omittedRanges: [],
              redactionCount: 0,
              hasGitSnapshot: true,
              fileChangeCount: 2,
              commandHighlightCount: 1,
            },
            deliveryMode: "switch_back_delta",
            usedSwitchBack: true,
            cancelled: false,
            terminalLaunched: false,
          },
        }}
        onDismiss={vi.fn()}
        onCancel={vi.fn()}
        onCopy={onCopy}
        onLaunchTerminal={onLaunchTerminal}
        onOpenNewSession={onOpenNewSession}
        onOpenPreview={vi.fn()}
      />,
    );

    expect(screen.getByText(/增量续接原/)).toBeTruthy();
    expect(screen.getByText("Understood. Ready to continue.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /在终端接管/ }));
    expect(onLaunchTerminal).toHaveBeenCalledWith("codex resume thr_999");

    fireEvent.click(screen.getByRole("button", { name: /查看新会话/ }));
    expect(onOpenNewSession).toHaveBeenCalledWith("codex", "thr_999");
  });

  it("preserves context and offers one-click copy fallback when delivery fails or is cancelled", () => {
    const onCopy = vi.fn();

    render(
      <SessionHandoffBanner
        state={{
          phase: "failed",
          targetProvider: "codex",
          error: "Handoff cancelled by user",
          promptText: "# Preserved Handoff Payload",
          cancelled: true,
        }}
        onDismiss={vi.fn()}
        onCancel={vi.fn()}
        onCopy={onCopy}
        onLaunchTerminal={vi.fn()}
        onOpenNewSession={vi.fn()}
        onOpenPreview={vi.fn()}
      />,
    );

    expect(screen.getByText(/已取消交接至/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /复制交接上下文/ }));
    expect(onCopy).toHaveBeenCalledWith(
      "# Preserved Handoff Payload",
      expect.any(String),
    );
  });
});
