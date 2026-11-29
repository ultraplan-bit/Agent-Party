import { QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ModelsDevPickerDialog } from "@/components/usage/ModelsDevPickerDialog";
import { hasUnsavedChanges } from "@/lib/unsavedChanges";
import { createTestQueryClient } from "../utils/testQueryClient";

const updateModelPricing = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api/usage", () => ({ usageApi: { updateModelPricing } }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("models.dev pricing import page", () => {
  it("keeps selection while searching, supports keyboard selection, and waits for import before returning", async () => {
    let finishImport!: () => void;
    updateModelPricing.mockReturnValueOnce(
      new Promise<void>((resolve) => {
        finishImport = resolve;
      }),
    );
    const client = createTestQueryClient();
    client.setQueryData(["models-dev"], {
      openai: {
        name: "OpenAI",
        models: {
          "gpt-5": { name: "GPT-5", cost: { input: 1, output: 2 } },
        },
      },
    });
    const onClose = vi.fn();
    const onImported = vi.fn();
    const navigate = vi.fn();
    const user = userEvent.setup();
    const shell = (open: boolean) => (
      <QueryClientProvider client={client}>
        <nav>
          <button onClick={navigate}>Providers</button>
        </nav>
        <main id="content-area">
          <ModelsDevPickerDialog
            open={open}
            onClose={onClose}
            onImported={onImported}
          />
        </main>
      </QueryClientProvider>
    );
    const { rerender } = render(shell(false));
    rerender(shell(true));

    const page = screen.getByRole("region", {
      name: "usage.modelsDevPickerTitle",
    });
    expect(page.parentElement).toHaveAttribute("id", "content-area");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Providers" }));
    expect(navigate).toHaveBeenCalledOnce();

    Element.prototype.scrollIntoView = vi.fn();
    await user.click(within(page).getByRole("combobox"));
    await user.click(await screen.findByRole("option", { name: "OpenAI" }));
    expect(within(page).getByRole("combobox")).toHaveTextContent("OpenAI");
    expect(hasUnsavedChanges()).toBe(false);

    const search = within(page).getByPlaceholderText(
      "usage.modelsDevSearchPlaceholder",
    );
    await user.type(search, "GPT");
    await user.keyboard("{Escape}");
    expect(onClose).not.toHaveBeenCalled();
    expect(hasUnsavedChanges()).toBe(false);
    const model = within(page).getByRole("button", { name: /GPT-5/ });
    model.focus();
    await user.keyboard(" ");
    expect(model).toHaveAttribute("aria-pressed", "true");
    expect(hasUnsavedChanges()).toBe(true);

    await user.clear(search);
    await user.type(search, "unmatched");
    expect(
      within(page).queryByRole("button", { name: /GPT-5/ }),
    ).not.toBeInTheDocument();
    await user.click(
      within(page).getByRole("button", { name: "usage.modelsDevImportButton" }),
    );
    await waitFor(() =>
      expect(updateModelPricing).toHaveBeenCalledWith(
        "gpt-5",
        "GPT-5",
        "1",
        "2",
        "0",
        "0",
      ),
    );
    await user.click(within(page).getByRole("button", { name: "common.back" }));
    expect(onClose).not.toHaveBeenCalled();
    expect(onImported).not.toHaveBeenCalled();

    await act(async () => finishImport());
    await waitFor(() => expect(onImported).toHaveBeenCalledOnce());
  });
});
