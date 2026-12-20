import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { InlineEndpoints } from "@/components/providers/forms/InlineEndpoints";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import { useUpdateProviderMutation } from "@/lib/query/mutations";
import { renderWithQueryClient } from "../utils/testQueryClient";
import type { Provider } from "@/types";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));
vi.mock("@/components/JsonEditor", () => ({ default: () => null }));
const primary = "https://relay.example/v1";
const spare = "https://spare.example/v1";
const next = "https://new.example/v1";

beforeEach(() => {
  invoke.mockReset().mockImplementation(async (cmd: string) => {
    switch (cmd) {
      case "get_app_mode":
        return {
          mode: "direct",
          directProviderId: null,
          routeProviderId: null,
          attached: false,
        };
      case "get_settings":
        return {};
      case "auth_get_status":
        return { authenticated: false, accounts: [] };
      case "update_provider":
        return true;
      default:
        return null;
    }
  });
});

function Draft({
  project = true,
  initialUrls = [spare],
}: {
  project?: boolean;
  initialUrls?: string[];
}) {
  const [url, setUrl] = useState(primary);
  const [urls, setUrls] = useState(initialUrls);
  const [auto, setAuto] = useState(true);
  return (
    <InlineEndpoints
      project={project}
      url={url}
      onUrlChange={setUrl}
      urls={urls}
      onUrlsChange={setUrls}
      autoSelect={auto}
      onAutoSelectChange={setAuto}
    />
  );
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const candidate = () =>
  screen.getByLabelText("endpointTest.addEndpointPlaceholder");
const enter = (url: string) => {
  fireEvent.change(candidate(), { target: { value: url } });
  fireEvent.keyDown(candidate(), { key: "Enter" });
};
const writes = () =>
  invoke.mock.calls.filter(([cmd]) =>
    [
      "update_provider",
      "remove_custom_endpoint",
      "add_custom_endpoint",
    ].includes(cmd),
  );

describe("Inline endpoint drafts", () => {
  it("edits a project copy, validates additions and selects the fastest reachable address without saving", async () => {
    render(<Draft />);
    fireEvent.click(button("profiles.editor.backupEndpoints (1)"));
    enter("ftp://invalid.example");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "endpointTest.onlyHttps",
    );
    enter(primary + "/");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "endpointTest.urlExists",
    );
    enter(next + "/");
    expect(screen.getByRole("radio", { name: next })).not.toBeChecked();
    invoke.mockResolvedValueOnce([
      { url: spare, latency: 1, error: "failed" },
      { url: next, latency: 15, status: 200 },
      { url: primary, latency: 45, status: 200 },
    ]);
    fireEvent.click(button("endpointTest.testSpeed"));
    await waitFor(() =>
      expect(screen.getByRole("radio", { name: next })).toBeChecked(),
    );
    expect(invoke).toHaveBeenCalledWith("test_api_endpoints", {
      urls: [spare, next, primary],
      timeoutSecs: 8,
    });
    expect(screen.getByText("profiles.editor.endpointHint")).toBeVisible();
    fireEvent.click(button("common.delete " + next));
    expect(screen.queryByRole("radio", { name: next })).toBeNull();
    expect(screen.getByRole("radio", { name: spare })).toBeChecked();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(writes()).toHaveLength(0);
  });

  it("discards a delayed speed result after the scope changes", async () => {
    let finish!: (rows: unknown[]) => void;
    const delayed = new Promise<unknown[]>((resolve) => {
      finish = resolve;
    });
    const { rerender } = render(<Draft />);
    fireEvent.click(button(/profiles.editor.backupEndpoints/));
    invoke.mockReturnValueOnce(delayed);
    fireEvent.click(button("endpointTest.testSpeed"));
    rerender(<Draft project={false} />);
    await act(async () => {
      finish([{ url: spare, latency: 2 }]);
      await delayed;
    });
    expect(screen.getByRole("radio", { name: primary })).toBeChecked();
    expect(screen.queryByText(/2 ms/)).toBeNull();
  });

  it("omits single-address speed tests and only exposes batch speed testing when backup endpoints exist", () => {
    render(<Draft initialUrls={[]} />);
    expect(
      screen.queryByRole("button", { name: "profiles.editor.checkAddress" }),
    ).toBeNull();
    const toggle = button("profiles.editor.backupEndpoints");
    expect(toggle).toBeVisible();
    fireEvent.click(toggle);
    expect(
      screen.queryByRole("button", { name: "endpointTest.testSpeed" }),
    ).toBeNull();
    expect(screen.queryByText("profiles.editor.endpointHint")).toBeNull();
    expect(
      screen.queryByLabelText("profiles.editor.fastestEndpoint"),
    ).toBeNull();

    enter(spare);
    expect(button("profiles.editor.backupEndpoints (1)")).toBeVisible();
    expect(button("endpointTest.testSpeed")).toBeVisible();
    expect(screen.getByText("profiles.editor.endpointHint")).toBeVisible();
    expect(
      screen.getByLabelText("profiles.editor.fastestEndpoint"),
    ).toBeVisible();
  });
});

function Editor({
  appId,
  inline = true,
  withSpare = true,
}: {
  appId: "claude" | "codex";
  inline?: boolean;
  withSpare?: boolean;
}) {
  const provider: Provider = {
    id: "relay",
    name: "Relay",
    category: "custom",
    settingsConfig:
      appId === "claude"
        ? {
            env: {
              ANTHROPIC_BASE_URL: primary,
              ANTHROPIC_AUTH_TOKEN: "fixture-key",
            },
          }
        : {
            auth: { OPENAI_API_KEY: "fixture-key" },
            config:
              'model_provider = "custom"\n[model_providers.custom]\nname = "Relay"\nbase_url = "https://relay.example/v1"\nwire_api = "responses"',
          },
    meta: withSpare
      ? { custom_endpoints: { [spare]: { url: spare, addedAt: 1 } } }
      : {},
  };
  const update = useUpdateProviderMutation(appId, { notify: false });
  const [open, setOpen] = useState(true);
  return open ? (
    <EditProviderDialog
      open
      appId={appId}
      modeView="direct"
      provider={provider}
      inline={inline}
      onOpenChange={setOpen}
      onSubmit={async (payload) => {
        await update.mutateAsync(payload);
      }}
    />
  ) : null;
}

describe.each(["claude", "codex"] as const)("%s connection editor", (appId) => {
  it("hides empty backup endpoints in compact inline view until details are opened", async () => {
    renderWithQueryClient(<Editor appId={appId} withSpare={false} />);
    await screen.findByDisplayValue(primary);
    expect(
      screen.queryByRole("button", { name: /profiles.editor.backupEndpoints/ }),
    ).toBeNull();
    expect(button("modelTest.title")).toBeVisible();
    fireEvent.click(button("profiles.editor.providerDetails"));
    expect(button("profiles.editor.backupEndpoints")).toBeVisible();
  });

  it("sends only endpoint deltas with the provider save", async () => {
    renderWithQueryClient(<Editor appId={appId} />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "profiles.editor.backupEndpoints (1)",
      }),
    );
    expect(screen.getByRole("radio", { name: spare })).toBeVisible();
    fireEvent.click(button("common.delete " + spare));
    enter(next);
    fireEvent.click(screen.getByLabelText("profiles.editor.fastestEndpoint"));
    expect(writes()).toHaveLength(0);
    fireEvent.click(button("profiles.editor.saveProvider"));
    await waitFor(() => expect(writes()).toHaveLength(1));
    const [cmd, input] = writes()[0];
    expect(cmd).toBe("update_provider");
    expect(input).toMatchObject({
      app: appId,
      originalId: "relay",
      editorSave: { connectionOnly: true },
      endpointChanges: { add: [next], remove: [spare] },
      provider: { meta: { endpointAutoSelect: false } },
    });
    expect(input.provider.meta).not.toHaveProperty("custom_endpoints");
  });

  it("keeps the ordinary provider form independent from the inline endpoint draft", async () => {
    renderWithQueryClient(<Editor appId={appId} inline={false} />);
    await screen.findByDisplayValue(primary);
    expect(
      screen.queryByRole("button", { name: /profiles.editor.backupEndpoints/ }),
    ).toBeNull();
    fireEvent.click(button("common.save"));
    await waitFor(() => expect(writes()).toHaveLength(1));
    const [cmd, input] = writes()[0];
    expect(cmd).toBe("update_provider");
    expect(input).not.toHaveProperty("endpointChanges");
    expect(input.provider.meta).not.toHaveProperty("custom_endpoints");
  });

  it("never writes endpoint changes on cancel", async () => {
    renderWithQueryClient(<Editor appId={appId} />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "profiles.editor.backupEndpoints (1)",
      }),
    );
    enter(next);
    fireEvent.click(button("common.cancel"));
    expect(
      screen.queryByRole("button", { name: /profiles.editor.backupEndpoints/ }),
    ).toBeNull();
    expect(writes()).toHaveLength(0);
  });
});
