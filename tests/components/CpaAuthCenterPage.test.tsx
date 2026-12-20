import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { CpaAuthCenterPage } from "@/components/cpa-auth/CpaAuthCenterPage";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn().mockResolvedValue(null),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: string | Record<string, unknown>) =>
      typeof opts === "object" && opts !== null && "provider" in opts
        ? `${key}:${String(opts.provider)}`
        : key,
    i18n: { resolvedLanguage: "en" },
  }),
}));

describe("CpaAuthCenterPage", () => {
  const managementCalls: Array<{
    method: string;
    path: string;
    body: unknown;
  }> = [];
  let credentialDetailsGate: Promise<Record<string, unknown>> | null = null;
  let onCredentialDetailsRequest: (() => void) | null = null;
  let oauthStartGate: Promise<void> | null = null;
  let onOAuthStartRequest: (() => void) | null = null;

  beforeEach(() => {
    managementCalls.length = 0;
    credentialDetailsGate = null;
    onCredentialDetailsRequest = null;
    oauthStartGate = null;
    onOAuthStartRequest = null;
    server.use(
      http.post("http://tauri.local/cpa_management_request", async ({ request }) => {
        const req = (await request.json()) as {
          method: string;
          path: string;
          body: unknown;
        };
        managementCalls.push(req);

        if (req.method === "GET" && req.path === "/v8/management/plugins") {
          return HttpResponse.json({
            status: 200,
            headers: { version: "8.1.29", pluginSupport: true },
            body: {
              plugins_enabled: true,
              plugins_dir: "/cpa/plugins",
              plugins: [
                {
                  id: "qwen-plugin",
                  configured: true,
                  registered: true,
                  enabled: true,
                  effective_enabled: true,
                  supports_oauth: true,
                  oauth_provider_entries: [
                    { identifier: "qwen", name: "Qwen OAuth" },
                  ],
                  metadata: { name: "Qwen Plugin", version: "1.0.0" },
                },
              ],
            },
          });
        }

        if (req.method === "GET" && req.path === "/v8/management/credentials") {
          return HttpResponse.json({
            status: 200,
            headers: { version: "8.1.29", pluginSupport: true },
            body: {
              files: [
                {
                  id: "codex-main.json",
                  auth_index: "idx-codex-1",
                  name: "codex-main.json",
                  provider: "codex",
                  email: "alice@example.com",
                  status: "active",
                  disabled: false,
                  unavailable: false,
                  source: "file",
                  success: 12,
                  failed: 1,
                  recovery_stage: "inference_verified",
                  renewal_state: "renewal_verified",
                  inference_verified: true,
                  siwc_bind_supported: true,
                  siwc_status: "valid",
                  siwc_bound: true,
                },
              ],
            },
          });
        }

        if (
          req.method === "GET" &&
          req.path.startsWith("/v8/management/oauth/auth-url")
        ) {
          onOAuthStartRequest?.();
          if (oauthStartGate) await oauthStartGate;
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: {
              status: "ok",
              url: "https://auth.example.test/authorize?state=st-123",
              state: "st-123",
            },
          });
        }

        if (
          req.method === "GET" &&
          req.path.startsWith("/v8/management/oauth/status")
        ) {
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: { status: "wait" },
          });
        }

        if (req.method === "POST" && req.path === "/v8/management/credentials/verify") {
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: { status: "ok", verified: true },
          });
        }

        if (
          req.method === "GET" &&
          req.path.startsWith("/v8/management/credentials/download")
        ) {
          onCredentialDetailsRequest?.();
          const details = credentialDetailsGate
            ? await credentialDetailsGate
            : { prefix: "team", weight: 2, priority: 5 };
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: details,
          });
        }

        return HttpResponse.json({
          status: 200,
          headers: {},
          body: { status: "ok" },
        });
      }),
    );
  });

  it("renders built-in providers, dynamic plugin OAuth providers, credentials, and handles OAuth + verify + settings", async () => {
    const user = userEvent.setup();
    const client = createTestQueryClient();
    render(
      <QueryClientProvider client={client}>
        <CpaAuthCenterPage />
      </QueryClientProvider>,
    );

    // Built-in & dynamic plugin providers appear
    expect(await screen.findByText("Qwen OAuth")).toBeInTheDocument();
    expect(screen.getByText("Claude")).toBeInTheDocument();
    expect(screen.getByText("Vertex AI")).toBeInTheDocument();
    expect(screen.queryByText("Google Ultra")).not.toBeInTheDocument();

    // Existing Codex credential summary card -> open detail drawer for SIWC & verify
    const credLabel = await screen.findByText("alice@example.com");
    await user.click(credLabel);
    expect(await screen.findByText(/SIWC: valid/)).toBeInTheDocument();

    // Trigger 1-token verify inside drawer
    await user.click(screen.getByRole("button", { name: "cpaAuth.actions.verify" }));
    await waitFor(() => {
      expect(
        managementCalls.some(
          (c) =>
            c.method === "POST" &&
            c.path === "/v8/management/credentials/verify",
        ),
      ).toBe(true);
    });

    // Close drawer before starting OAuth flow
    await user.click(screen.getByRole("button", { name: "common.close" }));

    // Start plugin OAuth flow, submit manual callback, and cancel on close
    await user.click(screen.getByText("Qwen OAuth"));
    expect(
      await screen.findByDisplayValue(
        "https://auth.example.test/authorize?state=st-123",
      ),
    ).toBeInTheDocument();

    const callbackInput = screen.getByPlaceholderText(
      "cpaAuth.oauth.manualCallbackPlaceholder",
    );
    await user.type(
      callbackInput,
      "http://127.0.0.1:8317/callback?state=st-123&code=abc",
    );
    await user.click(
      screen.getByRole("button", { name: "cpaAuth.oauth.submitCallback" }),
    );
    await waitFor(() => {
      expect(
        managementCalls.some(
          (c) =>
            c.method === "POST" && c.path === "/v8/management/oauth/callback",
        ),
      ).toBe(true);
    });

    await user.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() => {
      expect(
        managementCalls.some(
          (c) =>
            c.method === "DELETE" &&
            c.path === "/v8/management/oauth/session?state=st-123",
        ),
      ).toBe(true);
    });
  });

  it("keeps credential settings unsaveable until the detail request succeeds", async () => {
    const user = userEvent.setup();
    let releaseDetails!: (details: Record<string, unknown>) => void;
    credentialDetailsGate = new Promise((resolve) => {
      releaseDetails = resolve;
    });
    const detailsRequested = new Promise<void>((resolve) => {
      onCredentialDetailsRequest = resolve;
    });

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <CpaAuthCenterPage />
      </QueryClientProvider>,
    );

    await user.click(await screen.findByText("alice@example.com"));
    await user.click(
      await screen.findByRole("tab", { name: "cpaAuth.drawer.tabs.config" }),
    );
    await detailsRequested;

    const saveButton = screen.getByRole("button", { name: "common.save" });
    expect(saveButton).toBeDisabled();

    releaseDetails({ prefix: "preserved", weight: 2, priority: 5 });
    await waitFor(() => expect(saveButton).toBeEnabled());
  });

  it("cancels an OAuth session when its start response arrives after closing", async () => {
    const user = userEvent.setup();
    let releaseStart!: () => void;
    oauthStartGate = new Promise((resolve) => {
      releaseStart = resolve;
    });
    const startRequested = new Promise<void>((resolve) => {
      onOAuthStartRequest = resolve;
    });

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <CpaAuthCenterPage />
      </QueryClientProvider>,
    );

    await user.click(await screen.findByText("Qwen OAuth"));
    await startRequested;
    await user.click(screen.getByRole("button", { name: "common.cancel" }));

    releaseStart();
    await waitFor(() => {
      expect(
        managementCalls.some(
          (call) =>
            call.method === "DELETE" &&
            call.path === "/v8/management/oauth/session?state=st-123",
        ),
      ).toBe(true);
    });
    expect(
      managementCalls.some(
        (call) =>
          call.method === "GET" &&
          call.path.startsWith("/v8/management/oauth/status"),
      ),
    ).toBe(false);
  });
});
