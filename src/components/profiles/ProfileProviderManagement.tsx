import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Pencil, Search, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { providersApi } from "@/lib/api";
import type { ProfileScope } from "@/lib/api/profiles";
import { useDeleteProviderMutation } from "@/lib/query/mutations";
import { useProfilesQuery } from "@/lib/query/profiles";
import { useAppMode } from "@/lib/query/proxy";
import type { Provider } from "@/types";
import { extractProviderBaseUrl } from "@/utils/codexConfigUtils";

export function ProfileProviderManagement({
  scope,
  providers,
  selectedId,
  search,
  onSearch,
  onEdit,
}: {
  scope: ProfileScope;
  providers: Record<string, Provider>;
  selectedId: string | null;
  search: string;
  onSearch: (value: string) => void;
  onEdit: (provider: Provider) => void;
}) {
  const { t } = useTranslation();
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const remove = useDeleteProviderMutation(scope);
  const profiles = useProfilesQuery();
  const desktop = scope === "claude-desktop";
  const mode = useAppMode(scope, !desktop);
  const current = useQuery({
    queryKey: ["providers", scope, "current"],
    queryFn: () => providersApi.getCurrent(scope),
    enabled: desktop,
  });
  const connection = desktop ? current : mode;
  const failed = profiles.isError || connection.isError;
  const checking =
    profiles.isFetching ||
    connection.isFetching ||
    !profiles.data ||
    !connection.isSuccess;
  const keyword = search.trim().toLowerCase();
  const matches = Object.values(providers).filter(
    (provider) =>
      !keyword ||
      [
        provider.name,
        provider.notes,
        provider.websiteUrl,
        extractProviderBaseUrl(provider.settingsConfig),
      ].some((value) => value?.toLowerCase().includes(keyword)),
  );
  const reasonFor = (id: string) => {
    const names = profiles.data?.profiles
      .filter(
        (item) =>
          item.payload.providers[scope] === id ||
          (scope === "claude" &&
            item.payload.claudeProjectProxyMembers?.includes(id)),
      )
      .map((item) => item.name);
    if (names?.length)
      return t("profiles.editor.providerUsedByProfile", {
        names: names.join(", "),
      });
    if (id === selectedId) return t("profiles.editor.providerSelected");
    if (desktop)
      return current.data === id
        ? t("providerCard.reason.inUseCannotDelete")
        : undefined;
    if (mode.data?.mode !== "direct" && mode.data?.routeProviderId === id)
      return t("providerCard.reason.inUseCannotDelete");
    if (mode.data?.directProviderId === id)
      return t(
        mode.data.mode === "direct"
          ? "providerCard.reason.inUseCannotDelete"
          : "providerCard.reason.directDefaultCannotDelete",
      );
  };
  return (
    <div
      className="space-y-3 rounded-control border border-border bg-subtle p-3 text-sm"
      data-unsaved-ignore
    >
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-fg-3"
        />
        <Input
          type="search"
          autoFocus
          className="bg-surface ps-9"
          aria-label={t("provider.searchAriaLabel")}
          placeholder={t("provider.searchPlaceholder")}
          value={search}
          onKeyDown={(event) => {
            if (event.key === "Enter") event.preventDefault();
          }}
          onChange={(event) => {
            onSearch(event.target.value);
            setConfirmId(null);
          }}
        />
      </div>
      {failed && (
        <div role="alert" className="flex items-center gap-2 text-danger-text">
          {t("profiles.editor.providerReferencesUnavailable")}
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              void profiles.refetch();
              void connection.refetch();
            }}
          >
            {t("common.retry")}
          </Button>
        </div>
      )}
      <ul
        aria-label={t("profiles.editor.manageProviders")}
        className="max-h-80 divide-y divide-border overflow-y-auto rounded-control border border-border bg-surface"
      >
        {matches.map((item) => {
          const reason = reasonFor(item.id);
          const confirming = confirmId === item.id && !reason && !failed;
          return (
            <li
              key={item.id}
              className="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2.5"
            >
              <div className="min-w-0 flex-1 basis-52 [overflow-wrap:anywhere]">
                <div className="font-medium text-fg-1">{item.name}</div>
                {confirming ? (
                  <p role="alert" className="text-xs text-danger-text">
                    {t("confirm.deleteProviderMessage", { name: item.name })}
                  </p>
                ) : (
                  reason && <p className="mt-0.5 text-xs text-fg-2">{reason}</p>
                )}
              </div>
              <div className="flex gap-1">
                {confirming ? (
                  <>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => setConfirmId(null)}
                    >
                      {t("common.cancel")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="destructive"
                      disabled={checking || remove.isPending}
                      onClick={() =>
                        remove.mutate(item.id, {
                          onSuccess: () => {
                            setConfirmId(null);
                          },
                        })
                      }
                    >
                      {t("common.delete")}
                    </Button>
                  </>
                ) : (
                  <>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => onEdit(item)}
                    >
                      <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                      {t("common.edit")}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={
                        Boolean(reason) ||
                        checking ||
                        failed ||
                        remove.isPending
                      }
                      onClick={() => setConfirmId(item.id)}
                    >
                      <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                      {t("common.delete")}
                    </Button>
                  </>
                )}
              </div>
            </li>
          );
        })}
        {!matches.length && (
          <li className="p-3 text-center text-fg-2">
            {t(keyword ? "provider.noSearchResults" : "provider.noProviders")}
          </li>
        )}
      </ul>
    </div>
  );
}
