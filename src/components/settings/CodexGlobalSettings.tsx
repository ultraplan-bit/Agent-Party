import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Button } from "@/components/ui/button";
import { settingsApi, type CodexGlobalSettings } from "@/lib/api";
import { toast } from "@/lib/toast";
import { SettingsRow } from "@/components/settings/SettingsLayout";

type Change = {
  path: string[];
  value: string | boolean | number | null;
};

const APPROVAL_OPTIONS = ["on-request", "never"] as const;
const SANDBOX_OPTIONS = [
  "read-only",
  "workspace-write",
  "danger-full-access",
] as const;
const PERSONALITY_OPTIONS = ["none", "friendly", "pragmatic"] as const;
const SERVICE_TIER_OPTIONS = ["fast"] as const;
const DEDICATED_FEATURE_KEYS = new Set(["local_thread_store_compression"]);

export function CodexGlobalSettingsPanel({
  codexConfigDir,
}: {
  codexConfigDir?: string;
}) {
  const { t } = useTranslation();
  const translateRef = useRef(t);
  translateRef.current = t;
  const [settings, setSettings] = useState<CodexGlobalSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const [featureKey, setFeatureKey] = useState("");
  const [featureValue, setFeatureValue] = useState(true);
  const [featureDraft, setFeatureDraft] = useState<Record<string, boolean>>({});
  const [threadLimitDraft, setThreadLimitDraft] = useState("");

  useEffect(() => {
    let cancelled = false;
    void settingsApi
      .getCodexGlobalSettings()
      .then((loaded) => {
        if (cancelled) return;
        setSettings(loaded);
        setFeatureDraft(loaded.features ?? {});
        setThreadLimitDraft(
          loaded.maxConcurrentThreadsPerSession?.toString() ?? "",
        );
      })
      .catch(() => {
        if (!cancelled)
          toast.error(translateRef.current("settings.codexGlobal.loadFailed"));
      });
    return () => {
      cancelled = true;
    };
  }, [codexConfigDir]);

  const update = async (changes: Change[]) => {
    setSaving(true);
    try {
      const next = await settingsApi.setCodexGlobalSettings(changes);
      setSettings(next);
      setFeatureDraft(next.features ?? {});
      setThreadLimitDraft(
        next.maxConcurrentThreadsPerSession?.toString() ?? "",
      );
    } catch (error) {
      console.error("Failed to update Codex global settings", error);
      setFeatureDraft(settings?.features ?? {});
      setThreadLimitDraft(
        settings?.maxConcurrentThreadsPerSession?.toString() ?? "",
      );
      toast.error(t("settings.codexGlobal.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  const approvalValue = settings?.approvalPolicy ?? "__unset__";
  const sandboxValue = settings?.sandboxMode ?? "__unset__";
  const personalityValue = settings?.personality ?? "__unset__";
  const serviceTierValue = settings?.serviceTier ?? "__unset__";
  const agentsEnabledValue =
    settings?.agentsEnabled === undefined
      ? "__unset__"
      : String(settings.agentsEnabled);
  const knownFeatures = useMemo(
    () =>
      Object.entries(featureDraft).filter(
        ([key]) => !DEDICATED_FEATURE_KEYS.has(key),
      ),
    [featureDraft],
  );
  const optionWithCurrent = (options: readonly string[], current: string) =>
    current !== "__unset__" && !options.includes(current)
      ? [...options, current]
      : options;

  if (!settings) return null;

  return (
    <div className="space-y-3 border-t border-border px-4 py-4">
      <div className="text-sm font-medium">
        {t("settings.codexGlobal.title")}
      </div>
      <p className="text-xs leading-relaxed text-fg-2">
        {t("settings.codexGlobal.description")}
      </p>
      {settings.approvalPolicyRawToml && (
        <p className="rounded-md bg-subtle px-3 py-2 text-xs text-fg-2">
          {t("settings.codexGlobal.advancedApprovalPolicy")}
        </p>
      )}
      <div className="divide-y divide-border/80 overflow-hidden rounded-panel border border-border/80">
        <SettingsRow
          label={t("settings.codexGlobal.approvalPolicy")}
          help={{
            title: t("settings.codexGlobal.approvalPolicy"),
            body: t("settings.codexGlobal.approvalPolicyHelp"),
          }}
        >
          <Select
            value={approvalValue}
            disabled={saving || Boolean(settings.approvalPolicyRawToml)}
            onValueChange={(value) =>
              void update([
                {
                  path: ["approval_policy"],
                  value: value === "__unset__" ? null : value,
                },
              ])
            }
          >
            <SelectTrigger
              aria-label={t("settings.codexGlobal.approvalPolicy")}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__unset__">
                {t("settings.codexGlobal.unset")}
              </SelectItem>
              {optionWithCurrent(APPROVAL_OPTIONS, approvalValue).map(
                (value) => (
                  <SelectItem
                    key={value}
                    value={value}
                    disabled={
                      !APPROVAL_OPTIONS.includes(
                        value as (typeof APPROVAL_OPTIONS)[number],
                      )
                    }
                  >
                    {value}
                  </SelectItem>
                ),
              )}
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow
          label={t("settings.codexGlobal.sandboxMode")}
          help={{
            title: t("settings.codexGlobal.sandboxMode"),
            body: t("settings.codexGlobal.sandboxModeHelp"),
          }}
        >
          <Select
            value={sandboxValue}
            disabled={saving}
            onValueChange={(value) =>
              void update([
                {
                  path: ["sandbox_mode"],
                  value: value === "__unset__" ? null : value,
                },
              ])
            }
          >
            <SelectTrigger aria-label={t("settings.codexGlobal.sandboxMode")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__unset__">
                {t("settings.codexGlobal.unset")}
              </SelectItem>
              {optionWithCurrent(SANDBOX_OPTIONS, sandboxValue).map((value) => (
                <SelectItem
                  key={value}
                  value={value}
                  disabled={
                    !SANDBOX_OPTIONS.includes(
                      value as (typeof SANDBOX_OPTIONS)[number],
                    )
                  }
                >
                  {value}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow
          label={t("settings.codexGlobal.personality")}
          help={{
            title: t("settings.codexGlobal.personality"),
            body: t("settings.codexGlobal.personalityHelp"),
          }}
        >
          <Select
            value={personalityValue}
            disabled={saving}
            onValueChange={(value) =>
              void update([
                {
                  path: ["personality"],
                  value: value === "__unset__" ? null : value,
                },
              ])
            }
          >
            <SelectTrigger aria-label={t("settings.codexGlobal.personality")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__unset__">
                {t("settings.codexGlobal.unset")}
              </SelectItem>
              {optionWithCurrent(PERSONALITY_OPTIONS, personalityValue).map(
                (value) => (
                  <SelectItem
                    key={value}
                    value={value}
                    disabled={
                      !PERSONALITY_OPTIONS.includes(
                        value as (typeof PERSONALITY_OPTIONS)[number],
                      )
                    }
                  >
                    {value}
                  </SelectItem>
                ),
              )}
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow
          label={t("settings.codexGlobal.serviceTier")}
          help={{
            title: t("settings.codexGlobal.serviceTier"),
            body: t("settings.codexGlobal.serviceTierHelp"),
          }}
        >
          <Select
            value={serviceTierValue}
            disabled={saving}
            onValueChange={(value) =>
              void update([
                {
                  path: ["service_tier"],
                  value: value === "__unset__" ? null : value,
                },
              ])
            }
          >
            <SelectTrigger aria-label={t("settings.codexGlobal.serviceTier")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__unset__">
                {t("settings.codexGlobal.unset")}
              </SelectItem>
              {optionWithCurrent(SERVICE_TIER_OPTIONS, serviceTierValue).map(
                (value) => (
                  <SelectItem
                    key={value}
                    value={value}
                    disabled={
                      !SERVICE_TIER_OPTIONS.includes(
                        value as (typeof SERVICE_TIER_OPTIONS)[number],
                      )
                    }
                  >
                    {value}
                  </SelectItem>
                ),
              )}
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow
          label={t("settings.codexGlobal.agentsEnabled")}
          help={{
            title: t("settings.codexGlobal.agentsEnabled"),
            body: t("settings.codexGlobal.agentsEnabledHelp"),
          }}
        >
          <Select
            value={agentsEnabledValue}
            disabled={saving}
            onValueChange={(value) =>
              void update([
                {
                  path: ["agents", "enabled"],
                  value: value === "__unset__" ? null : value === "true",
                },
              ])
            }
          >
            <SelectTrigger aria-label={t("settings.codexGlobal.agentsEnabled")}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="__unset__">
                {t("settings.codexGlobal.unset")}
              </SelectItem>
              <SelectItem value="true">
                {t("settings.codexGlobal.enabled")}
              </SelectItem>
              <SelectItem value="false">
                {t("settings.codexGlobal.disabled")}
              </SelectItem>
            </SelectContent>
          </Select>
        </SettingsRow>
        <SettingsRow
          label={t("settings.codexGlobal.maxConcurrentThreads")}
          help={{
            title: t("settings.codexGlobal.maxConcurrentThreads"),
            body: t("settings.codexGlobal.maxConcurrentThreadsHelp"),
          }}
        >
          <Input
            aria-label={t("settings.codexGlobal.maxConcurrentThreads")}
            type="number"
            min={1}
            value={threadLimitDraft}
            disabled={saving}
            onChange={(event) => setThreadLimitDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") event.currentTarget.blur();
            }}
            onBlur={() => {
              const trimmed = threadLimitDraft.trim();
              if (!trimmed) {
                if (settings.maxConcurrentThreadsPerSession !== undefined) {
                  void update([
                    {
                      path: ["agents", "max_concurrent_threads_per_session"],
                      value: null,
                    },
                  ]);
                }
                return;
              }
              const value = Number(trimmed);
              if (
                Number.isInteger(value) &&
                value > 0 &&
                value !== settings.maxConcurrentThreadsPerSession
              ) {
                void update([
                  {
                    path: ["agents", "max_concurrent_threads_per_session"],
                    value,
                  },
                ]);
              } else if (!Number.isInteger(value) || value < 1) {
                setThreadLimitDraft(
                  settings.maxConcurrentThreadsPerSession?.toString() ?? "",
                );
              }
            }}
          />
        </SettingsRow>
        {knownFeatures.map(([key, enabled]) => (
          <SettingsRow
            key={key}
            label={`[features] ${key}`}
            help={{
              title: t("settings.codexGlobal.featureFlagTitle", { key }),
              body: t("settings.codexGlobal.featureFlagHelp", { key }),
            }}
          >
            <Switch
              aria-label={key}
              checked={enabled}
              disabled={saving}
              onCheckedChange={(value) => {
                const next = { ...featureDraft, [key]: value };
                setFeatureDraft(next);
                void update([{ path: ["features", key], value }]);
              }}
            />
          </SettingsRow>
        ))}
        <SettingsRow
          label={t("settings.codexGlobal.addFeature")}
          help={{
            title: t("settings.codexGlobal.addFeature"),
            body: t("settings.codexGlobal.addFeatureHelp"),
          }}
        >
          <div className="flex w-full gap-2">
            <Input
              aria-label={t("settings.codexGlobal.featureKey")}
              value={featureKey}
              onChange={(event) => setFeatureKey(event.target.value)}
              placeholder="feature_key"
            />
            <Switch
              aria-label={t("settings.codexGlobal.featureValue")}
              checked={featureValue}
              onCheckedChange={setFeatureValue}
            />
            <Button
              variant="outline"
              size="compact"
              disabled={saving || !featureKey.trim()}
              onClick={() => {
                const key = featureKey.trim();
                setFeatureKey("");
                void update([{ path: ["features", key], value: featureValue }]);
              }}
            >
              {t("common.add")}
            </Button>
          </div>
        </SettingsRow>
      </div>
      {settings.legacyMaxThreads !== undefined && (
        <p className="text-xs text-fg-2">
          {t("settings.codexGlobal.legacyMaxThreads", {
            value: settings.legacyMaxThreads,
          })}
        </p>
      )}
    </div>
  );
}
