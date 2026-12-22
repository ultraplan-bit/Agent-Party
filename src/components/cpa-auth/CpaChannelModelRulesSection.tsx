import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, Plus, Save, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import { HelpTip } from "@/components/ui/help-tip";
import {
  CPA_BUILTIN_OAUTH_PROVIDERS,
  cpaManagementApi,
  type CpaCredential,
  type CpaCredentialModelAlias,
} from "@/lib/api/cpaManagement";
import {
  useCpaOAuthExcludedModels,
  useCpaOAuthModelAliases,
  useSaveCpaOAuthExcludedModels,
  useSaveCpaOAuthModelAliases,
} from "@/lib/query/cpaAuth";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaChannelModelRulesSectionProps {
  credentials: CpaCredential[];
  residentRunning: boolean;
}

interface AliasRowDraft {
  name: string;
  alias: string;
  fork: boolean;
  forceMapping: boolean;
}

export function CpaChannelModelRulesSection({
  credentials,
  residentRunning,
}: CpaChannelModelRulesSectionProps) {
  const { t } = useTranslation();
  const aliasesQuery = useCpaOAuthModelAliases(residentRunning);
  const excludedQuery = useCpaOAuthExcludedModels(residentRunning);
  const saveAliases = useSaveCpaOAuthModelAliases();
  const saveExcluded = useSaveCpaOAuthExcludedModels();

  const channels = useMemo(() => {
    const set = new Set<string>(
      CPA_BUILTIN_OAUTH_PROVIDERS.map((p) => p.id),
    );
    credentials.forEach((c) => {
      if (c.provider) set.add(c.provider.toLowerCase());
    });
    Object.keys(aliasesQuery.data ?? {}).forEach((k) => set.add(k.toLowerCase()));
    Object.keys(excludedQuery.data ?? {}).forEach((k) => set.add(k.toLowerCase()));
    return Array.from(set).sort();
  }, [credentials, aliasesQuery.data, excludedQuery.data]);

  const [selectedChannel, setSelectedChannel] = useState<string>("claude");
  const [search, setSearch] = useState("");
  const [aliasRows, setAliasRows] = useState<AliasRowDraft[]>([]);
  const [excludedList, setExcludedList] = useState<string[]>([]);
  const [newExcludedInput, setNewExcludedInput] = useState("");
  const [candidateModels, setCandidateModels] = useState<string[]>([]);
  const [loadingCandidates, setLoadingCandidates] = useState(false);
  const [dirtyAliases, setDirtyAliases] = useState(false);
  const [dirtyExcluded, setDirtyExcluded] = useState(false);

  useEffect(() => {
    if (!channels.includes(selectedChannel) && channels.length > 0) {
      setSelectedChannel(channels[0]);
    }
  }, [channels, selectedChannel]);

  useEffect(() => {
    const list = aliasesQuery.data?.[selectedChannel] ?? [];
    setAliasRows(
      list.map((item) => ({
        name: item.name ?? "",
        alias: item.alias ?? "",
        fork: Boolean(item.fork),
        forceMapping: Boolean(item["force-mapping"]),
      })),
    );
    setDirtyAliases(false);
  }, [selectedChannel, aliasesQuery.data]);

  useEffect(() => {
    setExcludedList(excludedQuery.data?.[selectedChannel] ?? []);
    setDirtyExcluded(false);
  }, [selectedChannel, excludedQuery.data]);

  // Aggregate candidate models from credentials belonging to the selected channel.
  useEffect(() => {
    if (!residentRunning) {
      setCandidateModels([]);
      return;
    }
    const matching = credentials
      .filter(
        (c) =>
          !c.disabled &&
          c.provider?.toLowerCase() === selectedChannel.toLowerCase(),
      )
      .slice(0, 3);
    if (matching.length === 0) {
      setCandidateModels([]);
      return;
    }
    let cancelled = false;
    setLoadingCandidates(true);
    Promise.allSettled(
      matching.map((c) => cpaManagementApi.getCredentialModels(c.name)),
    )
      .then((res) => {
        if (cancelled) return;
        const modelSet = new Set<string>();
        res.forEach((r) => {
          if (r.status === "fulfilled") {
            r.value.forEach((m) => {
              if (m.id) modelSet.add(m.id);
            });
          }
        });
        setCandidateModels(Array.from(modelSet).sort());
      })
      .finally(() => {
        if (!cancelled) setLoadingCandidates(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedChannel, credentials, residentRunning]);

  const filteredAliases = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return aliasRows.map((row, idx) => ({ row, idx }));
    return aliasRows
      .map((row, idx) => ({ row, idx }))
      .filter(
        ({ row }) =>
          row.name.toLowerCase().includes(q) ||
          row.alias.toLowerCase().includes(q),
      );
  }, [aliasRows, search]);

  const filteredExcluded = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return excludedList;
    return excludedList.filter((m) => m.toLowerCase().includes(q));
  }, [excludedList, search]);

  const handleSaveAliases = async () => {
    const cleaned: CpaCredentialModelAlias[] = [];
    const seenAlias = new Set<string>();
    for (const row of aliasRows) {
      const name = row.name.trim();
      const alias = row.alias.trim();
      if (!name || !alias) continue;
      if (name.toLowerCase() === alias.toLowerCase()) {
        toast.error(`模型 "${name}" 的别名不能与原名相同`);
        return;
      }
      const key = alias.toLowerCase();
      if (seenAlias.has(key)) {
        toast.error(`同一渠道内别名 "${alias}" 不能重复`);
        return;
      }
      seenAlias.add(key);
      cleaned.push({
        name,
        alias,
        ...(row.fork ? { fork: true } : {}),
        ...(row.forceMapping ? { "force-mapping": true } : {}),
      });
    }
    try {
      await saveAliases.mutateAsync({
        channel: selectedChannel,
        aliases: cleaned,
      });
      setDirtyAliases(false);
      toast.success(
        t("cpaAuth.channelRules.aliasesSaved", {
          defaultValue: "渠道模型别名规则已保存",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleSaveExcluded = async () => {
    try {
      await saveExcluded.mutateAsync({
        channel: selectedChannel,
        models: excludedList,
      });
      setDirtyExcluded(false);
      toast.success(
        t("cpaAuth.channelRules.excludedSaved", {
          defaultValue: "渠道模型排除列表已保存",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleAddExcluded = (raw: string) => {
    const items = raw
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (items.length === 0) return;
    setExcludedList((prev) => Array.from(new Set([...prev, ...items])));
    setNewExcludedInput("");
    setDirtyExcluded(true);
  };

  const datalistId = `cpa-channel-models-${selectedChannel}`;

  return (
    <div className="space-y-4">
      <datalist id={datalistId}>
        {candidateModels.map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>

      {/* Channel selector + search */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {channels.map((ch) => {
            const aliasCount = aliasesQuery.data?.[ch]?.length ?? 0;
            const excludedCount = excludedQuery.data?.[ch]?.length ?? 0;
            const totalRules = aliasCount + excludedCount;
            return (
              <Button
                key={ch}
                variant={selectedChannel === ch ? "solid" : "neutral"}
                size="compact"
                onClick={() => setSelectedChannel(ch)}
              >
                <span className="uppercase">{ch}</span>
                {totalRules > 0 && (
                  <Badge variant="secondary" className="ms-1 h-4 px-1 text-[10px]">
                    {totalRules}
                  </Badge>
                )}
              </Button>
            );
          })}
        </div>

        <SearchField
          value={search}
          onValueChange={setSearch}
          clearLabel={t("common.clear", { defaultValue: "清除" })}
          placeholder={t("cpaAuth.channelRules.searchPlaceholder", {
            defaultValue: "搜索规则 / 模型名…",
          })}
          containerClassName="w-56"
          className="h-control-sm text-caption"
          pageShortcut
        />
      </div>

      {/* Candidate models hint */}
      {candidateModels.length > 0 && (
        <div className="rounded-panel border border-border bg-subtle/40 px-3.5 py-2.5 text-caption text-fg-2">
          <div className="mb-1.5 flex items-center justify-between">
            <span className="font-medium text-fg-1">
              {t("cpaAuth.channelRules.candidateModels", {
                count: candidateModels.length,
                defaultValue: `已聚合当前渠道 ${candidateModels.length} 个候选模型（点击可快速排除）`,
              })}
            </span>
            {loadingCandidates && (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-fg-3" />
            )}
          </div>
          <div className="flex flex-wrap gap-1">
            {candidateModels.slice(0, 16).map((model) => (
              <button
                key={model}
                type="button"
                disabled={excludedList.includes(model)}
                onClick={() => handleAddExcluded(model)}
                className="rounded border border-border bg-surface px-2 py-0.5 font-mono text-[11px] text-fg-2 hover:border-border-strong hover:text-fg-1 disabled:opacity-40"
              >
                + {model}
              </button>
            ))}
          </div>
        </div>
      )}

      {/* OAuth Model Aliases */}
      <div className={cn("space-y-3 p-4", SURFACE_CARD_CLASS)}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {t("cpaAuth.channelRules.aliasesTitle", {
                defaultValue: "渠道模型别名映射（oauth.model-alias）",
              })}
            </h3>
            <HelpTip
              title={t("cpaAuth.channelRules.aliasesTitle", {
                defaultValue: "渠道模型别名映射（oauth.model-alias）",
              })}
            >
              {t("cpaAuth.channelRules.aliasesHint", {
                defaultValue:
                  "将上游真实模型映射为对外别名；勾选 fork 保留原名，勾选 force-mapping 强制覆盖。",
              })}
            </HelpTip>
          </div>
          <div className="flex items-center gap-2">
            <Button
              variant="neutral"
              size="compact"
              disabled={!residentRunning}
              onClick={() => {
                setAliasRows((prev) => [
                  ...prev,
                  { name: "", alias: "", fork: false, forceMapping: false },
                ]);
                setDirtyAliases(true);
              }}
            >
              <Plus className="h-3.5 w-3.5" />
              {t("cpaAuth.settings.addAlias", { defaultValue: "新增别名" })}
            </Button>
            {dirtyAliases && (
              <Button
                variant="solid"
                size="compact"
                disabled={!residentRunning || saveAliases.isPending}
                onClick={() => void handleSaveAliases()}
              >
                {saveAliases.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Save className="h-3.5 w-3.5" />
                )}
                {t("common.save")}
              </Button>
            )}
          </div>
        </div>

        {filteredAliases.length === 0 ? (
          <p className="m-0 py-3 text-center text-caption text-fg-3">
            {t("cpaAuth.channelRules.noAliases", {
              defaultValue: "当前渠道暂无模型别名规则",
            })}
          </p>
        ) : (
          <div className="space-y-2">
            {filteredAliases.map(({ row, idx }) => (
              <div
                key={idx}
                className="flex flex-wrap items-center gap-2 rounded-control border border-border bg-subtle/50 p-2"
              >
                <Input
                  list={datalistId}
                  value={row.name}
                  disabled={!residentRunning}
                  onChange={(e) => {
                    setAliasRows((prev) =>
                      prev.map((item, i) =>
                        i === idx ? { ...item, name: e.target.value } : item,
                      ),
                    );
                    setDirtyAliases(true);
                  }}
                  placeholder={t("cpaAuth.settings.upstreamModel", {
                    defaultValue: "上游模型名",
                  })}
                  className="h-8 min-w-[160px] flex-1 font-mono text-xs"
                />
                <span className="text-caption text-fg-3">→</span>
                <Input
                  value={row.alias}
                  disabled={!residentRunning}
                  onChange={(e) => {
                    setAliasRows((prev) =>
                      prev.map((item, i) =>
                        i === idx ? { ...item, alias: e.target.value } : item,
                      ),
                    );
                    setDirtyAliases(true);
                  }}
                  placeholder={t("cpaAuth.settings.publicAlias", {
                    defaultValue: "对外别名",
                  })}
                  className="h-8 min-w-[160px] flex-1 font-mono text-xs"
                />
                <label className="flex items-center gap-1 text-caption text-fg-2">
                  <Checkbox
                    checked={row.fork}
                    disabled={!residentRunning}
                    onCheckedChange={(c) => {
                      setAliasRows((prev) =>
                        prev.map((item, i) =>
                          i === idx ? { ...item, fork: c === true } : item,
                        ),
                      );
                      setDirtyAliases(true);
                    }}
                  />
                  <span>fork</span>
                </label>
                <label className="flex items-center gap-1 text-caption text-fg-2">
                  <Checkbox
                    checked={row.forceMapping}
                    disabled={!residentRunning}
                    onCheckedChange={(c) => {
                      setAliasRows((prev) =>
                        prev.map((item, i) =>
                          i === idx
                            ? { ...item, forceMapping: c === true }
                            : item,
                        ),
                      );
                      setDirtyAliases(true);
                    }}
                  />
                  <span>force-mapping</span>
                </label>
                <Button
                  variant="ghost"
                  size="icon-compact"
                  disabled={!residentRunning}
                  onClick={() => {
                    setAliasRows((prev) => prev.filter((_, i) => i !== idx));
                    setDirtyAliases(true);
                  }}
                >
                  <Trash2 className="h-3.5 w-3.5 text-danger-text" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* OAuth Excluded Models */}
      <div className={cn("space-y-3 p-4", SURFACE_CARD_CLASS)}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {t("cpaAuth.channelRules.excludedTitle", {
                defaultValue: "渠道模型排除规则（oauth.excluded-models）",
              })}
            </h3>
            <HelpTip
              title={t("cpaAuth.channelRules.excludedTitle", {
                defaultValue: "渠道模型排除规则（oauth.excluded-models）",
              })}
            >
              {t("cpaAuth.channelRules.excludedHint", {
                defaultValue:
                  "匹配列表中的模型名或通配符（如 *-mini*）不会调度到此渠道的 OAuth 凭据。",
              })}
            </HelpTip>
          </div>
          {dirtyExcluded && (
            <Button
              variant="solid"
              size="compact"
              disabled={!residentRunning || saveExcluded.isPending}
              onClick={() => void handleSaveExcluded()}
            >
              {saveExcluded.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Save className="h-3.5 w-3.5" />
              )}
              {t("common.save")}
            </Button>
          )}
        </div>

        <div className="flex items-center gap-2">
          <Input
            list={datalistId}
            value={newExcludedInput}
            disabled={!residentRunning}
            onChange={(e) => setNewExcludedInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleAddExcluded(newExcludedInput);
            }}
            placeholder={t("cpaAuth.channelRules.addExcludedPlaceholder", {
              defaultValue: "输入模型名或通配符（支持逗号分隔），回车添加",
            })}
            className="h-8 flex-1 font-mono text-xs"
          />
          <Button
            variant="neutral"
            size="compact"
            disabled={!residentRunning || !newExcludedInput.trim()}
            onClick={() => handleAddExcluded(newExcludedInput)}
          >
            <Plus className="h-3.5 w-3.5" />
            {t("common.add", "添加")}
          </Button>
        </div>

        {filteredExcluded.length === 0 ? (
          <p className="m-0 py-2 text-caption text-fg-3">
            {t("cpaAuth.channelRules.noExcluded", {
              defaultValue: "当前渠道暂无排除模型",
            })}
          </p>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {filteredExcluded.map((model) => (
              <span
                key={model}
                className="inline-flex items-center gap-1 rounded-control border border-border bg-subtle px-2 py-1 font-mono text-xs text-fg-1"
              >
                <span>{model}</span>
                <button
                  type="button"
                  disabled={!residentRunning}
                  aria-label={`Remove ${model}`}
                  onClick={() => {
                    setExcludedList((prev) => prev.filter((m) => m !== model));
                    setDirtyExcluded(true);
                  }}
                  className="text-fg-3 hover:text-danger-text"
                >
                  <X className="h-3 w-3" />
                </button>
              </span>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
