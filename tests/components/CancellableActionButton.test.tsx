import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CancellableActionButton } from "@/components/ui/cancellable-action-button";

describe("CancellableActionButton", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("ignores clicks during the double-click guard window and cancels after armed", () => {
    const onCancel = vi.fn();
    render(
      <CancellableActionButton
        busyLabel="Installing…"
        cancelLabel="Cancel"
        onCancel={onCancel}
        guardMs={400}
      />,
    );

    const button = screen.getByRole("button");
    fireEvent.click(button);
    expect(onCancel).not.toHaveBeenCalled();

    act(() => {
      vi.advanceTimersByTime(400);
    });

    fireEvent.click(button);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("disables the button and shows cancelling label while cancelling", () => {
    const onCancel = vi.fn();
    render(
      <CancellableActionButton
        busyLabel="Installing…"
        cancellingLabel="Cancelling…"
        cancelling
        onCancel={onCancel}
        guardMs={0}
      />,
    );

    const button = screen.getByRole("button");
    expect(button).toBeDisabled();
    expect(button).toHaveTextContent("Cancelling…");
    fireEvent.click(button);
    expect(onCancel).not.toHaveBeenCalled();
  });
});
