import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { ProviderToolbarActions } from "@/components/providers/ProviderToolbarActions";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

function renderToolbar(
  props: React.ComponentProps<typeof ProviderToolbarActions>,
) {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <ProviderToolbarActions {...props} />
    </QueryClientProvider>,
  );
}

describe("ProviderToolbarActions", () => {
  it("renders search toggle and add-provider button when both are enabled", () => {
    const onToggleSearch = vi.fn();
    const onCreate = vi.fn();

    renderToolbar({
      searchOpen: false,
      onToggleSearch,
      onCreate,
    });

    const searchBtn = screen.getByRole("button", {
      name: "provider.searchAriaLabel",
    });
    const addBtn = screen.getByRole("button", {
      name: "provider.addProvider",
    });
    expect(searchBtn).toBeVisible();
    expect(addBtn).toBeVisible();

    fireEvent.click(searchBtn);
    fireEvent.click(addBtn);
    expect(onToggleSearch).toHaveBeenCalledTimes(1);
    expect(onCreate).toHaveBeenCalledTimes(1);
  });

  it("keeps the add-provider button visible when the search toggle is hidden", () => {
    setSettings({ showProviderSearch: false });
    const onCreate = vi.fn();

    renderToolbar({
      searchOpen: false,
      hideSearchToggle: true,
      onToggleSearch: vi.fn(),
      onCreate,
    });

    expect(
      screen.queryByRole("button", { name: "provider.searchAriaLabel" }),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "provider.addProvider" }),
    ).toBeVisible();
  });

  it("omits the add-provider button when onCreate is not provided", () => {
    renderToolbar({
      searchOpen: false,
      onToggleSearch: vi.fn(),
    });

    expect(
      screen.getByRole("button", { name: "provider.searchAriaLabel" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "provider.addProvider" }),
    ).toBeNull();
  });

  it("renders nothing when both search toggle and add-provider are unavailable", () => {
    const { container } = renderToolbar({
      searchOpen: false,
      hideSearchToggle: true,
      onToggleSearch: vi.fn(),
    });

    expect(container).toBeEmptyDOMElement();
  });
});
