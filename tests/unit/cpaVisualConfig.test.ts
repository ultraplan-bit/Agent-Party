import { describe, expect, it } from "vitest";
import {
  buildCpaVisualConfigPatch,
  parseCpaVisualConfig,
  validateCpaVisualConfig,
} from "@/components/settings/cpaVisualConfigModel";
import { compilePayloadRulesSection } from "@/components/settings/CpaPayloadRulesEditor";
import {
  generateSecureCpaApiKey,
  isValidCpaApiKey,
} from "@/components/settings/CpaAccessKeysPanel";

describe("CPA Visual Config model (CPAMP parity)", () => {
  it("parses full CPA v8 config sections cleanly", () => {
    const parsed = parseCpaVisualConfig({
      server: {
        "commercial-mode": true,
        tls: {
          enable: true,
          cert: "/etc/ssl/cert.pem",
          key: "/etc/ssl/key.pem",
        },
      },
      management: {
        "allow-remote": true,
        "secret-key": "hashed-secret",
        "disable-control-panel": false,
        "disable-auto-update-panel": true,
        "panel-github-repository": "https://github.com/cpamp-hq/cpamp",
      },
      requests: {
        "proxy-url": "socks5://127.0.0.1:1080",
        "passthrough-headers": true,
      },
      observability: {
        usage: {
          "usage-statistics-enabled": true,
          "redis-usage-queue-retention-seconds": 600,
        },
        pprof: {
          enable: true,
          addr: "127.0.0.1:9999",
        },
      },
      oauth: {
        "auth-dir": "/data/auth",
        "auth-auto-refresh-workers": 4,
        providers: {
          aistudio: { "ws-auth": false },
          antigravity: {
            "signature-cache-enabled": false,
            "signature-bypass-strict": true,
            "antigravity-credits": true,
          },
          codex: {
            "identity-confuse": true,
            "header-defaults": {
              "user-agent": "codex-custom/1.0",
              "beta-features": "feat_x",
            },
          },
        },
      },
      "quota-exceeded": {
        "switch-project": false,
        "switch-preview-model": false,
      },
      plugins: {
        enabled: true,
        dir: "/data/plugins",
        "store-sources": ["https://registry.example.com/index.json"],
        "store-auth": [
          {
            match: "https://registry.example.com/*",
            "apply-to": ["registry", "artifact"],
            type: "bearer",
            "token-env": "REG_TOKEN",
            "allow-insecure": true,
          },
        ],
      },
      multimedia: {
        "disable-image-generation": "passthrough",
        "gpt-image-2-base-model": "gpt-image-2-hd",
        "video-result-auth-cache-ttl": "45m",
      },
      upstream: {
        claude: {
          "disable-claude-cloak-mode": true,
          "header-defaults": {
            "user-agent": "claude-cli/2.1.0",
            "package-version": "0.55.0",
            "runtime-version": "v22.14.0",
            os: "Linux",
            arch: "amd64",
            timeout: "600",
            "stabilize-device-profile": true,
          },
        },
      },
    });

    expect(parsed.commercialMode).toBe(true);
    expect(parsed.tlsEnable).toBe(true);
    expect(parsed.tlsCert).toBe("/etc/ssl/cert.pem");
    expect(parsed.rmSecretKeyConfigured).toBe(true);
    expect(parsed.rmPanelRepo).toBe("https://github.com/cpamp-hq/cpamp");
    expect(parsed.proxyUrl).toBe("socks5://127.0.0.1:1080");
    expect(parsed.redisUsageQueueRetentionSeconds).toBe("600");
    expect(parsed.pprofEnable).toBe(true);
    expect(parsed.pprofAddr).toBe("127.0.0.1:9999");
    expect(parsed.authAutoRefreshWorkers).toBe("4");
    expect(parsed.wsAuth).toBe(false);
    expect(parsed.disableImageGeneration).toBe("passthrough");
    expect(parsed.gptImage2BaseModel).toBe("gpt-image-2-hd");
    expect(parsed.videoResultAuthCacheTtl).toBe("45m");
    expect(parsed.claudePackageVersion).toBe("0.55.0");
    expect(parsed.claudeStabilizeDeviceProfile).toBe(true);
    expect(parsed.codexUserAgent).toBe("codex-custom/1.0");
    expect(parsed.pluginStoreAuth).toHaveLength(1);
    expect(parsed.pluginStoreAuth[0].tokenEnv).toBe("REG_TOKEN");
  });

  it("emits only dirty fields and guards local-only managed sections", () => {
    const baseline = parseCpaVisualConfig({});
    const draft = {
      ...baseline,
      proxyUrl: "http://127.0.0.1:7890",
      rmAllowRemote: true,
      rmSecretKeyAction: "replace" as const,
      rmSecretKey: "new-secret",
      authDir: "/hacked/dir",
      pluginsDir: "/hacked/plugins",
      disableImageGeneration: "chat" as const,
      claudeStabilizeDeviceProfile: true,
      claudeOs: "MacOS",
      codexUserAgent: "codex/2.0",
    };

    // Local mode must NOT emit management.*, oauth.auth-dir, or plugins.dir
    const localPatch = buildCpaVisualConfigPatch(baseline, draft, {
      isRemoteMode: false,
    });
    expect(localPatch).toEqual({
      requests: { "proxy-url": "http://127.0.0.1:7890" },
      multimedia: { "disable-image-generation": "chat" },
      upstream: {
        claude: {
          "header-defaults": {
            os: "MacOS",
            "stabilize-device-profile": true,
          },
        },
      },
      oauth: {
        providers: {
          codex: {
            "header-defaults": {
              "user-agent": "codex/2.0",
            },
          },
        },
      },
    });
    expect(localPatch.management).toBeUndefined();

    // Remote mode emits management.*, oauth.auth-dir, plugins.dir
    const remotePatch = buildCpaVisualConfigPatch(baseline, draft, {
      isRemoteMode: true,
    });
    expect(remotePatch.management).toEqual({
      "allow-remote": true,
      "secret-key": "new-secret",
    });
    expect((remotePatch.oauth as Record<string, unknown>)["auth-dir"]).toBe(
      "/hacked/dir",
    );
    expect((remotePatch.plugins as Record<string, unknown>).dir).toBe(
      "/hacked/plugins",
    );
  });

  it("validates integer fields and required replacement secret key", () => {
    const baseline = parseCpaVisualConfig({});
    const errs = validateCpaVisualConfig({
      ...baseline,
      authAutoRefreshWorkers: "-2",
      redisUsageQueueRetentionSeconds: "abc",
      rmSecretKeyAction: "replace",
      rmSecretKey: "   ",
    });
    expect(errs.authAutoRefreshWorkers).toBeDefined();
    expect(errs.redisUsageQueueRetentionSeconds).toBeDefined();
    expect(errs.rmSecretKey).toBeDefined();
  });
});

describe("Payload rules advanced matchers & API key helpers", () => {
  it("compiles from-protocol, headers, match, not-match, exist, and not-exist", () => {
    const compiled = compilePayloadRulesSection("override", [
      {
        models: [
          {
            name: "claude-*",
            protocol: "claude",
            fromProtocol: "openai",
            headers: [{ name: "X-Client", value: "cursor*" }],
            match: [{ path: "stream", kind: "boolean", value: "true" }],
            notMatch: [{ path: "temperature", kind: "number", value: "0" }],
            exist: "tools, system",
            notExist: "thinking.type",
          },
        ],
        params: [{ path: "thinking.type", kind: "string", value: "enabled" }],
        filterPaths: "",
      },
    ]);

    expect(compiled.ok).toBe(true);
    if (compiled.ok) {
      expect(compiled.value).toEqual([
        {
          models: [
            {
              name: "claude-*",
              protocol: "claude",
              "from-protocol": "openai",
              headers: { "X-Client": "cursor*" },
              match: [{ stream: true }],
              "not-match": [{ temperature: 0 }],
              exist: ["tools", "system"],
              "not-exist": ["thinking.type"],
            },
          ],
          params: { "thinking.type": "enabled" },
        },
      ]);
    }
  });

  it("validates and generates secure CPA access API keys", () => {
    const generated = generateSecureCpaApiKey();
    expect(generated.startsWith("sk-cpa-")).toBe(true);
    expect(isValidCpaApiKey(generated)).toBe(true);
    expect(isValidCpaApiKey("sk-has space")).toBe(false);
    expect(isValidCpaApiKey("")).toBe(false);
  });
});
