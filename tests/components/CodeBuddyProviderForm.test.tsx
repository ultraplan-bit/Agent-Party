import type { ReactElement } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CodeBuddyProviderForm } from "@/components/providers/forms/CodeBuddyProviderForm";
import { setCodeBuddyModelOwners, setWorkBuddyModelOwners } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

const renderForm = (ui: ReactElement) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      {ui}
    </QueryClientProvider>,
  );

describe("CodeBuddyProviderForm", () => {
  beforeEach(() => {
    setCodeBuddyModelOwners([]);
    setWorkBuddyModelOwners([]);
  });

  it("saves custom models through the CodeBuddy provider form", async () => {
    const submit = vi.fn().mockResolvedValue(undefined);
    renderForm(
      <CodeBuddyProviderForm
        appId="codebuddy"
        initialData={undefined}
        submitLabel="Add"
        onSubmit={submit}
        onCancel={() => {}}
      />,
    );

    fireEvent.change(screen.getByLabelText(/opencode.providerKey/), {
      target: { value: "my-code-models" },
    });
    fireEvent.change(screen.getByLabelText("provider.name"), {
      target: { value: "My Code Models" },
    });
    fireEvent.change(screen.getByLabelText("codebuddy.form.url"), {
      target: { value: "https://api.example.com/v1/chat/completions" },
    });
    fireEvent.click(screen.getByRole("button", { name: /opencode.addModel/ }));
    fireEvent.change(screen.getByLabelText("opencode.modelId"), {
      target: { value: "code-model" },
    });

    const save = screen.getByRole("button", { name: "Add" });
    await waitFor(() => expect(save).toBeEnabled());
    fireEvent.click(save);
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());

    expect(submit.mock.calls[0][0].providerKey).toBe("my-code-models");
    expect(JSON.parse(submit.mock.calls[0][0].settingsConfig)).toMatchObject({
      url: "https://api.example.com/v1/chat/completions",
      models: [{ id: "code-model", supportsToolCall: true }],
    });
  });

  it("checks model ID ownership in CodeBuddy's independent config", async () => {
    setCodeBuddyModelOwners([{ id: "native-model", owner: null }]);
    const submit = vi.fn();
    renderForm(
      <CodeBuddyProviderForm
        appId="codebuddy"
        initialData={undefined}
        submitLabel="Add"
        onSubmit={submit}
        onCancel={() => {}}
      />,
    );

    fireEvent.change(screen.getByLabelText(/opencode.providerKey/), {
      target: { value: "custom" },
    });
    fireEvent.change(screen.getByLabelText("provider.name"), {
      target: { value: "Custom" },
    });
    fireEvent.change(screen.getByLabelText("codebuddy.form.url"), {
      target: { value: "https://api.example.com/v1/chat/completions" },
    });
    fireEvent.click(screen.getByRole("button", { name: /opencode.addModel/ }));
    fireEvent.change(screen.getByLabelText("opencode.modelId"), {
      target: { value: "native-model" },
    });

    expect(
      await screen.findByText("codebuddy.form.modelIdTaken"),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add" })).toBeDisabled();
    expect(submit).not.toHaveBeenCalled();
  });

  it("saves CodeBuddy temperature and related model IDs while preserving unedited model fields", async () => {
    const submit = vi.fn().mockResolvedValue(undefined);
    renderForm(
      <CodeBuddyProviderForm
        appId="codebuddy"
        providerId="my-code-models"
        initialData={{
          name: "My Code Models",
          settingsConfig: {
            url: "https://api.example.com/v1",
            apiKey: "test-key",
            models: [
              {
                id: "main-model",
                api: "openai-responses",
                supportsToolCall: true,
                relatedModels: {
                  vision: "reserved-vision-model",
                  futureScenario: { keep: true },
                },
              },
            ],
          },
        }}
        submitLabel="Save"
        onSubmit={submit}
        onCancel={() => {}}
      />,
    );

    fireEvent.click(
      screen.getByRole("button", { name: "opencode.toggleModelDetails" }),
    );
    expect(
      screen.queryByRole("combobox", { name: "codebuddy.form.modelApi" }),
    ).not.toBeInTheDocument();
    const temperature = screen.getByRole("spinbutton", {
      name: "codebuddy.form.temperature",
    });
    fireEvent.change(temperature, { target: { value: "0.7" } });
    fireEvent.blur(temperature);
    fireEvent.change(
      screen.getByLabelText("codebuddy.form.relatedModel.reasoning"),
      { target: { value: "reasoning-model" } },
    );
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());

    const saved = JSON.parse(submit.mock.calls[0][0].settingsConfig);
    expect(saved.models[0]).toMatchObject({
      id: "main-model",
      api: "openai-responses",
      temperature: 0.7,
      relatedModels: {
        reasoning: "reasoning-model",
        vision: "reserved-vision-model",
        futureScenario: { keep: true },
      },
    });
  });
});
