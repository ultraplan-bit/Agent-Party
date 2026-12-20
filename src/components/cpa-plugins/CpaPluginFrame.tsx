import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertCircle, Loader2 } from "lucide-react";
import { cpaApi } from "@/lib/api/cpa";
import {
  cpaManagementApi,
  type CpaHttpMethod,
  type CpaPluginEntry,
} from "@/lib/api/cpaManagement";
import { extractErrorMessage } from "@/utils/errorUtils";

export interface CpaPluginFrameContext {
  accountName?: string;
  authIndex?: string;
  provider?: string;
  tabId?: string;
}

interface CpaPluginFrameProps {
  plugin: CpaPluginEntry;
  entryPath: string;
  context?: CpaPluginFrameContext;
  className?: string;
}

const BRIDGE_CHANNEL = "ap-cpa-plugin-host-v1";

function normalizePluginSubpath(rawPath: string): string {
  return rawPath
    .trim()
    .replace(/^\/v8\/management\/plugin-routes\/[^/]+\//i, "")
    .replace(/^\/v0\/management\//i, "")
    .replace(/^\/+/, "");
}

function buildBridgeShimScript(
  plugin: CpaPluginEntry,
  theme: "light" | "dark",
  locale: string,
  context?: CpaPluginFrameContext,
): string {
  const safeContext = JSON.stringify({
    version: 1,
    mode: "panel-lite",
    pluginId: plugin.id,
    managementBase: "/v8/management",
    pluginConfigUrl: `/v8/management/config/plugins/configs/${encodeURIComponent(plugin.id)}`,
    pluginRouteBase:
      plugin.runtime_generation != null
        ? `/v8/management/plugin-routes/${encodeURIComponent(plugin.id)}`
        : null,
    runtimeGeneration: plugin.runtime_generation ?? null,
    artifactSha256: plugin.artifact_sha256 ?? null,
    headers: {},
    managementRoutes: plugin.management_routes ?? [],
    credentials: "omit",
    capabilities:
      plugin.runtime_generation != null
        ? ["config", "plugin-routes", "host-request"]
        : ["config", "host-request"],
    bridgeRevision: 1,
    theme,
    locale,
    account: context ?? null,
  });

  return `<script>
(function () {
  var CHANNEL = ${JSON.stringify(BRIDGE_CHANNEL)};
  var BRIDGE_CTX = Object.freeze(${safeContext});
  var seq = 0;
  var pending = new Map();

  function applyTheme(t, loc) {
    try {
      document.documentElement.dataset.theme = t;
      document.documentElement.classList.toggle('dark', t === 'dark');
      if (loc) document.documentElement.lang = loc;
    } catch (_) {}
  }
  applyTheme(BRIDGE_CTX.theme, BRIDGE_CTX.locale);

  window.addEventListener('message', function (ev) {
    var msg = ev && ev.data;
    if (!msg || msg.channel !== CHANNEL) return;
    if (msg.type === 'host-state') {
      applyTheme(msg.theme || 'light', msg.locale || 'zh');
      window.dispatchEvent(new CustomEvent('cpamp:host-state', { detail: msg }));
      return;
    }
    if (msg.type === 'response' && pending.has(msg.id)) {
      var entry = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) {
        entry.reject(new Error(msg.error));
      } else {
        entry.resolve(msg.response);
      }
    }
  });

  var facade = Object.freeze({
    version: 1,
    getBridgeContext: function () { return BRIDGE_CTX; },
    request: function (_win, req) {
      return new Promise(function (resolve, reject) {
        var id = ++seq;
        pending.set(id, { resolve: resolve, reject: reject });
        window.parent.postMessage({
          channel: CHANNEL,
          type: 'request',
          id: id,
          request: req
        }, '*');
      });
    }
  });

  window.__CPAMP_PLUGIN_HOST__ = facade;
  window.__AP_PLUGIN_CONTEXT__ = BRIDGE_CTX;
})();
</script>`;
}

function injectBridgeIntoHtml(
  rawHtml: string,
  shimScript: string,
  theme: "light" | "dark",
): string {
  const themeStyle = `<style>
:root { color-scheme: ${theme}; }
html, body { margin: 0; font-family: system-ui, -apple-system, sans-serif; }
</style>`;
  const injection = `${themeStyle}${shimScript}`;
  if (/<head[^>]*>/i.test(rawHtml)) {
    return rawHtml.replace(/<head[^>]*>/i, (match) => `${match}${injection}`);
  }
  if (/<html[^>]*>/i.test(rawHtml)) {
    return rawHtml.replace(
      /<html[^>]*>/i,
      (match) => `${match}<head>${injection}</head>`,
    );
  }
  return `<!DOCTYPE html><html><head><meta charset="utf-8">${injection}</head><body>${rawHtml}</body></html>`;
}

/**
 * Sandboxed CPA plugin UI renderer implementing Host Bridge v1.
 * Management secrets remain strictly in Rust; iframe requests are proxied via postMessage -> Tauri IPC.
 */
export function CpaPluginFrame({
  plugin,
  entryPath,
  context,
  className,
}: CpaPluginFrameProps) {
  const { t, i18n } = useTranslation();
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const [srcDoc, setSrcDoc] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const theme: "light" | "dark" =
    typeof document !== "undefined" &&
    document.documentElement.classList.contains("dark")
      ? "dark"
      : "light";
  const locale = i18n.language || "zh";

  const cleanEntry = useMemo(() => {
    const base = normalizePluginSubpath(entryPath);
    if (!context?.authIndex && !context?.accountName) return base;
    const qs = new URLSearchParams();
    if (context.authIndex) qs.set("auth_index", context.authIndex);
    if (context.accountName) qs.set("name", context.accountName);
    if (context.provider) qs.set("provider", context.provider);
    return base.includes("?") ? `${base}&${qs.toString()}` : `${base}?${qs.toString()}`;
  }, [entryPath, context?.authIndex, context?.accountName, context?.provider]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setSrcDoc(null);

    const loadHtml = async () => {
      try {
        const resp = await cpaManagementApi.invokePluginRoute<unknown>(
          plugin,
          "GET",
          cleanEntry,
        );
        if (cancelled) return;
        if (resp.status < 200 || resp.status >= 300) {
          throw new Error(`插件页面加载失败 (HTTP ${resp.status})`);
        }
        const rawHtml =
          typeof resp.body === "string"
            ? resp.body
            : `<pre style="padding:12px;font-family:monospace;white-space:pre-wrap">${JSON.stringify(resp.body, null, 2)}</pre>`;
        const shim = buildBridgeShimScript(plugin, theme, locale, context);
        setSrcDoc(injectBridgeIntoHtml(rawHtml, shim, theme));
      } catch (err) {
        if (!cancelled) {
          setError(extractErrorMessage(err) || "无法加载插件界面");
        }
      } finally {
        if (!cancelled) setLoading(false);
      }
    };

    void loadHtml();
    return () => {
      cancelled = true;
    };
  }, [plugin.id, plugin.runtime_generation, plugin.artifact_sha256, cleanEntry, theme, locale, context]);

  // Listen for Host Bridge v1 postMessage requests from the sandboxed iframe
  useEffect(() => {
    const onMessage = async (event: MessageEvent) => {
      const iframeWin = iframeRef.current?.contentWindow;
      if (!iframeWin || event.source !== iframeWin) return;
      const msg = event.data;
      if (!msg || msg.channel !== BRIDGE_CHANNEL || msg.type !== "request") {
        return;
      }
      const reqId = msg.id;
      const req = msg.request as {
        target?: "config" | "route";
        method?: string;
        path?: string;
        query?: string | Record<string, string | string[]>;
        headers?: Record<string, string>;
        body?: string;
      };

      const reply = (payload: { response?: unknown; error?: string }) => {
        iframeWin.postMessage(
          {
            channel: BRIDGE_CHANNEL,
            type: "response",
            id: reqId,
            ...payload,
          },
          "*",
        );
      };

      try {
        const method = (req?.method || "GET").toUpperCase() as CpaHttpMethod;
        let parsedBody: unknown = undefined;
        if (typeof req?.body === "string" && req.body.trim()) {
          try {
            parsedBody = JSON.parse(req.body);
          } catch {
            parsedBody = req.body;
          }
        }

        if (req?.target === "config") {
          const resp = await cpaApi.managementRequest<unknown>(
            method,
            `/v8/management/config/plugins/configs/${encodeURIComponent(plugin.id)}`,
            parsedBody,
            req.headers,
          );
          reply({
            response: {
              ok: resp.status >= 200 && resp.status < 300,
              status: resp.status,
              statusText: "",
              etag: resp.headers.etag ?? null,
              contentType: "application/json",
              headers: {},
              body:
                typeof resp.body === "string"
                  ? resp.body
                  : JSON.stringify(resp.body),
              errorCode: null,
            },
          });
          return;
        }

        if (req?.target === "route" && typeof req.path === "string") {
          let sub = normalizePluginSubpath(req.path);
          if (typeof req.query === "string" && req.query.trim()) {
            const q = req.query.replace(/^\?/, "");
            sub = sub.includes("?") ? `${sub}&${q}` : `${sub}?${q}`;
          } else if (req.query && typeof req.query === "object") {
            const sp = new URLSearchParams();
            for (const [k, v] of Object.entries(req.query)) {
              if (Array.isArray(v)) v.forEach((item) => sp.append(k, item));
              else sp.set(k, v);
            }
            const qs = sp.toString();
            if (qs) sub = sub.includes("?") ? `${sub}&${qs}` : `${sub}?${qs}`;
          }
          const resp = await cpaManagementApi.invokePluginRoute<unknown>(
            plugin,
            method,
            sub,
            parsedBody,
          );
          reply({
            response: {
              ok: resp.status >= 200 && resp.status < 300,
              status: resp.status,
              statusText: "",
              etag: resp.headers.etag ?? null,
              contentType:
                typeof resp.body === "string" ? "text/plain" : "application/json",
              headers: {},
              body:
                typeof resp.body === "string"
                  ? resp.body
                  : JSON.stringify(resp.body),
              errorCode: null,
            },
          });
          return;
        }

        reply({ error: "Unsupported plugin bridge request target" });
      } catch (err) {
        reply({ error: extractErrorMessage(err) || "Plugin bridge request failed" });
      }
    };

    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [plugin]);

  if (loading) {
    return (
      <div className="flex h-64 items-center justify-center text-caption text-fg-2">
        <Loader2 className="me-2 h-4 w-4 animate-spin" />
        {t("common.loading")}
      </div>
    );
  }

  if (error) {
    return (
      <div
        role="alert"
        className="flex items-start gap-2 rounded-panel border border-danger/40 bg-danger/5 p-4 text-caption text-danger-text"
      >
        <AlertCircle className="mt-0.5 h-4 w-4 shrink-0" />
        <span className="break-words">{error}</span>
      </div>
    );
  }

  return (
    <iframe
      ref={iframeRef}
      title={`CPA Plugin ${plugin.id}`}
      srcDoc={srcDoc ?? ""}
      sandbox="allow-scripts allow-forms allow-downloads allow-popups"
      className={
        className ||
        "h-[460px] w-full rounded-md border border-border bg-surface"
      }
    />
  );
}
