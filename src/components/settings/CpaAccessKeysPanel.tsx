import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Pencil,
  Plus,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import type { CpaServerConfig, ExternalClientKey } from "@/lib/api/cpa";
import { copyText as writeClipboardText } from "@/lib/clipboard";
import {
  useCpaAccessApiKeys,
  useCpaExternalKeys,
  useCpaResidentServerConfig,
  useCreateCpaExternalKey,
  useDeleteCpaExternalKey,
  useReplaceCpaAccessApiKeys,
  useSetCpaResidentServerConfig,
  useToggleCpaExternalKey,
  useUpdateCpaExternalKey,
} from "@/lib/query/cpa";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Badge } from "@/components/ui/badge";
import { HelpTip } from "@/components/ui/help-tip";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export interface CpaAccessKeysPanelProps {
  isRemoteMode: boolean;
  residentRunning: boolean;
  supportsExternalKeys: boolean;
}

const PRINTABLE_ASCII_NO_SPACE = /^[\x21-\x7E]+$/;

export function isValidCpaApiKey(value: string): boolean {
  const trimmed = value.trim();
  return (
    trimmed.length > 0 &&
    trimmed.length <= 256 &&
    PRINTABLE_ASCII_NO_SPACE.test(trimmed)
  );
}

export function generateSecureCpaApiKey(prefix = "sk-cpa-"): string {
  const bytes = new Uint8Array(24);
  if (typeof globalThis.crypto?.getRandomValues === "function") {
    globalThis.crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join(
    "",
  );
  return `${prefix}${hex}`;
}

function maskKey(key: string): string {
  if (key.length <= 14) return "••••••••";
  return `${key.slice(0, 10)}••••••${key.slice(-4)}`;
}

export function CpaAccessKeysPanel({
  isRemoteMode,
  residentRunning,
  supportsExternalKeys,
}: CpaAccessKeysPanelProps) {
  const { t } = useTranslation();

  // Local external keys (client-keys.json)
  const { data: externalKeys = [] } = useCpaExternalKeys(supportsExternalKeys);
  const createExternalKey = useCreateCpaExternalKey();
  const updateExternalKey = useUpdateCpaExternalKey();
  const deleteExternalKey = useDeleteCpaExternalKey();
  const toggleExternalKey = useToggleCpaExternalKey();

  // Live CPA access.api-keys (works for both local inspection & remote full CRUD)
  const accessKeysQuery = useCpaAccessApiKeys(residentRunning);
  const replaceAccessKeys = useReplaceCpaAccessApiKeys();
  const serverConfigQuery = useCpaResidentServerConfig(isRemoteMode);
  const saveServerConfig = useSetCpaResidentServerConfig();

  // Local create/edit state
  const [newLocalName, setNewLocalName] = useState("");
  const [newLocalKey, setNewLocalKey] = useState("");
  const [editingLocalId, setEditingLocalId] = useState<string | null>(null);
  const [editLocalName, setEditLocalName] = useState("");
  const [editLocalKey, setEditLocalKey] = useState("");
  const [deletingLocalKey, setDeletingLocalKey] =
    useState<ExternalClientKey | null>(null);
  const [showLiveLocalKeys, setShowLiveLocalKeys] = useState(false);

  // Remote create/edit/delete state
  const [newRemoteKey, setNewRemoteKey] = useState("");
  const [editingRemoteIdx, setEditingRemoteIdx] = useState<number | null>(null);
  const [editRemoteKeyValue, setEditRemoteKeyValue] = useState("");
  const [deletingRemoteIdx, setDeletingRemoteIdx] = useState<number | null>(
    null,
  );
  const [formError, setFormError] = useState<string | null>(null);

  // Shared reveal state
  const [revealedMap, setRevealedMap] = useState<Record<string, boolean>>({});

  const liveAccessKeys = accessKeysQuery.data?.keys ?? [];
  const liveAccessEtag = accessKeysQuery.data?.etag ?? null;
  const activeRemoteClientKey =
    serverConfigQuery.data?.remoteClientApiKey?.trim() ?? "";

  const externalKeySet = useMemo(
    () => new Set(externalKeys.map((k) => k.key.trim())),
    [externalKeys],
  );

  const localBusy =
    createExternalKey.isPending ||
    updateExternalKey.isPending ||
    deleteExternalKey.isPending ||
    toggleExternalKey.isPending;

  const remoteBusy = replaceAccessKeys.isPending || saveServerConfig.isPending;

  const copyText = async (value: string) => {
    try {
      await writeClipboardText(value);
      toast.success(t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  // ─── Local Mode Handlers ─────────────────────────────────────

  const handleCreateLocalKey = async () => {
    setFormError(null);
    const trimmedName = newLocalName.trim();
    const trimmedKey = newLocalKey.trim();
    if (!trimmedName || localBusy) return;
    if (trimmedKey && !isValidCpaApiKey(trimmedKey)) {
      setFormError(
        t("cpaAccessKeys.invalidCharset", {
          defaultValue: "密钥仅允许可见 ASCII 字符，不能包含空格或换行",
        }),
      );
      return;
    }
    try {
      const created = await createExternalKey.mutateAsync({
        name: trimmedName,
        key: trimmedKey || undefined,
      });
      setNewLocalName("");
      setNewLocalKey("");
      setRevealedMap((prev) => ({ ...prev, [created.id]: true }));
      toast.success(
        t("universalGateway.keyCreated", { defaultValue: "API Key 已创建" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleStartEditLocal = (item: ExternalClientKey) => {
    setFormError(null);
    setEditingLocalId(item.id);
    setEditLocalName(item.name);
    setEditLocalKey(item.key);
  };

  const handleSaveEditLocal = async () => {
    if (!editingLocalId || localBusy) return;
    setFormError(null);
    const trimmedName = editLocalName.trim();
    const trimmedKey = editLocalKey.trim();
    if (!trimmedName) {
      setFormError(
        t("cpaAccessKeys.nameRequired", { defaultValue: "备注名称不能为空" }),
      );
      return;
    }
    if (!isValidCpaApiKey(trimmedKey)) {
      setFormError(
        t("cpaAccessKeys.invalidCharset", {
          defaultValue: "密钥仅允许可见 ASCII 字符，不能包含空格或换行",
        }),
      );
      return;
    }
    try {
      await updateExternalKey.mutateAsync({
        keyId: editingLocalId,
        name: trimmedName,
        key: trimmedKey,
      });
      setEditingLocalId(null);
      toast.success(
        t("cpaAccessKeys.updated", { defaultValue: "API Key 已更新并热同步" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleConfirmDeleteLocal = async () => {
    if (!deletingLocalKey) return;
    const target = deletingLocalKey;
    setDeletingLocalKey(null);
    try {
      await deleteExternalKey.mutateAsync(target.id);
      if (editingLocalId === target.id) setEditingLocalId(null);
      toast.success(
        t("cpaAccessKeys.deleted", { defaultValue: "API Key 已删除" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  // ─── Remote Mode Handlers ────────────────────────────────────

  const handleAddRemoteKey = async () => {
    setFormError(null);
    const trimmed = newRemoteKey.trim();
    if (!trimmed) {
      setFormError(
        t("cpaAccessKeys.keyRequired", {
          defaultValue: "请输入或随机生成 API Key",
        }),
      );
      return;
    }
    if (!isValidCpaApiKey(trimmed)) {
      setFormError(
        t("cpaAccessKeys.invalidCharset", {
          defaultValue: "密钥仅允许可见 ASCII 字符，不能包含空格或换行",
        }),
      );
      return;
    }
    if (liveAccessKeys.includes(trimmed)) {
      setFormError(
        t("cpaAccessKeys.duplicateKey", { defaultValue: "该 API Key 已存在" }),
      );
      return;
    }
    try {
      await replaceAccessKeys.mutateAsync({
        keys: [...liveAccessKeys, trimmed],
        etag: liveAccessEtag,
      });
      setNewRemoteKey("");
      setRevealedMap((prev) => ({ ...prev, [`remote:${trimmed}`]: true }));
      toast.success(
        t("cpaAccessKeys.remoteAdded", {
          defaultValue: "已添加至远程 CPA access.api-keys",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleSaveEditRemote = async () => {
    if (editingRemoteIdx == null || remoteBusy) return;
    setFormError(null);
    const trimmed = editRemoteKeyValue.trim();
    if (!isValidCpaApiKey(trimmed)) {
      setFormError(
        t("cpaAccessKeys.invalidCharset", {
          defaultValue: "密钥仅允许可见 ASCII 字符，不能包含空格或换行",
        }),
      );
      return;
    }
    const duplicate = liveAccessKeys.some(
      (k, idx) => idx !== editingRemoteIdx && k === trimmed,
    );
    if (duplicate) {
      setFormError(
        t("cpaAccessKeys.duplicateKey", { defaultValue: "该 API Key 已存在" }),
      );
      return;
    }
    const next = [...liveAccessKeys];
    next[editingRemoteIdx] = trimmed;
    try {
      await replaceAccessKeys.mutateAsync({
        keys: next,
        etag: liveAccessEtag,
      });
      setEditingRemoteIdx(null);
      toast.success(
        t("cpaAccessKeys.remoteUpdated", {
          defaultValue: "已更新远程 CPA access.api-keys",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleConfirmDeleteRemote = async () => {
    if (deletingRemoteIdx == null) return;
    const idx = deletingRemoteIdx;
    setDeletingRemoteIdx(null);
    const next = liveAccessKeys.filter((_, i) => i !== idx);
    try {
      await replaceAccessKeys.mutateAsync({
        keys: next,
        etag: liveAccessEtag,
      });
      if (editingRemoteIdx === idx) setEditingRemoteIdx(null);
      toast.success(
        t("cpaAccessKeys.remoteDeleted", {
          defaultValue: "已从远程 CPA 移除该 API Key",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleUseAsLocalClientKey = async (keyValue: string) => {
    const cfg = serverConfigQuery.data;
    if (!cfg) return;
    const nextCfg: CpaServerConfig = {
      ...cfg,
      mode: "remote",
      remoteClientApiKey: keyValue,
    };
    try {
      await saveServerConfig.mutateAsync(nextCfg);
      toast.success(
        t("cpaAccessKeys.appliedAsLocalClientKey", {
          defaultValue: "已设为本机 Agent 访问密钥并刷新客户端配置",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  // ─── Render: Remote CPA `access.api-keys` Management ─────────

  if (isRemoteMode) {
    const deletingKeyValue =
      deletingRemoteIdx != null ? liveAccessKeys[deletingRemoteIdx] : null;
    const deletingIsActive =
      Boolean(deletingKeyValue) && deletingKeyValue === activeRemoteClientKey;
    const deletingIsLast = liveAccessKeys.length === 1;

    return (
      <div className="space-y-3 border-t border-border px-4 py-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
            <KeyRound className="h-4 w-4 text-fg-2" />
            <span>
              {t("cpaAccessKeys.remoteTitle", {
                defaultValue: "远程 CPA 客户端访问密钥（access.api-keys）",
              })}
            </span>
            <Badge variant="secondary" className="text-[10px]">
              {liveAccessKeys.length}
            </Badge>
            <HelpTip
              title={t("cpaAccessKeys.remoteTitle", {
                defaultValue: "远程 CPA 客户端访问密钥（access.api-keys）",
              })}
            >
              {t("cpaAccessKeys.remoteHint", {
                defaultValue:
                  "直接读写远程 CPA /v8/management/config/access/api-keys（带 ETag 并发校验），用于控制允许接入推理端口的客户端密钥。",
              })}
            </HelpTip>
          </div>
          <Button
            variant="ghost"
            size="compact"
            type="button"
            disabled={!residentRunning || accessKeysQuery.isFetching}
            onClick={() => void accessKeysQuery.refetch()}
          >
            {accessKeysQuery.isFetching ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            {t("common.refresh")}
          </Button>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Input
            value={newRemoteKey}
            disabled={!residentRunning || remoteBusy}
            placeholder={t("cpaAccessKeys.keyPlaceholder", {
              defaultValue: "输入自定义 API Key 或点击右侧随机生成",
            })}
            onChange={(e) => {
              setNewRemoteKey(e.target.value);
              setFormError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void handleAddRemoteKey();
            }}
            className="h-8 min-w-[240px] flex-1 font-mono text-xs"
          />
          <Button
            variant="ghost"
            size="compact"
            type="button"
            disabled={!residentRunning || remoteBusy}
            onClick={() => {
              setNewRemoteKey(generateSecureCpaApiKey());
              setFormError(null);
            }}
          >
            <Sparkles className="h-3.5 w-3.5" />
            {t("cpaAccessKeys.generate", { defaultValue: "随机生成" })}
          </Button>
          <Button
            variant="neutral"
            size="compact"
            type="button"
            disabled={!residentRunning || !newRemoteKey.trim() || remoteBusy}
            onClick={() => void handleAddRemoteKey()}
          >
            {replaceAccessKeys.isPending ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Plus className="h-3.5 w-3.5" />
            )}
            {t("cpaAccessKeys.addKey", { defaultValue: "添加密钥" })}
          </Button>
        </div>

        {formError && (
          <p role="alert" className="text-caption text-danger-text">
            {formError}
          </p>
        )}

        {!residentRunning ? (
          <p className="text-caption text-fg-3">
            {t("cpaAuth.residentNotRunning", { defaultValue: "CPA 未连接" })}
          </p>
        ) : accessKeysQuery.isPending ? (
          <div className="flex items-center gap-2 text-caption text-fg-3">
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            {t("common.loading")}
          </div>
        ) : liveAccessKeys.length === 0 ? (
          <p className="rounded-md border border-dashed border-border px-3 py-2.5 text-caption text-fg-3">
            {t("cpaAccessKeys.remoteEmpty", {
              defaultValue:
                "当前远程 CPA 未配置 access.api-keys（开放访问模式，任意密钥均可接入）。添加至少一条密钥即可开启鉴权。",
            })}
          </p>
        ) : (
          <div className="space-y-1.5">
            {liveAccessKeys.map((keyValue, idx) => {
              const revealId = `remote:${keyValue}`;
              const revealed = Boolean(revealedMap[revealId]);
              const isCurrent =
                Boolean(activeRemoteClientKey) &&
                keyValue === activeRemoteClientKey;
              const isEditing = editingRemoteIdx === idx;

              return (
                <div
                  key={`${idx}-${keyValue.slice(0, 8)}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-2 text-caption"
                >
                  {isEditing ? (
                    <div className="flex flex-1 flex-wrap items-center gap-2">
                      <Input
                        value={editRemoteKeyValue}
                        disabled={remoteBusy}
                        onChange={(e) => {
                          setEditRemoteKeyValue(e.target.value);
                          setFormError(null);
                        }}
                        className="h-7 min-w-[220px] flex-1 font-mono text-xs"
                      />
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        disabled={remoteBusy}
                        onClick={() =>
                          setEditRemoteKeyValue(generateSecureCpaApiKey())
                        }
                      >
                        <Sparkles className="h-3 w-3" />
                        {t("cpaAccessKeys.rotate", {
                          defaultValue: "随机轮换",
                        })}
                      </Button>
                      <Button
                        variant="solid"
                        size="compact"
                        type="button"
                        disabled={remoteBusy || !editRemoteKeyValue.trim()}
                        onClick={() => void handleSaveEditRemote()}
                      >
                        <Check className="h-3 w-3" />
                        {t("common.save")}
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        disabled={remoteBusy}
                        onClick={() => {
                          setEditingRemoteIdx(null);
                          setFormError(null);
                        }}
                      >
                        <X className="h-3 w-3" />
                      </Button>
                    </div>
                  ) : (
                    <>
                      <div className="min-w-0 flex-1 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="font-mono text-fg-1">
                            {revealed ? keyValue : maskKey(keyValue)}
                          </span>
                          {isCurrent && (
                            <Badge variant="secondary" className="text-[10px]">
                              <ShieldCheck className="me-1 h-3 w-3" />
                              {t("cpaAccessKeys.activeLocalClientKey", {
                                defaultValue: "当前本机使用",
                              })}
                            </Badge>
                          )}
                        </div>
                      </div>
                      <div className="flex items-center gap-1">
                        {!isCurrent && serverConfigQuery.data && (
                          <Button
                            variant="ghost"
                            size="compact"
                            type="button"
                            disabled={remoteBusy}
                            onClick={() =>
                              void handleUseAsLocalClientKey(keyValue)
                            }
                          >
                            {t("cpaAccessKeys.useForLocal", {
                              defaultValue: "设为本机密钥",
                            })}
                          </Button>
                        )}
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          aria-label={
                            revealed
                              ? t("common.hide", { defaultValue: "隐藏" })
                              : t("common.show", { defaultValue: "显示" })
                          }
                          onClick={() =>
                            setRevealedMap((prev) => ({
                              ...prev,
                              [revealId]: !revealed,
                            }))
                          }
                        >
                          {revealed ? (
                            <EyeOff className="h-3.5 w-3.5" />
                          ) : (
                            <Eye className="h-3.5 w-3.5" />
                          )}
                        </Button>
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          aria-label={t("common.copy", {
                            defaultValue: "复制",
                          })}
                          onClick={() => void copyText(keyValue)}
                        >
                          <Copy className="h-3.5 w-3.5" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          aria-label={t("common.edit", {
                            defaultValue: "编辑",
                          })}
                          disabled={remoteBusy}
                          onClick={() => {
                            setEditingRemoteIdx(idx);
                            setEditRemoteKeyValue(keyValue);
                            setFormError(null);
                          }}
                        >
                          <Pencil className="h-3.5 w-3.5" />
                        </Button>
                        <Button
                          variant="ghost"
                          size="compact"
                          type="button"
                          aria-label={t("common.delete", {
                            defaultValue: "删除",
                          })}
                          disabled={remoteBusy}
                          onClick={() => setDeletingRemoteIdx(idx)}
                        >
                          <Trash2 className="h-3.5 w-3.5 text-danger-text" />
                        </Button>
                      </div>
                    </>
                  )}
                </div>
              );
            })}
          </div>
        )}

        <ConfirmDialog
          isOpen={deletingRemoteIdx != null}
          variant="destructive"
          title={t("cpaAccessKeys.deleteTitle", {
            defaultValue: "删除远程 CPA 客户端密钥",
          })}
          message={
            deletingIsActive
              ? t("cpaAccessKeys.deleteActiveWarning", {
                  defaultValue:
                    "该密钥正作为本机 Agent 访问密钥使用，删除后本机请求将鉴权失败！确定继续删除吗？",
                })
              : deletingIsLast
                ? t("cpaAccessKeys.deleteLastWarning", {
                    defaultValue:
                      "这是远程 CPA 的最后一条客户端密钥，删除后推理端口将变为无密钥开放访问。确定删除吗？",
                  })
                : t("cpaAccessKeys.deleteConfirm", {
                    defaultValue:
                      "删除后使用该密钥的客户端将立即失去访问权限，确定继续吗？",
                  })
          }
          confirmText={t("common.delete")}
          onConfirm={() => void handleConfirmDeleteRemote()}
          onCancel={() => setDeletingRemoteIdx(null)}
        />
      </div>
    );
  }

  // ─── Render: Local Mode Named External Keys + Live CPA Keys ──

  if (!supportsExternalKeys) return null;

  return (
    <div className="space-y-3 border-t border-border px-4 py-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
          <KeyRound className="h-4 w-4 text-fg-2" />
          <span>
            {t("universalGateway.apiKeys", {
              defaultValue: "外部工具 API Keys",
            })}
          </span>
          {externalKeys.length > 0 && (
            <Badge variant="secondary" className="text-[10px]">
              {externalKeys.length}
            </Badge>
          )}
          <HelpTip
            title={t("universalGateway.apiKeys", {
              defaultValue: "外部工具 API Keys",
            })}
          >
            {t("universalGateway.apiKeysHint", {
              defaultValue:
                "持久化保存于 ~/.agent-party/cpa/client-keys.json，支持自定义或随机密钥、轮换与独立用量归因，热同步至 CPA access.api-keys。",
            })}
          </HelpTip>
        </div>
      </div>

      {/* Create form: name + optional custom key + random generator */}
      <div className="flex flex-wrap items-center gap-2">
        <Input
          value={newLocalName}
          placeholder={t("universalGateway.keyNamePlaceholder", {
            defaultValue: "备注名称，如 Cursor / Cline",
          })}
          onChange={(e) => {
            setNewLocalName(e.target.value);
            setFormError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") void handleCreateLocalKey();
          }}
          className="h-8 w-[180px] text-xs"
        />
        <Input
          value={newLocalKey}
          placeholder={t("cpaAccessKeys.customKeyOptional", {
            defaultValue: "自定义密钥（留空自动生成）",
          })}
          onChange={(e) => {
            setNewLocalKey(e.target.value);
            setFormError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") void handleCreateLocalKey();
          }}
          className="h-8 min-w-[200px] flex-1 font-mono text-xs"
        />
        <Button
          variant="ghost"
          size="compact"
          type="button"
          disabled={localBusy}
          onClick={() => {
            setNewLocalKey(generateSecureCpaApiKey("sk-ap-ext-"));
            setFormError(null);
          }}
        >
          <Sparkles className="h-3.5 w-3.5" />
          {t("cpaAccessKeys.generate", { defaultValue: "随机生成" })}
        </Button>
        <Button
          variant="neutral"
          size="regular"
          type="button"
          disabled={!newLocalName.trim() || localBusy}
          onClick={() => void handleCreateLocalKey()}
        >
          {createExternalKey.isPending ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <Plus className="h-3.5 w-3.5" />
          )}
          {t("universalGateway.createKey", { defaultValue: "生成 Key" })}
        </Button>
      </div>

      {formError && (
        <p role="alert" className="text-caption text-danger-text">
          {formError}
        </p>
      )}

      {externalKeys.length === 0 ? (
        <p className="text-caption text-fg-3">
          {t("universalGateway.noKeys", {
            defaultValue: "尚未创建外部工具 API Key",
          })}
        </p>
      ) : (
        <div className="space-y-1.5">
          {externalKeys.map((apiKey) => {
            const revealed = Boolean(revealedMap[apiKey.id]);
            const isEditing = editingLocalId === apiKey.id;
            return (
              <div
                key={apiKey.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-2 text-caption"
              >
                {isEditing ? (
                  <div className="flex flex-1 flex-wrap items-center gap-2">
                    <Input
                      value={editLocalName}
                      disabled={localBusy}
                      onChange={(e) => {
                        setEditLocalName(e.target.value);
                        setFormError(null);
                      }}
                      placeholder={t("universalGateway.keyNamePlaceholder", {
                        defaultValue: "备注名称",
                      })}
                      className="h-7 w-[150px] text-xs"
                    />
                    <Input
                      value={editLocalKey}
                      disabled={localBusy}
                      onChange={(e) => {
                        setEditLocalKey(e.target.value);
                        setFormError(null);
                      }}
                      className="h-7 min-w-[200px] flex-1 font-mono text-xs"
                    />
                    <Button
                      variant="ghost"
                      size="compact"
                      type="button"
                      disabled={localBusy}
                      onClick={() =>
                        setEditLocalKey(generateSecureCpaApiKey("sk-ap-ext-"))
                      }
                    >
                      <Sparkles className="h-3 w-3" />
                      {t("cpaAccessKeys.rotate", { defaultValue: "随机轮换" })}
                    </Button>
                    <Button
                      variant="solid"
                      size="compact"
                      type="button"
                      disabled={localBusy}
                      onClick={() => void handleSaveEditLocal()}
                    >
                      <Check className="h-3 w-3" />
                      {t("common.save")}
                    </Button>
                    <Button
                      variant="ghost"
                      size="compact"
                      type="button"
                      disabled={localBusy}
                      onClick={() => {
                        setEditingLocalId(null);
                        setFormError(null);
                      }}
                    >
                      <X className="h-3 w-3" />
                    </Button>
                  </div>
                ) : (
                  <>
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="font-medium text-fg-1">{apiKey.name}</div>
                      <div className="truncate font-mono text-fg-2">
                        {revealed ? apiKey.key : maskKey(apiKey.key)}
                      </div>
                    </div>
                    <div className="flex items-center gap-1">
                      <Switch
                        aria-label={apiKey.name}
                        checked={apiKey.enabled}
                        disabled={localBusy}
                        onCheckedChange={(checked) =>
                          toggleExternalKey.mutate({
                            keyId: apiKey.id,
                            enabled: checked,
                          })
                        }
                      />
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        onClick={() =>
                          setRevealedMap((prev) => ({
                            ...prev,
                            [apiKey.id]: !revealed,
                          }))
                        }
                      >
                        {revealed ? (
                          <EyeOff className="h-3.5 w-3.5" />
                        ) : (
                          <Eye className="h-3.5 w-3.5" />
                        )}
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        onClick={() => void copyText(apiKey.key)}
                      >
                        <Copy className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        aria-label={`${t("common.edit", { defaultValue: "编辑" })} ${apiKey.name}`}
                        disabled={localBusy}
                        onClick={() => handleStartEditLocal(apiKey)}
                      >
                        <Pencil className="h-3.5 w-3.5" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        aria-label={`${t("common.delete")} ${apiKey.name}`}
                        disabled={localBusy}
                        onClick={() => setDeletingLocalKey(apiKey)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Live CPA access.api-keys inspection strip */}
      {residentRunning && liveAccessKeys.length > 0 && (
        <div className="pt-1">
          <button
            type="button"
            onClick={() => setShowLiveLocalKeys((v) => !v)}
            className="inline-flex items-center gap-1 text-[11px] font-medium text-fg-3 hover:text-fg-1"
          >
            {showLiveLocalKeys ? (
              <ChevronDown className="h-3 w-3" />
            ) : (
              <ChevronRight className="h-3 w-3" />
            )}
            <span>
              {t("cpaAccessKeys.liveSummary", {
                count: liveAccessKeys.length,
                defaultValue: `查看 CPA 当前生效的全部 access.api-keys（共 ${liveAccessKeys.length} 条，含内置 Agent 槽位密钥）`,
              })}
            </span>
          </button>

          {showLiveLocalKeys && (
            <div className="mt-2 space-y-1 rounded-md border border-border bg-subtle/40 p-2.5">
              {liveAccessKeys.map((k, idx) => {
                const isExternal = externalKeySet.has(k);
                const isBuiltinSlot = k.startsWith("sk-ap-");
                const revealId = `live-local:${idx}`;
                const revealed = Boolean(revealedMap[revealId]);
                return (
                  <div
                    key={`${idx}-${k.slice(0, 8)}`}
                    className="flex items-center justify-between gap-2 text-[11px]"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="truncate font-mono text-fg-2">
                        {revealed ? k : maskKey(k)}
                      </span>
                      <Badge variant="outline" className="h-4 px-1 text-[10px]">
                        {isExternal
                          ? t("cpaAccessKeys.badgeExternal", {
                              defaultValue: "外部工具",
                            })
                          : isBuiltinSlot
                            ? t("cpaAccessKeys.badgeBuiltin", {
                                defaultValue: "内置槽位",
                              })
                            : t("cpaAccessKeys.badgeCustom", {
                                defaultValue: "CPA 原生",
                              })}
                      </Badge>
                    </div>
                    <div className="flex shrink-0 items-center gap-0.5">
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        onClick={() =>
                          setRevealedMap((prev) => ({
                            ...prev,
                            [revealId]: !revealed,
                          }))
                        }
                      >
                        {revealed ? (
                          <EyeOff className="h-3 w-3" />
                        ) : (
                          <Eye className="h-3 w-3" />
                        )}
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        type="button"
                        onClick={() => void copyText(k)}
                      >
                        <Copy className="h-3 w-3" />
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      <ConfirmDialog
        isOpen={deletingLocalKey != null}
        variant="destructive"
        title={t("cpaAccessKeys.deleteTitle", {
          defaultValue: "删除外部工具 API Key",
        })}
        message={t("cpaAccessKeys.deleteLocalConfirm", {
          name: deletingLocalKey?.name ?? "",
          defaultValue: `确定删除「${deletingLocalKey?.name ?? ""}」吗？删除后将立即从 CPA access.api-keys 中移除。`,
        })}
        confirmText={t("common.delete")}
        onConfirm={() => void handleConfirmDeleteLocal()}
        onCancel={() => setDeletingLocalKey(null)}
      />
    </div>
  );
}
