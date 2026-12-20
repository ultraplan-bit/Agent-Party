import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, Plus, Save, SlidersHorizontal, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { PageTabs } from "@/components/ui/page-tabs";
import type {
  CpaPayloadConfig,
  CpaPayloadFilterRule,
  CpaPayloadModelMatcher,
  CpaPayloadRawRule,
  CpaPayloadRule,
} from "@/lib/api/cpa";
import { usePatchCpaConfig } from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaPayloadRulesEditorProps {
  payloadConfig?: CpaPayloadConfig;
  disabled?: boolean;
}

type PayloadSectionKey =
  | "default"
  | "default-raw"
  | "override"
  | "override-raw"
  | "filter";

type ValueKind = "string" | "number" | "boolean" | "json";

interface ParamEntryDraft {
  path: string;
  kind: ValueKind;
  value: string;
}

interface RuleDraft {
  models: Array<{ name: string; protocol: string }>;
  params: ParamEntryDraft[];
  filterPaths: string;
}

const PROTOCOLS = [
  "",
  "claude",
  "codex",
  "openai",
  "openai-response",
  "gemini",
  "gemini-cli",
  "antigravity",
];

const JSON_PATH_REGEX = /^[A-Za-z0-9_$-]+(\.[A-Za-z0-9_$-]+)*$/;

export function isValidPayloadJsonPath(path: string): boolean {
  return JSON_PATH_REGEX.test(path.trim());
}

function inferValueKind(value: unknown): { kind: ValueKind; text: string } {
  if (typeof value === "boolean") {
    return { kind: "boolean", text: value ? "true" : "false" };
  }
  if (typeof value === "number") {
    return { kind: "number", text: String(value) };
  }
  if (typeof value === "string") {
    return { kind: "string", text: value };
  }
  return { kind: "json", text: JSON.stringify(value) };
}

function toDrafts(
  section: PayloadSectionKey,
  config?: CpaPayloadConfig,
): RuleDraft[] {
  if (!config) return [];
  if (section === "filter") {
    return (config.filter ?? []).map((r) => ({
      models: (r.models ?? []).map((m) => ({
        name: m.name ?? "",
        protocol: m.protocol ?? "",
      })),
      params: [],
      filterPaths: (r.params ?? []).join(", "),
    }));
  }
  const rawList = config[section] ?? [];
  return rawList.map((r) => ({
    models: (r.models ?? []).map((m) => ({
      name: m.name ?? "",
      protocol: m.protocol ?? "",
    })),
    params: Object.entries(r.params ?? {}).map(([path, val]) => {
      if (section === "default-raw" || section === "override-raw") {
        return {
          path,
          kind: "json" as ValueKind,
          value: typeof val === "string" ? val : JSON.stringify(val),
        };
      }
      const inferred = inferValueKind(val);
      return { path, kind: inferred.kind, value: inferred.text };
    }),
    filterPaths: "",
  }));
}

export function compilePayloadRulesSection(
  section: PayloadSectionKey,
  drafts: RuleDraft[],
):
  | {
      ok: true;
      value:
        | CpaPayloadRule[]
        | CpaPayloadRawRule[]
        | CpaPayloadFilterRule[];
    }
  | { ok: false; error: string } {
  if (section === "filter") {
    const out: CpaPayloadFilterRule[] = [];
    for (let idx = 0; idx < drafts.length; idx += 1) {
      const rule = drafts[idx];
      const models: CpaPayloadModelMatcher[] = rule.models
        .map((m) => ({
          name: m.name.trim(),
          ...(m.protocol.trim() ? { protocol: m.protocol.trim() } : {}),
        }))
        .filter((m) => m.name.length > 0);
      if (models.length === 0) {
        return {
          ok: false,
          error: `规则 #${idx + 1} 至少需要一个模型匹配表达式`,
        };
      }
      const paths = rule.filterPaths
        .split(/[\n,]/)
        .map((p) => p.trim())
        .filter(Boolean);
      if (paths.length === 0) {
        return {
          ok: false,
          error: `规则 #${idx + 1} 至少需要一个待过滤的 JSON 路径`,
        };
      }
      for (const p of paths) {
        if (!isValidPayloadJsonPath(p)) {
          return {
            ok: false,
            error: `规则 #${idx + 1} 包含非法 JSON 路径 "${p}"`,
          };
        }
      }
      out.push({ models, params: paths });
    }
    return { ok: true, value: out };
  }

  const isRaw = section === "default-raw" || section === "override-raw";
  const out: Array<CpaPayloadRule | CpaPayloadRawRule> = [];
  for (let idx = 0; idx < drafts.length; idx += 1) {
    const rule = drafts[idx];
    const models: CpaPayloadModelMatcher[] = rule.models
      .map((m) => ({
        name: m.name.trim(),
        ...(m.protocol.trim() ? { protocol: m.protocol.trim() } : {}),
      }))
      .filter((m) => m.name.length > 0);
    if (models.length === 0) {
      return {
        ok: false,
        error: `规则 #${idx + 1} 至少需要一个模型匹配表达式`,
      };
    }
    const params: Record<string, unknown> = {};
    for (const entry of rule.params) {
      const path = entry.path.trim();
      if (!path) continue;
      if (!isValidPayloadJsonPath(path)) {
        return {
          ok: false,
          error: `规则 #${idx + 1} 包含非法 JSON 路径 "${path}"`,
        };
      }
      if (isRaw) {
        const rawText = entry.value.trim();
        try {
          JSON.parse(rawText);
        } catch {
          return {
            ok: false,
            error: `规则 #${idx + 1} 路径 "${path}" 的 Raw JSON 语法无效`,
          };
        }
        params[path] = rawText;
      } else {
        if (entry.kind === "string") {
          params[path] = entry.value;
        } else if (entry.kind === "number") {
          const n = Number(entry.value.trim());
          if (!Number.isFinite(n)) {
            return {
              ok: false,
              error: `规则 #${idx + 1} 路径 "${path}" 不是有效数字`,
            };
          }
          params[path] = n;
        } else if (entry.kind === "boolean") {
          const lower = entry.value.trim().toLowerCase();
          if (lower !== "true" && lower !== "false") {
            return {
              ok: false,
              error: `规则 #${idx + 1} 路径 "${path}" 布尔值需为 true 或 false`,
            };
          }
          params[path] = lower === "true";
        } else {
          try {
            params[path] = JSON.parse(entry.value);
          } catch {
            return {
              ok: false,
              error: `规则 #${idx + 1} 路径 "${path}" 的 JSON 值无效`,
            };
          }
        }
      }
    }
    if (Object.keys(params).length === 0) {
      return {
        ok: false,
        error: `规则 #${idx + 1} 至少需要一条参数规则`,
      };
    }
    out.push({ models, params } as CpaPayloadRule);
  }
  return { ok: true, value: out as CpaPayloadRule[] };
}

export function CpaPayloadRulesEditor({
  payloadConfig,
  disabled = false,
}: CpaPayloadRulesEditorProps) {
  const { t } = useTranslation();
  const patchConfig = usePatchCpaConfig();

  const [activeTab, setActiveTab] = useState<PayloadSectionKey>("default");
  const [draftsBySection, setDraftsBySection] = useState<
    Record<PayloadSectionKey, RuleDraft[]>
  >({
    default: [],
    "default-raw": [],
    override: [],
    "override-raw": [],
    filter: [],
  });
  const [dirty, setDirty] = useState(false);

  useEffect(() => {
    if (dirty) return;
    setDraftsBySection({
      default: toDrafts("default", payloadConfig),
      "default-raw": toDrafts("default-raw", payloadConfig),
      override: toDrafts("override", payloadConfig),
      "override-raw": toDrafts("override-raw", payloadConfig),
      filter: toDrafts("filter", payloadConfig),
    });
  }, [payloadConfig, dirty]);

  const currentRules = draftsBySection[activeTab];
  const isRawSection =
    activeTab === "default-raw" || activeTab === "override-raw";

  const updateCurrentRules = (updater: (prev: RuleDraft[]) => RuleDraft[]) => {
    setDraftsBySection((prev) => ({
      ...prev,
      [activeTab]: updater(prev[activeTab]),
    }));
    setDirty(true);
  };

  const handleAddRule = () => {
    updateCurrentRules((prev) => [
      ...prev,
      {
        models: [{ name: "*", protocol: "" }],
        params:
          activeTab === "filter"
            ? []
            : [
                {
                  path: "",
                  kind: isRawSection ? "json" : "string",
                  value: "",
                },
              ],
        filterPaths: "",
      },
    ]);
  };

  const handleSave = async () => {
    const sections: PayloadSectionKey[] = [
      "default",
      "default-raw",
      "override",
      "override-raw",
      "filter",
    ];
    const nextPayload: Record<string, unknown> = {};
    for (const sec of sections) {
      const compiled = compilePayloadRulesSection(sec, draftsBySection[sec]);
      if (!compiled.ok) {
        setActiveTab(sec);
        toast.error(`[${sec}] ${compiled.error}`);
        return;
      }
      nextPayload[sec] = compiled.value;
    }

    try {
      await patchConfig.mutateAsync({
        requests: { payload: nextPayload },
      });
      setDirty(false);
      toast.success(
        t("cpaPayload.saved", { defaultValue: "Payload 改写与过滤规则已保存" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const tabMeta: Array<{ key: PayloadSectionKey; label: string }> = [
    { key: "default", label: "default" },
    { key: "default-raw", label: "default-raw" },
    { key: "override", label: "override" },
    { key: "override-raw", label: "override-raw" },
    { key: "filter", label: "filter" },
  ];

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 text-body font-medium text-fg-1">
          <SlidersHorizontal className="h-4 w-4 text-fg-2" />
          <span>
            {t("cpaPayload.title", {
              defaultValue: "Payload 参数改写与过滤规则",
            })}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <Button
            variant="neutral"
            size="compact"
            type="button"
            disabled={disabled}
            onClick={handleAddRule}
          >
            <Plus className="h-3.5 w-3.5" />
            {t("cpaPayload.addRule", { defaultValue: "新增规则" })}
          </Button>
          {dirty && (
            <Button
              variant="solid"
              size="compact"
              type="button"
              disabled={disabled || patchConfig.isPending}
              onClick={() => void handleSave()}
            >
              {patchConfig.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Save className="h-3.5 w-3.5" />
              )}
              {t("common.save")}
            </Button>
          )}
        </div>
      </div>

      <PageTabs
        aria-label="Payload Rules Sections"
        value={activeTab}
        onValueChange={(v) => setActiveTab(v as PayloadSectionKey)}
        items={tabMeta.map((tab) => ({
          value: tab.key,
          label: (
            <span className="inline-flex items-center gap-1.5 font-mono text-xs">
              <span>{tab.label}</span>
              {draftsBySection[tab.key].length > 0 && (
                <Badge variant="secondary" className="h-4 px-1 text-[10px]">
                  {draftsBySection[tab.key].length}
                </Badge>
              )}
            </span>
          ),
        }))}
      />

      {currentRules.length === 0 ? (
        <div className="rounded-panel border border-dashed border-border bg-subtle/40 px-4 py-5 text-center text-caption text-fg-3">
          {t("cpaPayload.empty", {
            defaultValue: `当前 ${activeTab} 分组暂无规则，点击右上角「新增规则」添加。`,
          })}
        </div>
      ) : (
        <div className="space-y-3">
          {currentRules.map((rule, ruleIdx) => (
            <div
              key={ruleIdx}
              className="rounded-panel border border-border bg-subtle/40 p-3 space-y-2.5"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-caption font-medium text-fg-2">
                  #{ruleIdx + 1} · {activeTab}
                </span>
                <Button
                  variant="ghost"
                  size="icon-compact"
                  type="button"
                  disabled={disabled}
                  onClick={() =>
                    updateCurrentRules((prev) =>
                      prev.filter((_, i) => i !== ruleIdx),
                    )
                  }
                >
                  <Trash2 className="h-3.5 w-3.5 text-danger-text" />
                </Button>
              </div>

              {/* Models matchers */}
              <div className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-medium text-fg-3">
                    {t("cpaPayload.modelsMatch", {
                      defaultValue: "匹配模型与协议（支持通配符 *）",
                    })}
                  </span>
                  <Button
                    variant="ghost"
                    size="compact"
                    type="button"
                    className="h-6 px-2 text-[11px]"
                    disabled={disabled}
                    onClick={() =>
                      updateCurrentRules((prev) =>
                        prev.map((r, i) =>
                          i === ruleIdx
                            ? {
                                ...r,
                                models: [...r.models, { name: "", protocol: "" }],
                              }
                            : r,
                        ),
                      )
                    }
                  >
                    <Plus className="h-3 w-3" />
                    {t("cpaPayload.addModel", { defaultValue: "添加匹配" })}
                  </Button>
                </div>

                {rule.models.map((matcher, mIdx) => (
                  <div key={mIdx} className="flex items-center gap-2">
                    <Input
                      value={matcher.name}
                      disabled={disabled}
                      onChange={(e) =>
                        updateCurrentRules((prev) =>
                          prev.map((r, i) =>
                            i === ruleIdx
                              ? {
                                  ...r,
                                  models: r.models.map((m, j) =>
                                    j === mIdx
                                      ? { ...m, name: e.target.value }
                                      : m,
                                  ),
                                }
                              : r,
                          ),
                        )
                      }
                      placeholder="claude-* / gpt-5* / *"
                      className="h-7 flex-1 font-mono text-xs"
                    />
                    <select
                      aria-label="Protocol"
                      value={matcher.protocol}
                      disabled={disabled}
                      onChange={(e) =>
                        updateCurrentRules((prev) =>
                          prev.map((r, i) =>
                            i === ruleIdx
                              ? {
                                  ...r,
                                  models: r.models.map((m, j) =>
                                    j === mIdx
                                      ? { ...m, protocol: e.target.value }
                                      : m,
                                  ),
                                }
                              : r,
                          ),
                        )
                      }
                      className="h-7 rounded-control border border-border-strong bg-surface px-2 font-mono text-xs text-fg-1"
                    >
                      {PROTOCOLS.map((proto) => (
                        <option key={proto || "any"} value={proto}>
                          {proto || "任意协议"}
                        </option>
                      ))}
                    </select>
                    {rule.models.length > 1 && (
                      <Button
                        variant="ghost"
                        size="icon-compact"
                        type="button"
                        disabled={disabled}
                        onClick={() =>
                          updateCurrentRules((prev) =>
                            prev.map((r, i) =>
                              i === ruleIdx
                                ? {
                                    ...r,
                                    models: r.models.filter(
                                      (_, j) => j !== mIdx,
                                    ),
                                  }
                                : r,
                            ),
                          )
                        }
                      >
                        <Trash2 className="h-3 w-3 text-fg-3" />
                      </Button>
                    )}
                  </div>
                ))}
              </div>

              {/* Filter paths OR Params key/value entries */}
              {activeTab === "filter" ? (
                <div className="space-y-1">
                  <span className="text-[11px] font-medium text-fg-3">
                    {t("cpaPayload.filterPaths", {
                      defaultValue:
                        "待移除的 JSON 路径（逗号分隔，如 thinking.budget_tokens, metadata.user_id）",
                    })}
                  </span>
                  <Input
                    value={rule.filterPaths}
                    disabled={disabled}
                    onChange={(e) =>
                      updateCurrentRules((prev) =>
                        prev.map((r, i) =>
                          i === ruleIdx
                            ? { ...r, filterPaths: e.target.value }
                            : r,
                        ),
                      )
                    }
                    placeholder="safetySettings, metadata.user_id"
                    className="h-8 font-mono text-xs"
                  />
                </div>
              ) : (
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-fg-3">
                      {isRawSection
                        ? t("cpaPayload.rawParams", {
                            defaultValue: "JSON 路径与 Raw JSON 值",
                          })
                        : t("cpaPayload.typedParams", {
                            defaultValue: "JSON 路径、值类型与值",
                          })}
                    </span>
                    <Button
                      variant="ghost"
                      size="compact"
                      type="button"
                      className="h-6 px-2 text-[11px]"
                      disabled={disabled}
                      onClick={() =>
                        updateCurrentRules((prev) =>
                          prev.map((r, i) =>
                            i === ruleIdx
                              ? {
                                  ...r,
                                  params: [
                                    ...r.params,
                                    {
                                      path: "",
                                      kind: isRawSection ? "json" : "string",
                                      value: "",
                                    },
                                  ],
                                }
                              : r,
                          ),
                        )
                      }
                    >
                      <Plus className="h-3 w-3" />
                      {t("cpaPayload.addParam", { defaultValue: "添加参数" })}
                    </Button>
                  </div>

                  {rule.params.map((param, pIdx) => (
                    <div
                      key={pIdx}
                      className="flex flex-wrap items-center gap-2"
                    >
                      <Input
                        value={param.path}
                        disabled={disabled}
                        onChange={(e) =>
                          updateCurrentRules((prev) =>
                            prev.map((r, i) =>
                              i === ruleIdx
                                ? {
                                    ...r,
                                    params: r.params.map((p, j) =>
                                      j === pIdx
                                        ? { ...p, path: e.target.value }
                                        : p,
                                    ),
                                  }
                                : r,
                            ),
                          )
                        }
                        placeholder="reasoning.effort"
                        className="h-7 min-w-[140px] flex-1 font-mono text-xs"
                      />
                      {!isRawSection && (
                        <select
                          aria-label="Value Type"
                          value={param.kind}
                          disabled={disabled}
                          onChange={(e) =>
                            updateCurrentRules((prev) =>
                              prev.map((r, i) =>
                                i === ruleIdx
                                  ? {
                                      ...r,
                                      params: r.params.map((p, j) =>
                                        j === pIdx
                                          ? {
                                              ...p,
                                              kind: e.target.value as ValueKind,
                                            }
                                          : p,
                                      ),
                                    }
                                  : r,
                              ),
                            )
                          }
                          className="h-7 rounded-control border border-border-strong bg-surface px-2 font-mono text-xs text-fg-1"
                        >
                          <option value="string">string</option>
                          <option value="number">number</option>
                          <option value="boolean">boolean</option>
                          <option value="json">json</option>
                        </select>
                      )}
                      <Input
                        value={param.value}
                        disabled={disabled}
                        onChange={(e) =>
                          updateCurrentRules((prev) =>
                            prev.map((r, i) =>
                              i === ruleIdx
                                ? {
                                    ...r,
                                    params: r.params.map((p, j) =>
                                      j === pIdx
                                        ? { ...p, value: e.target.value }
                                        : p,
                                    ),
                                  }
                                : r,
                            ),
                          )
                        }
                        placeholder={
                          isRawSection || param.kind === "json"
                            ? '{"type":"enabled"}'
                            : param.kind === "boolean"
                              ? "true / false"
                              : "value"
                        }
                        className="h-7 min-w-[160px] flex-1 font-mono text-xs"
                      />
                      <Button
                        variant="ghost"
                        size="icon-compact"
                        type="button"
                        disabled={disabled}
                        onClick={() =>
                          updateCurrentRules((prev) =>
                            prev.map((r, i) =>
                              i === ruleIdx
                                ? {
                                    ...r,
                                    params: r.params.filter(
                                      (_, j) => j !== pIdx,
                                    ),
                                  }
                                : r,
                            ),
                          )
                        }
                      >
                        <Trash2 className="h-3 w-3 text-fg-3" />
                      </Button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
