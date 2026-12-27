import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ProviderEmptyState } from "@/components/providers/ProviderEmptyState";

describe("ProviderEmptyState", () => {
  it("keeps sponsored and third-party preset cards out of quick start", () => {
    render(
      <ProviderEmptyState
        appId="agy"
        onCreate={vi.fn()}
        onCreateWithPreset={vi.fn()}
      />,
    );

    expect(
      screen.getByRole("button", { name: "Google Official" }),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "OpenRouter" })).toBeVisible();
    for (const name of [
      "PackyCode",
      "APINebula",
      "AICodeMirror",
      "PatewayAI",
    ]) {
      expect(screen.queryByRole("button", { name })).not.toBeInTheDocument();
    }
  });
});
