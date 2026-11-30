import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { SESSION_SOURCE_PATHS } from "../utils";
import type { SessionManagerState } from "./useSessionManagerState";
import type { SessionManagerActions } from "./useSessionManagerActions";
import { focusSoon } from "./sessionManagerState";
export function SessionEmptyState({
  state,
  actions,
}: {
  state: Pick<
    SessionManagerState,
    | "contentSearchEnabled"
    | "appFilter"
    | "setQuery"
    | "contentSearchError"
    | "retryContentSearch"
    | "trimmedQuery"
    | "isTogglingContentSearch"
    | "toggleContentSearch"
    | "appName"
  >;
  actions: Pick<SessionManagerActions, "refreshList">;
}) {
  const { t } = useTranslation();
  const {
    contentSearchEnabled,
    appFilter,
    setQuery,
    contentSearchError,
    retryContentSearch,
    trimmedQuery,
    isTogglingContentSearch,
    toggleContentSearch,
    appName,
  } = state;
  const { refreshList } = actions;
  if (trimmedQuery) {
    // 正文索引查不出来时，空结果不代表「正文里没有这个词」
    if (contentSearchEnabled && contentSearchError) {
      return (
        <EmptyState
          title={t("sessionManager.contentSearchFailed", {
            defaultValue: "正文搜索失败，暂时只能按标题、目录和首末消息查找",
          })}
          hint={contentSearchError}
          primaryAction={{
            label: t("common.retry", { defaultValue: "重试" }),
            onClick: retryContentSearch,
          }}
          action={t("sessionManager.clearSearchAction", {
            defaultValue: "清除搜索",
          })}
          onAction={() => {
            setQuery("");
            focusSoon(["session-search"]);
          }}
        />
      );
    }
    return (
      <EmptyState
        title={
          contentSearchEnabled
            ? t("sessionManager.emptySearchContent", {
                defaultValue: "没有会话的标题、目录或消息正文包含“{{query}}”",
                query: trimmedQuery,
              })
            : t("sessionManager.emptySearch", {
                defaultValue: "没有标题、目录或首末消息匹配“{{query}}”的会话",
                query: trimmedQuery,
              })
        }
        hint={
          contentSearchEnabled
            ? undefined
            : t("sessionManager.emptySearchEnableContentHint", {
                defaultValue: "开启后会在本地为消息正文建立索引",
              })
        }
        primaryAction={
          contentSearchEnabled
            ? undefined
            : {
                label: t("sessionManager.emptySearchEnableContent", {
                  defaultValue: "搜索消息正文",
                }),
                disabled: isTogglingContentSearch,
                onClick: () => toggleContentSearch(true),
              }
        }
        action={t("sessionManager.clearSearchAction", {
          defaultValue: "清除搜索",
        })}
        onAction={() => {
          setQuery("");
          focusSoon(["session-search"]);
        }}
      />
    );
  }
  return (
    <EmptyState
      title={
        appFilter === "all"
          ? t("sessionManager.emptyAll", {
              defaultValue: "还没有会话记录",
            })
          : t("sessionManager.emptyApp", {
              defaultValue: "还没有 {{app}} 的会话记录",
              app: appName(appFilter),
            })
      }
      hint={
        appFilter === "all"
          ? undefined
          : t("sessionManager.emptyAppHint", {
              defaultValue: "Agent Party 读取 {{path}} 下的会话数据",
              path: SESSION_SOURCE_PATHS[appFilter][0],
            })
      }
      action={t("common.refresh", { defaultValue: "刷新" })}
      onAction={() => void refreshList()}
    />
  );
}
function EmptyState({
  title,
  hint,
  primaryAction,
  action,
  onAction,
}: {
  title: string;
  hint?: string;
  /** 排在 action 前面的实心按钮（如没开正文搜索时的「搜索消息正文」） */
  primaryAction?: { label: string; disabled?: boolean; onClick: () => void };
  action: string;
  onAction: () => void;
}) {
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-1.5 px-6 pb-10 text-center">
      <p className="m-0 max-w-[560px] text-section text-fg-1">{title}</p>
      {hint && <p className="m-0 text-caption text-fg-2">{hint}</p>}
      <div className="mt-2.5 flex flex-wrap items-center justify-center gap-2">
        {primaryAction && (
          <Button
            variant="solid"
            size="regular"
            disabled={primaryAction.disabled}
            onClick={primaryAction.onClick}
          >
            {primaryAction.label}
          </Button>
        )}
        <Button variant="neutral" size="regular" onClick={onAction}>
          {action}
        </Button>
      </div>
    </div>
  );
}
