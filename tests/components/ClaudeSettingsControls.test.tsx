import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ClaudeSettingsControls } from "@/components/providers/forms/ClaudeSettingsControls";

const scopes = [
  { scope: "global" as const, expectedTips: 12 },
  { scope: "project" as const, expectedTips: 10 },
  { scope: "provider" as const, expectedTips: 12 },
];

describe("ClaudeSettingsControls field help", () => {
  it.each(scopes)(
    "shows a help tip for every $scope setting",
    ({ scope, expectedTips }) => {
      const { container } = render(
        <ClaudeSettingsControls scope={scope} value={{}} onChange={() => {}} />,
      );

      const tips = screen
        .getAllByRole("button")
        .filter((button) => button.hasAttribute("aria-describedby"));
      expect(tips).toHaveLength(expectedTips);
      for (const tip of tips) {
        expect(tip).toHaveAccessibleName();
      }

      expect(container.querySelector("label button")).toBeNull();
      expect(
        container.querySelector(`#claude-${scope}-setting-attribution`),
      ).toBeInTheDocument();
      expect(
        container.querySelector(`#claude-${scope}-setting-language`),
      ).toBeInTheDocument();
      expect(
        container.querySelector(`#claude-${scope}-setting-autocompactwindow`),
      ).toBeInTheDocument();
    },
  );
});
