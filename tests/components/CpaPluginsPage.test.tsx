import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import { CpaPluginsPage } from "@/components/cpa-plugins/CpaPluginsPage";

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn().mockResolvedValue(null),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { resolvedLanguage: "en" },
  }),
}));

describe("CpaPluginsPage", () => {
  const managementCalls: Array<{
    method: string;
    path: string;
    body: unknown;
    headers: Record<string, string> | null;
  }> = [];
  let pluginSupport = true;
  let pluginsEnabled = true;

  beforeEach(() => {
    managementCalls.length = 0;
    pluginSupport = true;
    pluginsEnabled = true;
    server.use(
      http.post("http://tauri.local/cpa_management_request", async ({ request }) => {
        const req = (await request.json()) as {
          method: string;
          path: string;
          body: unknown;
          headers: Record<string, string> | null;
        };
        managementCalls.push(req);

        if (req.method === "GET" && req.path === "/v8/management/plugins") {
          return HttpResponse.json({
            status: 200,
            headers: { version: "8.1.29", pluginSupport },
            body: {
              plugins_enabled: pluginsEnabled,
              plugins_dir: "/cpa/plugins",
              plugins: [
                {
                  id: "demo-ext",
                  path: "/cpa/plugins/demo-ext-v1.0.0.dll",
                  configured: true,
                  registered: true,
                  enabled: true,
                  effective_enabled: true,
                  supports_oauth: true,
                  supports_quota: true,
                  runtime_generation: 42,
                  artifact_sha256: "a".repeat(64),
                  config_fields: [
                    {
                      name: "region",
                      type: "string",
                      default: "us",
                      description: "API region",
                    },
                  ],
                  management_routes: [{ method: "GET", path: "/v0/management/demo/ping" }],
                  metadata: {
                    name: "Demo Extension",
                    version: "1.0.0",
                    author: "Tester",
                  },
                },
              ],
            },
          });
        }

        if (
          req.method === "GET" &&
          req.path === "/v8/management/config/plugins/configs/demo-ext"
        ) {
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: { enabled: true, region: "eu" },
          });
        }

        if (req.method === "GET" && req.path.startsWith("/v8/management/plugins/store")) {
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: {
              plugins_enabled: pluginsEnabled,
              plugins_dir: "/cpa/plugins",
              sources: [{ id: "official", name: "Official", url: "https://example.test" }],
              plugins: [
                {
                  store_id: "official:new-oauth",
                  source_id: "official",
                  source_name: "Official",
                  source_url: "https://example.test",
                  id: "new-oauth",
                  name: "New OAuth Provider",
                  description: "Adds another OAuth channel",
                  author: "Community",
                  version: "2.1.0",
                  installed: false,
                  enabled: false,
                  effective_enabled: false,
                  registered: false,
                  update_available: false,
                },
              ],
            },
          });
        }

        if (
          req.method === "POST" &&
          req.path.startsWith("/v8/management/plugins/store/new-oauth/install")
        ) {
          return HttpResponse.json({
            status: 200,
            headers: {},
            body: {
              status: "ok",
              id: "new-oauth",
              version: "2.1.0",
              restart_required: true,
            },
          });
        }

        return HttpResponse.json({
          status: 200,
          headers: {},
          body: { status: "ok", pong: true },
        });
      }),
    );
  });

  it("manages installed plugin config, invokes plugin route with security headers, and installs from store", async () => {
    const user = userEvent.setup();
    const client = createTestQueryClient();
    render(
      <QueryClientProvider client={client}>
        <CpaPluginsPage />
      </QueryClientProvider>,
    );

    expect(await screen.findByText("Demo Extension")).toBeInTheDocument();

    // Open dynamic config dialog and save
    await user.click(screen.getByRole("button", { name: "cpaPlugins.configure" }));
    const regionInput = await screen.findByDisplayValue("eu");
    await user.clear(regionInput);
    await user.type(regionInput, "ap");
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => {
      expect(
        managementCalls.some(
          (c) =>
            c.method === "PUT" &&
            c.path === "/v8/management/config/plugins/configs/demo-ext" &&
            (c.body as Record<string, unknown>)?.region === "ap",
        ),
      ).toBe(true);
    });

    // Open plugin routes dialog and invoke with generation + sha256 headers
    await user.click(screen.getByRole("button", { name: "cpaPlugins.routes.button" }));
    await user.click(await screen.findByText("/v0/management/demo/ping"));
    await user.click(screen.getByRole("button", { name: "cpaPlugins.routes.invoke" }));

    await waitFor(() => {
      const routeCall = managementCalls.find((c) =>
        c.path.startsWith("/v8/management/plugin-routes/demo-ext/"),
      );
      expect(routeCall).toBeDefined();
      expect(routeCall?.headers).toMatchObject({
        "X-CPA-Plugin-Generation": "42",
        "X-CPA-Plugin-SHA256": "a".repeat(64),
      });
    });

    await user.click(screen.getByRole("button", { name: "common.close" }));

    // Switch to store tab and install plugin
    await user.click(screen.getByRole("tab", { name: "cpaPlugins.tabs.store" }));
    expect(await screen.findByText("New OAuth Provider")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "cpaPlugins.store.install" }));

    await waitFor(() => {
      expect(
        managementCalls.some(
          (c) =>
            c.method === "POST" &&
            c.path.startsWith("/v8/management/plugins/store/new-oauth/install"),
        ),
      ).toBe(true);
    });
    expect(
      await screen.findByText("cpaPlugins.restartRequiredHint"),
    ).toBeInTheDocument();
  });


  it("blocks local and store installs when CPA plugins are globally disabled", async () => {
    const user = userEvent.setup();
    pluginsEnabled = false;
    server.use(
      http.post("http://tauri.local/get_cpa_resident_status", () =>
        HttpResponse.json({
          state: "running",
          running: true,
          capabilities: { localPluginInstall: true, restart: true },
          pluginSupport: true,
          pluginsEnabled: false,
        }),
      ),
    );

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <CpaPluginsPage />
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("cpaPlugins.disabledEngine"),
    ).toBeInTheDocument();
    expect(
      screen
        .getAllByRole("button", { name: "cpaPlugins.importLocal" })
        .every((button) => button.hasAttribute("disabled")),
    ).toBe(true);

    await user.click(
      screen.getByRole("tab", { name: "cpaPlugins.tabs.store" }),
    );
    const installButton = await screen.findByRole("button", {
      name: "cpaPlugins.store.install",
    });
    expect(installButton).toBeDisabled();
    await user.click(installButton);
    expect(
      managementCalls.some((call) =>
        call.path.startsWith("/v8/management/plugins/store/new-oauth/install"),
      ),
    ).toBe(false);
  });

  it("blocks plugin installation when the CPA build does not support plugins", async () => {
    pluginSupport = false;
    server.use(
      http.post("http://tauri.local/get_cpa_resident_status", () =>
        HttpResponse.json({
          state: "running",
          running: true,
          capabilities: { localPluginInstall: true, restart: true },
          pluginSupport: false,
          pluginsEnabled: true,
        }),
      ),
    );

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <CpaPluginsPage />
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("cpaPlugins.unsupportedEngine"),
    ).toBeInTheDocument();
    expect(
      (
        await screen.findAllByRole("button", {
          name: "cpaPlugins.importLocal",
        })
      ).every((button) => button.hasAttribute("disabled")),
    ).toBe(true);
  });
});
