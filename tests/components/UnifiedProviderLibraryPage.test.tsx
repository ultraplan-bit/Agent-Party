import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UnifiedProviderLibraryPage } from "@/components/providers/library/UnifiedProviderLibraryPage";
import type { ProviderReference, UnifiedProvider } from "@/types";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: mocks.success,
    error: mocks.error,
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

describe("UnifiedProviderLibraryPage", () => {
  let providers: Record<string, UnifiedProvider>;
  let referencesById: Record<string, ProviderReference[]>;

  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.success.mockReset();
    mocks.error.mockReset();
    providers = {
      "anthropic-1": {
        id: "anthropic-1",
        name: "Anthropic Relay",
        protocol: "anthropic",
        category: "third_party",
        connection: {
          baseUrl: "https://relay.anthropic.example",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-ant-test",
            authScheme: "bearer",
          },
          defaultModel: "claude-sonnet-4-6",
        },
        endpoints: {
          "https://relay.anthropic.example": {
            url: "https://relay.anthropic.example",
            addedAt: 1,
          },
        },
        notes: "Primary team relay",
      },
      "openai-1": {
        id: "openai-1",
        name: "OpenAI Responses Hub",
        protocol: "openai_responses",
        category: "third_party",
        connection: {
          baseUrl: "https://hub.openai.example/v1",
          isFullUrl: false,
          auth: {
            type: "static_key",
            secret: "sk-openai-test",
            authScheme: "api_key",
          },
        },
        endpoints: {},
      },
    };
    referencesById = {
      "anthropic-1": [
        {
          kind: "project_profile",
          scope: "claude:project",
          label: "Demo Project",
        },
      ],
      "openai-1": [],
    };
    mocks.invoke.mockImplementation(
      async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case "get_unified_providers":
            return structuredClone(providers);
          case "get_provider_references":
            return referencesById[String(args?.id)] ?? [];
          case "save_unified_provider": {
            const next = args?.provider as UnifiedProvider;
            providers[next.id] = structuredClone(next);
            return structuredClone(next);
          }
          case "delete_unified_provider": {
            delete providers[String(args?.id)];
            return true;
          }
          default:
            throw new Error(`Unexpected command: ${command}`);
        }
      },
    );
  });

  it("lists unified providers, filters by protocol and search, and protects referenced items from deletion", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);

    expect(await screen.findByText("Anthropic Relay")).toBeVisible();
    expect(screen.getByText("OpenAI Responses Hub")).toBeVisible();
    expect(screen.getByText("Claude 直连 / 项目直连")).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: "OpenAI Responses" }));
    expect(screen.queryByText("Anthropic Relay")).toBeNull();
    expect(screen.getByText("OpenAI Responses Hub")).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: "全部" }));
    fireEvent.change(screen.getByLabelText("provider.searchAriaLabel"), {
      target: { value: "team relay" },
    });
    expect(screen.getByText("Anthropic Relay")).toBeVisible();
    expect(screen.queryByText("OpenAI Responses Hub")).toBeNull();

    // Referenced provider cannot be deleted
    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(
        "Demo Project (claude:project)",
      ),
    );
    expect(screen.getByRole("button", { name: "common.delete" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    // Unreferenced provider can be deleted after confirmation
    fireEvent.change(screen.getByLabelText("provider.searchAriaLabel"), {
      target: { value: "OpenAI" },
    });
    const row = screen.getByText("OpenAI Responses Hub").closest("li")!;
    fireEvent.click(within(row).getByRole("button", { name: "common.delete" }));
    const confirmDelete = await within(row).findByRole("button", {
      name: "common.delete",
    });
    await waitFor(() => expect(confirmDelete).toBeEnabled());
    fireEvent.click(confirmDelete);
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("delete_unified_provider", {
        id: "openai-1",
      }),
    );
  });

  it("creates a new unified provider through the inline form", async () => {
    renderWithQueryClient(<UnifiedProviderLibraryPage />);
    await screen.findByText("Anthropic Relay");

    fireEvent.click(screen.getByRole("button", { name: "新建供应商" }));
    fireEvent.change(screen.getByLabelText("providerForm.supplierName"), {
      target: { value: "Gemini Gateway" },
    });
    fireEvent.change(screen.getByLabelText("上游协议"), {
      target: { value: "gemini" },
    });
    fireEvent.change(screen.getByLabelText("providerForm.apiEndpoint"), {
      target: { value: "https://gemini.gateway.example" },
    });
    fireEvent.change(screen.getByLabelText("API Key"), {
      target: { value: "gem-secret" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "save_unified_provider",
        expect.objectContaining({
          provider: expect.objectContaining({
            name: "Gemini Gateway",
            protocol: "gemini",
            connection: expect.objectContaining({
              baseUrl: "https://gemini.gateway.example",
              auth: expect.objectContaining({
                type: "static_key",
                secret: "gem-secret",
              }),
            }),
          }),
        }),
      ),
    );
    expect(await screen.findByText("Gemini Gateway")).toBeVisible();
  });
});
