import { useState, type ReactNode } from "react";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CodeBuddyProviderForm } from "@/components/providers/forms/CodeBuddyProviderForm";
import { PiProviderForm } from "@/components/providers/forms/PiProviderForm";
import { WorkBuddyProviderForm } from "@/components/providers/forms/WorkBuddyProviderForm";
import { ProviderForm } from "@/components/providers/forms/ProviderForm";
import {
  PresetStepContext,
  type PresetStepState,
} from "@/components/providers/forms/presetStep";
import type { ReusableProviderItem } from "@/components/providers/forms/helpers/providerReuse";
import { piProviderPresets } from "@/config/piProviderPresets";
import { workbuddyProviderPresets } from "@/config/workbuddyProviderPresets";
import { isSelectablePreset } from "@/components/providers/forms/presetGroups";
import { renderWithQueryClient } from "../utils/testQueryClient";
import { setCodeBuddyModelOwners, setWorkBuddyModelOwners } from "../msw/state";
import { providersApi } from "@/lib/api/providers";

const reusableProvider: ReusableProviderItem = {
  sourceApp: "claude",
  providerId: "source-relay",
  name: "Shared relay",
  baseUrl: "https://reused.example.test/v1/chat/completions",
  apiKey: "shared-test-key",
  websiteUrl: "https://reused.example.test",
};

function ReuseStep({
  appId,
  item = reusableProvider,
  children,
}: {
  appId: PresetStepState["appId"];
  item?: ReusableProviderItem;
  children: ReactNode;
}) {
  const [step, setStep] = useState<PresetStepState["step"]>("pick");
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const value: PresetStepState = {
    appId,
    step,
    setStep,
    host,
    registerSelector: () => () => undefined,
    reusableProviders: [item],
  };

  return (
    <PresetStepContext.Provider value={value}>
      {step === "pick" && <div ref={setHost} />}
      {children}
    </PresetStepContext.Provider>
  );
}

async function chooseReusableProvider(
  user: ReturnType<typeof userEvent.setup>,
) {
  await user.click(
    screen.getAllByRole("button", {
      name: "providerPreset.group.reuse",
    })[0],
  );
  await user.click(await screen.findByRole("button", { name: "Shared relay" }));
}

describe("cross-Agent reuse in target-specific provider forms", () => {
  it("preserves both reused credentials when saving a Gemini CLI provider", async () => {
    const user = userEvent.setup();
    const submit = vi.fn().mockResolvedValue(undefined);
    const pendingProjections: Array<
      (view: Awaited<ReturnType<typeof providersApi.getEditorView>>) => void
    > = [];
    const editorView = vi
      .spyOn(providersApi, "getEditorView")
      .mockImplementation(
        () =>
          new Promise((resolve) => {
            pendingProjections.push(resolve);
          }),
      );
    renderWithQueryClient(
      <ReuseStep appId="gemini">
        <ProviderForm
          appId="gemini"
          submitLabel="Add"
          onSubmit={submit}
          onCancel={() => {}}
          onEditorBaseChange={() => {}}
        />
      </ReuseStep>,
    );

    await chooseReusableProvider(user);
    await waitFor(() => {
      expect(screen.getByLabelText("provider.name")).toHaveValue(
        "Shared relay",
      );
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
      expect(
        (document.getElementById("baseUrl") as HTMLInputElement).value,
      ).toBe(reusableProvider.baseUrl);
      expect(pendingProjections.length).toBeGreaterThan(0);
    });

    await act(async () => {
      for (const resolve of pendingProjections) {
        resolve({ settings: { env: {}, config: {} }, inactive: [] });
      }
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
      expect(
        (document.getElementById("baseUrl") as HTMLInputElement).value,
      ).toBe(reusableProvider.baseUrl);
    });
    editorView.mockRestore();

    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());
    expect(
      JSON.parse(submit.mock.calls[0][0].settingsConfig).env,
    ).toMatchObject({
      GOOGLE_GEMINI_BASE_URL: reusableProvider.baseUrl,
      GEMINI_API_KEY: reusableProvider.apiKey,
    });
  });

  it("preserves reused Codex credentials when its editor projection completes", async () => {
    const user = userEvent.setup();
    const pendingProjections: Array<
      (view: Awaited<ReturnType<typeof providersApi.getEditorView>>) => void
    > = [];
    const editorView = vi
      .spyOn(providersApi, "getEditorView")
      .mockImplementation(
        () =>
          new Promise((resolve) => {
            pendingProjections.push(resolve);
          }),
      );
    const submit = vi.fn().mockResolvedValue(undefined);
    renderWithQueryClient(
      <ReuseStep appId="codex">
        <ProviderForm
          appId="codex"
          submitLabel="Add"
          onSubmit={submit}
          onCancel={() => {}}
          onEditorBaseChange={() => {}}
        />
      </ReuseStep>,
    );

    await chooseReusableProvider(user);
    await waitFor(() => {
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
      expect(
        (document.getElementById("codexBaseUrl") as HTMLInputElement).value,
      ).toBe(reusableProvider.baseUrl);
      expect(pendingProjections.length).toBeGreaterThan(0);
    });

    await act(async () => {
      for (const resolve of pendingProjections) {
        resolve({ settings: { auth: {}, config: "" }, inactive: [] });
      }
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
      expect(
        (document.getElementById("codexBaseUrl") as HTMLInputElement).value,
      ).toBe(reusableProvider.baseUrl);
    });
    editorView.mockRestore();
  });

  it("applies WorkBuddy reused credentials after the matched preset", async () => {
    setWorkBuddyModelOwners([]);
    const user = userEvent.setup();
    const submit = vi.fn().mockResolvedValue(undefined);
    const preset = workbuddyProviderPresets.find((candidate) =>
      isSelectablePreset(candidate),
    )!;
    const item = {
      ...reusableProvider,
      baseUrl: preset.websiteUrl,
    };
    renderWithQueryClient(
      <ReuseStep appId="workbuddy" item={item}>
        <WorkBuddyProviderForm
          appId="workbuddy"
          initialData={undefined}
          submitLabel="Add"
          onSubmit={submit}
          onCancel={() => {}}
        />
      </ReuseStep>,
    );

    // The target preset has model rows and a default connection. Reuse should
    // preserve its model list while overriding credentials.
    await chooseReusableProvider(user);
    await waitFor(() => {
      expect(screen.getByLabelText("provider.name")).toHaveValue(
        "Shared relay",
      );
      expect(screen.getByLabelText("provider.websiteUrl")).toHaveValue(
        "https://reused.example.test",
      );
      expect(screen.getByLabelText("workbuddy.form.url")).toHaveValue(
        item.baseUrl,
      );
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
    });

    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());
    const savedConfig = JSON.parse(submit.mock.calls[0][0].settingsConfig);
    expect(savedConfig).toMatchObject({
      url: item.baseUrl,
      apiKey: "shared-test-key",
    });
    expect(savedConfig.models.map((model: { id: string }) => model.id)).toEqual(
      preset.settingsConfig.models.map((model) => model.id),
    );
  });

  it("applies CodeBuddy reused credentials through its shared form", async () => {
    setCodeBuddyModelOwners([]);
    setWorkBuddyModelOwners([]);
    const user = userEvent.setup();
    const submit = vi.fn().mockResolvedValue(undefined);
    const preset = workbuddyProviderPresets.find((candidate) =>
      isSelectablePreset(candidate),
    )!;
    const item = { ...reusableProvider, baseUrl: preset.websiteUrl };
    renderWithQueryClient(
      <ReuseStep appId="codebuddy" item={item}>
        <CodeBuddyProviderForm
          appId="codebuddy"
          initialData={undefined}
          submitLabel="Add"
          onSubmit={submit}
          onCancel={() => {}}
        />
      </ReuseStep>,
    );

    await chooseReusableProvider(user);
    await waitFor(() => {
      expect(screen.getByLabelText("provider.name")).toHaveValue(
        "Shared relay",
      );
      expect(screen.getByLabelText("codebuddy.form.url")).toHaveValue(
        item.baseUrl,
      );
      expect(screen.getByLabelText("API Key")).toHaveValue("shared-test-key");
    });

    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());
    const savedConfig = JSON.parse(submit.mock.calls[0][0].settingsConfig);
    expect(savedConfig).toMatchObject({
      url: item.baseUrl,
      apiKey: "shared-test-key",
    });
    expect(savedConfig.models.map((model: { id: string }) => model.id)).toEqual(
      preset.settingsConfig.models.map((model) => model.id),
    );
  });

  it("applies Pi reused credentials after the matched preset", async () => {
    const user = userEvent.setup();
    const submit = vi.fn().mockResolvedValue(undefined);
    const preset = piProviderPresets.find(
      (candidate) => candidate.category === "cn_official",
    )!;
    const item = {
      ...reusableProvider,
      baseUrl: preset.settingsConfig.baseUrl,
    };
    renderWithQueryClient(
      <ReuseStep appId="pi" item={item}>
        <PiProviderForm
          appId="pi"
          initialData={undefined}
          submitLabel="Add"
          onSubmit={submit}
          onCancel={() => {}}
        />
      </ReuseStep>,
    );

    await chooseReusableProvider(user);
    await waitFor(() => {
      expect(screen.getByLabelText("provider.name")).toHaveValue(
        "Shared relay",
      );
      expect(screen.getByLabelText("provider.websiteUrl")).toHaveValue(
        "https://reused.example.test",
      );
      expect(
        screen.getByPlaceholderText("https://api.example.com/v1"),
      ).toHaveValue(item.baseUrl);
      expect(screen.getByLabelText("pi.form.credential")).toHaveValue(
        "shared-test-key",
      );
    });

    await user.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(submit).toHaveBeenCalledOnce());
    expect(JSON.parse(submit.mock.calls[0][0].settingsConfig)).toMatchObject({
      baseUrl: item.baseUrl,
      apiKey: "shared-test-key",
      models: expect.any(Array),
    });
    expect(
      JSON.parse(submit.mock.calls[0][0].settingsConfig).models.length,
    ).toBe(preset.settingsConfig.models.length);
  });
});
