import { useMemo, useState } from "react";
import { Pencil, Plug, Plus, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  useDeleteUnifiedProviderMutation,
  useProviderReferencesQuery,
  useSaveUnifiedProviderMutation,
  useUnifiedProvidersQuery,
} from "@/lib/query/providerLibrary";
import type { ProviderProtocol, UnifiedProvider } from "@/types";
import { UnifiedProviderForm } from "./UnifiedProviderForm";

const PROTOCOL_LABELS: Record<ProviderProtocol, string> = {
  anthropic: "Anthropic",
  openai_responses: "OpenAI Responses",
  openai_chat: "OpenAI Chat",
  gemini: "Gemini",
  bedrock: "Bedrock",
  vertex: "Vertex",
  azure: "Azure",
  mistral: "Mistral",
  official: "Official",
};

function compatibilityBadges(provider: UnifiedProvider): string[] {
  const badges: string[] = [];
  const { protocol, connection } = provider;
  if (
    protocol === "anthropic" &&
    connection.auth.type === "static_key" &&
    !connection.isFullUrl &&
    !connection.officialApp
  ) {
    badges.push("Claude 直连 / 项目直连");
  }
  if (
    ["anthropic", "openai_chat", "openai_responses", "gemini"].includes(
      protocol,
    ) ||
    (connection.auth.type === "managed_account" &&
      ["codex_oauth", "github_copilot", "xai_oauth"].includes(
        connection.auth.authProvider,
      ))
  ) {
    badges.push("CPA 路由 / 项目聚合");
  }
  if (
    protocol === "openai_responses" &&
    connection.auth.type === "static_key" &&
    !connection.officialApp
  ) {
    badges.push("Codex 直连");
  }
  if (protocol === "gemini" && !connection.officialApp) {
    badges.push("Gemini");
  }
  if (connection.officialApp) {
    badges.push(`${connection.officialApp} 官方`);
  }
  return badges;
}

function ProviderRow({
  provider,
  confirming,
  deleting,
  onEdit,
  onRequestDelete,
  onCancelDelete,
  onConfirmDelete,
}: {
  provider: UnifiedProvider;
  confirming: boolean;
  deleting: boolean;
  onEdit: () => void;
  onRequestDelete: () => void;
  onCancelDelete: () => void;
  onConfirmDelete: () => void;
}) {
  const { t } = useTranslation();
  const refsQuery = useProviderReferencesQuery(provider.id, confirming);
  const refs = refsQuery.data ?? [];
  const blocked = refs.length > 0;
  const endpointCount = Object.keys(provider.endpoints ?? {}).length;
  const caps = compatibilityBadges(provider);

  const authLabel =
    provider.connection.auth.type === "static_key"
      ? provider.connection.auth.authScheme === "api_key"
        ? "API Key"
        : "Auth Token"
      : provider.connection.auth.type === "managed_account"
        ? `OAuth · ${provider.connection.auth.authProvider}`
        : t("providerLibrary.authNativeLogin", { defaultValue: "原生登录" });

  return (
    <li className="flex flex-col gap-2.5 rounded-panel border border-border bg-surface p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-fg-1">{provider.name}</span>
            <Badge variant="outline" className="text-badge">
              {PROTOCOL_LABELS[provider.protocol] ?? provider.protocol}
            </Badge>
            <Badge variant="secondary" className="text-badge">
              {authLabel}
            </Badge>
            {endpointCount > 0 && (
              <Badge variant="outline" className="text-badge text-fg-2">
                {t("providerLibrary.spareEndpoints", {
                  count: endpointCount,
                  defaultValue: "+{{count}} 备用地址",
                })}
              </Badge>
            )}
          </div>
          {provider.connection.baseUrl && (
            <p className="truncate font-mono text-xs text-fg-2">
              {provider.connection.baseUrl}
            </p>
          )}
          {provider.notes && (
            <p className="text-xs text-fg-2">{provider.notes}</p>
          )}
          {caps.length > 0 && (
            <div className="flex flex-wrap gap-1.5 pt-1">
              {caps.map((cap) => (
                <span
                  key={cap}
                  className="rounded-control bg-subtle px-2 py-0.5 text-[11px] text-fg-2"
                >
                  {cap}
                </span>
              ))}
            </div>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {!confirming ? (
            <>
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={deleting}
                onClick={onEdit}
              >
                <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                {t("common.edit")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={deleting}
                onClick={onRequestDelete}
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                {t("common.delete")}
              </Button>
            </>
          ) : (
            <>
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={deleting}
                onClick={onCancelDelete}
              >
                {t("common.cancel")}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="destructive"
                disabled={deleting || refsQuery.isPending || blocked}
                onClick={onConfirmDelete}
              >
                {t("common.delete")}
              </Button>
            </>
          )}
        </div>
      </div>

      {confirming && (
        <div
          role="alert"
          className="rounded-control border border-border bg-subtle px-3 py-2 text-xs"
        >
          {refsQuery.isPending ? (
            <span className="text-fg-2">{t("common.loading")}</span>
          ) : blocked ? (
            <div className="space-y-1 text-warning-text">
              <p className="font-medium">
                {t("providerLibrary.inUseCannotDelete", {
                  defaultValue:
                    "该供应商正在被以下位置使用，请先解除引用后再删除：",
                })}
              </p>
              <p>
                {refs.map((ref) => `${ref.label} (${ref.scope})`).join(" · ")}
              </p>
            </div>
          ) : (
            <p className="text-danger-text">
              {t("confirm.deleteProviderMessage", { name: provider.name })}
            </p>
          )}
        </div>
      )}
    </li>
  );
}

export function UnifiedProviderLibraryPage() {
  const { t } = useTranslation();
  const query = useUnifiedProvidersQuery();
  const saveMutation = useSaveUnifiedProviderMutation();
  const deleteMutation = useDeleteUnifiedProviderMutation();

  const [search, setSearch] = useState("");
  const [protocolFilter, setProtocolFilter] = useState<string>("all");
  const [editing, setEditing] = useState<UnifiedProvider | "new" | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const providers = useMemo(
    () => Object.values(query.data ?? {}),
    [query.data],
  );

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return providers.filter((item) => {
      if (protocolFilter !== "all" && item.protocol !== protocolFilter) {
        return false;
      }
      if (!q) return true;
      return [
        item.name,
        item.connection.baseUrl,
        item.notes,
        item.websiteUrl,
        item.protocol,
      ].some((field) => field?.toLowerCase().includes(q));
    });
  }, [providers, protocolFilter, search]);

  return (
    <>
      <AppPageHeader
        icon={<Plug className="h-5 w-5" strokeWidth={1.5} />}
        title={t("nav.providerLibrary", { defaultValue: "供应商库" })}
        actions={
          <Button
            type="button"
            size="sm"
            disabled={editing !== null}
            onClick={() => {
              setConfirmDeleteId(null);
              setEditing("new");
            }}
          >
            <Plus className="h-4 w-4" aria-hidden="true" />
            {t("providerLibrary.add", { defaultValue: "新建供应商" })}
          </Button>
        }
      />
      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable px-6 pb-10 pt-4"
      >
        <div className="mx-auto max-w-4xl space-y-4">
          <p className="text-xs leading-relaxed text-fg-2">
            {t("providerLibrary.subtitle", {
              defaultValue:
                "统一管理所有 API 连接与官方/托管账号。全局配置、项目独立直连与项目级 CPA 本地路由/聚合均按目标自动转译适配，编辑密钥不静默修改已部署的项目文件。",
            })}
          </p>

          {editing !== null && (
            <UnifiedProviderForm
              provider={editing === "new" ? null : editing}
              isSaving={saveMutation.isPending}
              onCancel={() => setEditing(null)}
              onSave={async (next, endpointChanges) => {
                await saveMutation.mutateAsync({
                  provider: next,
                  endpointChanges,
                });
                setEditing(null);
              }}
            />
          )}

          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-52 flex-1">
              <Search
                aria-hidden="true"
                className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-fg-3"
              />
              <Input
                type="search"
                className="ps-9"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={t("provider.searchPlaceholder")}
                aria-label={t("provider.searchAriaLabel")}
              />
            </div>
            <div className="flex flex-wrap gap-1">
              {(
                [
                  ["all", t("common.all", { defaultValue: "全部" })],
                  ["anthropic", "Anthropic"],
                  ["openai_responses", "OpenAI Responses"],
                  ["openai_chat", "OpenAI Chat"],
                  ["gemini", "Gemini"],
                  ["official", t("providerLibrary.official", { defaultValue: "官方" })],
                ] as const
              ).map(([key, label]) => (
                <Button
                  key={key}
                  type="button"
                  size="sm"
                  variant={protocolFilter === key ? "default" : "outline"}
                  onClick={() => setProtocolFilter(key)}
                >
                  {label}
                </Button>
              ))}
            </div>
          </div>

          {query.isPending ? (
            <p role="status" className="py-8 text-center text-sm text-fg-2">
              {t("common.loading")}
            </p>
          ) : filtered.length === 0 ? (
            <div className="rounded-panel border border-dashed border-border bg-subtle p-8 text-center text-sm text-fg-2">
              {t(
                search.trim() || protocolFilter !== "all"
                  ? "provider.noSearchResults"
                  : "provider.noProviders",
              )}
            </div>
          ) : (
            <ul className="space-y-2.5">
              {filtered.map((item) => (
                <ProviderRow
                  key={item.id}
                  provider={item}
                  confirming={confirmDeleteId === item.id}
                  deleting={deleteMutation.isPending}
                  onEdit={() => {
                    setConfirmDeleteId(null);
                    setEditing(item);
                  }}
                  onRequestDelete={() => setConfirmDeleteId(item.id)}
                  onCancelDelete={() => setConfirmDeleteId(null)}
                  onConfirmDelete={() => {
                    deleteMutation.mutate(item.id, {
                      onSuccess: () => setConfirmDeleteId(null),
                    });
                  }}
                />
              ))}
            </ul>
          )}
        </div>
      </div>
    </>
  );
}

export default UnifiedProviderLibraryPage;
