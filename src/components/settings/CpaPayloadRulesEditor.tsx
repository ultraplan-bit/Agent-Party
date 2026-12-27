import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  Loader2,
  Plus,
  Save,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { HelpTip } from "@/components/ui/help-tip";
import { PageTabs } from "@/components/ui/page-tabs";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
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

export interface ParamEntryDraft {
  path: string;
  kind: ValueKind;
  value: string;
}

export interface HeaderEntryDraft {
  name: string;
  value: string;
}

export interface ModelMatcherDraft {
  name: string;
  protocol: string;
  fromProtocol?: string;
  headers?: HeaderEntryDraft[];
  match?: ParamEntryDraft[];
  notMatch?: ParamEntryDraft[];
  exist?: string;
  notExist?: string;
}

export interface RuleDraft {
  models: ModelMatcherDraft[];
  params: ParamEntryDraft[];
  filterPaths: string;
}

const PROTOCOLS = [
  "",
  "claude",
  "codex",
  "openai",
  "openai-response",
  "responses",
  "gemini",
  "gemini-cli",
  "interactions",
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

function parseConditionDrafts(
  raw?: Array<Record<string, unknown>>,
): ParamEntryDraft[] {
  if (!Array.isArray(raw)) return [];
  const entries: ParamEntryDraft[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object" || Array.isArray(item)) continue;
    for (const [path, val] of Object.entries(item)) {
      const inferred = inferValueKind(val);
      entries.push({ path, kind: inferred.kind, value: inferred.text });
    }
  }
  return entries;
}

function parseModelMatcherDraft(m: CpaPayloadModelMatcher): ModelMatcherDraft {
  const headers: HeaderEntryDraft[] =
    m.headers && typeof m.headers === "object"
      ? Object.entries(m.headers).map(([name, value]) => ({
          name,
          value: String(value ?? ""),
        }))
      : [];
  return {
    name: m.name ?? "",
    protocol: m.protocol ?? "",
    fromProtocol: m["from-protocol"] ?? "",
    headers,
    match: parseConditionDrafts(m.match),
    notMatch: parseConditionDrafts(m["not-match"]),
    exist: Array.isArray(m.exist) ? m.exist.join(", ") : "",
    notExist: Array.isArray(m["not-exist"]) ? m["not-exist"].join(", ") : "",
  };
}

function countAdvancedConditions(m: ModelMatcherDraft): number {
  let count = 0;
  if (m.fromProtocol?.trim()) count += 1;
  count += (m.headers ?? []).filter((h) => h.name.trim()).length;
  count += (m.match ?? []).filter((c) => c.path.trim()).length;
  count += (m.notMatch ?? []).filter((c) => c.path.trim()).length;
  if (m.exist?.trim()) {
    count += m.exist
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean).length;
  }
  if (m.notExist?.trim()) {
    count += m.notExist
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean).length;
  }
  return count;
}

function toDrafts(
  section: PayloadSectionKey,
  config?: CpaPayloadConfig,
): RuleDraft[] {
  if (!config) return [];
  if (section === "filter") {
    return (config.filter ?? []).map((r) => ({
      models: (r.models ?? []).map(parseModelMatcherDraft),
      params: [],
      filterPaths: (r.params ?? []).join(", "),
    }));
  }
  const rawList = config[section] ?? [];
  return rawList.map((r) => ({
    models: (r.models ?? []).map(parseModelMatcherDraft),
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

function parseTypedParamValue(
  entry: ParamEntryDraft,
  ruleLabel: string,
): { ok: true; value: unknown } | { ok: false; error: string } {
  const path = entry.path.trim();
  if (entry.kind === "string") {
    return { ok: true, value: entry.value };
  }
  if (entry.kind === "number") {
    const n = Number(entry.value.trim());
    if (!Number.isFinite(n)) {
      return { ok: false, error: `${ruleLabel} 路径 "${path}" 不是有效数字` };
    }
    return { ok: true, value: n };
  }
  if (entry.kind === "boolean") {
    const lower = entry.value.trim().toLowerCase();
    if (lower !== "true" && lower !== "false") {
      return {
        ok: false,
        error: `${ruleLabel} 路径 "${path}" 布尔值需为 true 或 false`,
      };
    }
    return { ok: true, value: lower === "true" };
  }
  try {
    return { ok: true, value: JSON.parse(entry.value) };
  } catch {
    return { ok: false, error: `${ruleLabel} 路径 "${path}" 的 JSON 值无效` };
  }
}

function compileModelMatchers(
  drafts: ModelMatcherDraft[],
  ruleIdx: number,
): { ok: true; models: CpaPayloadModelMatcher[] } | { ok: false; error: string } {
  const ruleLabel = `规则 #${ruleIdx + 1}`;
  const models: CpaPayloadModelMatcher[] = [];

  for (const m of drafts) {
    const name = m.name.trim();
    if (!name) continue;
    const matcher: CpaPayloadModelMatcher = { name };
    if (m.protocol.trim()) matcher.protocol = m.protocol.trim();
    if (m.fromProtocol?.trim()) matcher["from-protocol"] = m.fromProtocol.trim();

    if (m.headers && m.headers.length > 0) {
      const headers: Record<string, string> = {};
      for (const h of m.headers) {
        const key = h.name.trim();
        if (key) headers[key] = h.value;
      }
      if (Object.keys(headers).length > 0) matcher.headers = headers;
    }

    if (m.match && m.match.length > 0) {
      const conds: Array<Record<string, unknown>> = [];
      for (const c of m.match) {
        const path = c.path.trim();
        if (!path) continue;
        if (!isValidPayloadJsonPath(path)) {
          return {
            ok: false,
            error: `${ruleLabel} match 条件包含非法 JSON 路径 "${path}"`,
          };
        }
        const parsed = parseTypedParamValue(c, `${ruleLabel} match`);
        if (!parsed.ok) return parsed;
        conds.push({ [path]: parsed.value });
      }
      if (conds.length > 0) matcher.match = conds;
    }

    if (m.notMatch && m.notMatch.length > 0) {
      const conds: Array<Record<string, unknown>> = [];
      for (const c of m.notMatch) {
        const path = c.path.trim();
        if (!path) continue;
        if (!isValidPayloadJsonPath(path)) {
          return {
            ok: false,
            error: `${ruleLabel} not-match 条件包含非法 JSON 路径 "${path}"`,
          };
        }
        const parsed = parseTypedParamValue(c, `${ruleLabel} not-match`);
        if (!parsed.ok) return parsed;
        conds.push({ [path]: parsed.value });
      }
      if (conds.length > 0) matcher["not-match"] = conds;
    }

    if (m.exist?.trim()) {
      const paths = m.exist
        .split(/[\n,]/)
        .map((p) => p.trim())
        .filter(Boolean);
      for (const p of paths) {
        if (!isValidPayloadJsonPath(p)) {
          return {
            ok: false,
            error: `${ruleLabel} exist 包含非法 JSON 路径 "${p}"`,
          };
        }
      }
      if (paths.length > 0) matcher.exist = paths;
    }

    if (m.notExist?.trim()) {
      const paths = m.notExist
        .split(/[\n,]/)
        .map((p) => p.trim())
        .filter(Boolean);
      for (const p of paths) {
        if (!isValidPayloadJsonPath(p)) {
          return {
            ok: false,
            error: `${ruleLabel} not-exist 包含非法 JSON 路径 "${p}"`,
          };
        }
      }
      if (paths.length > 0) matcher["not-exist"] = paths;
    }

    models.push(matcher);
  }

  if (models.length === 0) {
    return {
      ok: false,
      error: `${ruleLabel} 至少需要一个模型匹配表达式`,
    };
  }
  return { ok: true, models };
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
      const compiledModels = compileModelMatchers(rule.models, idx);
      if (!compiledModels.ok) return compiledModels;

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
      out.push({ models: compiledModels.models, params: paths });
    }
    return { ok: true, value: out };
  }

  const isRaw = section === "default-raw" || section === "override-raw";
  const out: Array<CpaPayloadRule | CpaPayloadRawRule> = [];
  for (let idx = 0; idx < drafts.length; idx += 1) {
    const rule = drafts[idx];
    const compiledModels = compileModelMatchers(rule.models, idx);
    if (!compiledModels.ok) return compiledModels;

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
        const parsed = parseTypedParamValue(entry, `规则 #${idx + 1}`);
        if (!parsed.ok) return parsed;
        params[path] = parsed.value;
      }
    }
    if (Object.keys(params).length === 0) {
      return {
        ok: false,
        error: `规则 #${idx + 1} 至少需要一条参数规则`,
      };
    }
    out.push({ models: compiledModels.models, params } as CpaPayloadRule);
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
  const [expandedMatchers, setExpandedMatchers] = useState<
    Record<string, boolean>
  >({});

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

  const updateMatcher = (
    ruleIdx: number,
    mIdx: number,
    updater: (m: ModelMatcherDraft) => ModelMatcherDraft,
  ) => {
    updateCurrentRules((prev) =>
      prev.map((r, i) =>
        i === ruleIdx
          ? {
              ...r,
              models: r.models.map((m, j) => (j === mIdx ? updater(m) : m)),
            }
          : r,
      ),
    );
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
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-1 text-[11px] font-medium text-fg-3">
                    <span>
                      {t("cpaPayload.modelsMatchShort", {
                        defaultValue: "匹配模型与协议",
                      })}
                    </span>
                    <HelpTip
                      title={t("cpaPayload.modelsMatchShort", {
                        defaultValue: "匹配模型与协议",
                      })}
                    >
                      {t("cpaPayload.modelsMatch", {
                        defaultValue:
                          "匹配模型、协议与高级条件（支持通配符 *、from-protocol / headers / match / exist）",
                      })}
                    </HelpTip>
                  </div>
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

                {rule.models.map((matcher, mIdx) => {
                  const matcherKey = `${activeTab}:${ruleIdx}:${mIdx}`;
                  const advCount = countAdvancedConditions(matcher);
                  const advExpanded = Boolean(expandedMatchers[matcherKey]);

                  return (
                    <div
                      key={mIdx}
                      className="space-y-2 rounded-md border border-border/70 bg-surface/60 p-2"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <Input
                          value={matcher.name}
                          disabled={disabled}
                          onChange={(e) =>
                            updateMatcher(ruleIdx, mIdx, (m) => ({
                              ...m,
                              name: e.target.value,
                            }))
                          }
                          placeholder="claude-* / gpt-5* / *"
                          className="h-7 min-w-[140px] flex-1 font-mono text-xs"
                        />
                        <Select
                          value={matcher.protocol || "__any__"}
                          disabled={disabled}
                          onValueChange={(value) =>
                            updateMatcher(ruleIdx, mIdx, (m) => ({
                              ...m,
                              protocol: value === "__any__" ? "" : value,
                            }))
                          }
                        >
                          <SelectTrigger
                            size="sm"
                            aria-label="Protocol"
                            className="h-7 w-[124px] shrink-0 font-mono"
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            {PROTOCOLS.map((proto) => (
                              <SelectItem
                                key={proto || "__any__"}
                                value={proto || "__any__"}
                                className="font-mono"
                              >
                                {proto || "任意协议"}
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          className="h-7 px-2 text-[11px]"
                          onClick={() =>
                            setExpandedMatchers((prev) => ({
                              ...prev,
                              [matcherKey]: !advExpanded,
                            }))
                          }
                        >
                          {advExpanded ? (
                            <ChevronDown className="h-3 w-3" />
                          ) : (
                            <ChevronRight className="h-3 w-3" />
                          )}
                          <span>
                            {t("cpaPayload.advancedConditions", {
                              defaultValue: "高级条件",
                            })}
                          </span>
                          {advCount > 0 && (
                            <Badge
                              variant="secondary"
                              className="ms-1 h-4 px-1 text-[10px]"
                            >
                              {advCount}
                            </Badge>
                          )}
                        </Button>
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

                      {advExpanded && (
                        <div className="space-y-2.5 border-t border-border/60 pt-2 text-[11px]">
                          <div className="grid gap-2 sm:grid-cols-3">
                            <div className="space-y-1 text-fg-3">
                              <span className="block">from-protocol</span>
                              <Select
                                value={matcher.fromProtocol || "__any__"}
                                disabled={disabled}
                                onValueChange={(value) =>
                                  updateMatcher(ruleIdx, mIdx, (m) => ({
                                    ...m,
                                    fromProtocol:
                                      value === "__any__" ? "" : value,
                                  }))
                                }
                              >
                                <SelectTrigger
                                  size="sm"
                                  aria-label="From Protocol"
                                  className="h-7 font-mono"
                                >
                                  <SelectValue />
                                </SelectTrigger>
                                <SelectContent>
                                  {PROTOCOLS.map((proto) => (
                                    <SelectItem
                                      key={proto || "__any__"}
                                      value={proto || "__any__"}
                                      className="font-mono"
                                    >
                                      {proto ||
                                        t("cpaPayload.anySourceProtocol", {
                                          defaultValue: "Any source protocol",
                                        })}
                                    </SelectItem>
                                  ))}
                                </SelectContent>
                              </Select>
                            </div>
                            <label className="space-y-1 text-fg-3">
                              <span>
                                {t("cpaPayload.existPaths", {
                                  defaultValue:
                                    "exist (paths that must exist, comma separated)",
                                })}
                              </span>
                              <Input
                                value={matcher.exist ?? ""}
                                disabled={disabled}
                                onChange={(e) =>
                                  updateMatcher(ruleIdx, mIdx, (m) => ({
                                    ...m,
                                    exist: e.target.value,
                                  }))
                                }
                                placeholder="tools, thinking.type"
                                className="h-7 font-mono text-xs"
                              />
                            </label>
                            <label className="space-y-1 text-fg-3">
                              <span>
                                {t("cpaPayload.notExistPaths", {
                                  defaultValue:
                                    "not-exist (paths that must not exist, comma separated)",
                                })}
                              </span>
                              <Input
                                value={matcher.notExist ?? ""}
                                disabled={disabled}
                                onChange={(e) =>
                                  updateMatcher(ruleIdx, mIdx, (m) => ({
                                    ...m,
                                    notExist: e.target.value,
                                  }))
                                }
                                placeholder="reasoning.effort"
                                className="h-7 font-mono text-xs"
                              />
                            </label>
                          </div>

                          {/* Headers */}
                          <div className="space-y-1">
                            <div className="flex items-center justify-between text-fg-3">
                              <span>
                                {t("cpaPayload.headersMatch", {
                                  defaultValue: "headers (request header match)",
                                })}
                              </span>
                              <Button
                                variant="ghost"
                                size="compact"
                                type="button"
                                className="h-5 px-1.5 text-[10px]"
                                disabled={disabled}
                                onClick={() =>
                                  updateMatcher(ruleIdx, mIdx, (m) => ({
                                    ...m,
                                    headers: [
                                      ...(m.headers ?? []),
                                      { name: "", value: "" },
                                    ],
                                  }))
                                }
                              >
                                <Plus className="h-3 w-3" />
                                Header
                              </Button>
                            </div>
                            {(matcher.headers ?? []).map((h, hIdx) => (
                              <div
                                key={hIdx}
                                className="flex items-center gap-1.5"
                              >
                                <Input
                                  value={h.name}
                                  disabled={disabled}
                                  onChange={(e) =>
                                    updateMatcher(ruleIdx, mIdx, (m) => ({
                                      ...m,
                                      headers: (m.headers ?? []).map((x, k) =>
                                        k === hIdx
                                          ? { ...x, name: e.target.value }
                                          : x,
                                      ),
                                    }))
                                  }
                                  placeholder="X-Client-Name"
                                  className="h-7 flex-1 font-mono text-xs"
                                />
                                <Input
                                  value={h.value}
                                  disabled={disabled}
                                  onChange={(e) =>
                                    updateMatcher(ruleIdx, mIdx, (m) => ({
                                      ...m,
                                      headers: (m.headers ?? []).map((x, k) =>
                                        k === hIdx
                                          ? { ...x, value: e.target.value }
                                          : x,
                                      ),
                                    }))
                                  }
                                  placeholder="claude-code*"
                                  className="h-7 flex-1 font-mono text-xs"
                                />
                                <Button
                                  variant="ghost"
                                  size="icon-compact"
                                  type="button"
                                  disabled={disabled}
                                  onClick={() =>
                                    updateMatcher(ruleIdx, mIdx, (m) => ({
                                      ...m,
                                      headers: (m.headers ?? []).filter(
                                        (_, k) => k !== hIdx,
                                      ),
                                    }))
                                  }
                                >
                                  <Trash2 className="h-3 w-3 text-fg-3" />
                                </Button>
                              </div>
                            ))}
                          </div>

                          {/* match & not-match conditions */}
                          {(["match", "notMatch"] as const).map((field) => {
                            const list = matcher[field] ?? [];
                            const fieldLabel =
                              field === "match"
                                ? t("cpaPayload.matchCondition", {
                                    defaultValue: "match (field value)",
                                  })
                                : t("cpaPayload.notMatchCondition", {
                                    defaultValue: "not-match (exclude field value)",
                                  });
                            return (
                              <div key={field} className="space-y-1">
                                <div className="flex items-center justify-between text-fg-3">
                                  <span>{fieldLabel}</span>
                                  <Button
                                    variant="ghost"
                                    size="compact"
                                    type="button"
                                    className="h-5 px-1.5 text-[10px]"
                                    disabled={disabled}
                                    onClick={() =>
                                      updateMatcher(ruleIdx, mIdx, (m) => ({
                                        ...m,
                                        [field]: [
                                          ...(m[field] ?? []),
                                          {
                                            path: "",
                                            kind: "string" as ValueKind,
                                            value: "",
                                          },
                                        ],
                                      }))
                                    }
                                  >
                                    <Plus className="h-3 w-3" />
                                    {field === "match" ? "match" : "not-match"}
                                  </Button>
                                </div>
                                {list.map((cond, cIdx) => (
                                  <div
                                    key={cIdx}
                                    className="flex flex-wrap items-center gap-1.5"
                                  >
                                    <Input
                                      value={cond.path}
                                      disabled={disabled}
                                      onChange={(e) =>
                                        updateMatcher(ruleIdx, mIdx, (m) => ({
                                          ...m,
                                          [field]: (m[field] ?? []).map((x, k) =>
                                            k === cIdx
                                              ? { ...x, path: e.target.value }
                                              : x,
                                          ),
                                        }))
                                      }
                                      placeholder="stream"
                                      className="h-7 min-w-[120px] flex-1 font-mono text-xs"
                                    />
                                    <Select
                                      value={cond.kind}
                                      disabled={disabled}
                                      onValueChange={(value) =>
                                        updateMatcher(ruleIdx, mIdx, (m) => ({
                                          ...m,
                                          [field]: (m[field] ?? []).map((x, k) =>
                                            k === cIdx
                                              ? {
                                                  ...x,
                                                  kind: value as ValueKind,
                                                }
                                              : x,
                                          ),
                                        }))
                                      }
                                    >
                                      <SelectTrigger
                                        size="sm"
                                        aria-label={`${field} Value Type`}
                                        className="h-7 w-[96px] shrink-0 font-mono"
                                      >
                                        <SelectValue />
                                      </SelectTrigger>
                                      <SelectContent>
                                        <SelectItem value="string" className="font-mono">
                                          string
                                        </SelectItem>
                                        <SelectItem value="number" className="font-mono">
                                          number
                                        </SelectItem>
                                        <SelectItem value="boolean" className="font-mono">
                                          boolean
                                        </SelectItem>
                                        <SelectItem value="json" className="font-mono">
                                          json
                                        </SelectItem>
                                      </SelectContent>
                                    </Select>
                                    <Input
                                      value={cond.value}
                                      disabled={disabled}
                                      onChange={(e) =>
                                        updateMatcher(ruleIdx, mIdx, (m) => ({
                                          ...m,
                                          [field]: (m[field] ?? []).map((x, k) =>
                                            k === cIdx
                                              ? { ...x, value: e.target.value }
                                              : x,
                                          ),
                                        }))
                                      }
                                      placeholder="true"
                                      className="h-7 min-w-[120px] flex-1 font-mono text-xs"
                                    />
                                    <Button
                                      variant="ghost"
                                      size="icon-compact"
                                      type="button"
                                      disabled={disabled}
                                      onClick={() =>
                                        updateMatcher(ruleIdx, mIdx, (m) => ({
                                          ...m,
                                          [field]: (m[field] ?? []).filter(
                                            (_, k) => k !== cIdx,
                                          ),
                                        }))
                                      }
                                    >
                                      <Trash2 className="h-3 w-3 text-fg-3" />
                                    </Button>
                                  </div>
                                ))}
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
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
                        <Select
                          value={param.kind}
                          disabled={disabled}
                          onValueChange={(value) =>
                            updateCurrentRules((prev) =>
                              prev.map((r, i) =>
                                i === ruleIdx
                                  ? {
                                      ...r,
                                      params: r.params.map((p, j) =>
                                        j === pIdx
                                          ? {
                                              ...p,
                                              kind: value as ValueKind,
                                            }
                                          : p,
                                      ),
                                    }
                                  : r,
                              ),
                            )
                          }
                        >
                          <SelectTrigger
                            size="sm"
                            aria-label="Value Type"
                            className="h-7 w-[96px] shrink-0 font-mono"
                          >
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value="string" className="font-mono">
                              string
                            </SelectItem>
                            <SelectItem value="number" className="font-mono">
                              number
                            </SelectItem>
                            <SelectItem value="boolean" className="font-mono">
                              boolean
                            </SelectItem>
                            <SelectItem value="json" className="font-mono">
                              json
                            </SelectItem>
                          </SelectContent>
                        </Select>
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
