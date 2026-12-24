import { useTranslation } from "react-i18next";
import { Check, History, MoreHorizontal, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { cn } from "@/lib/utils";
import { sessionMenuItemClass } from "../SessionItem";
import { focusSoon } from "./sessionManagerState";
import type { SessionManagerState } from "./useSessionManagerState";
import type { SessionManagerActions } from "./useSessionManagerActions";
export function SessionManagerHeader({
  state,
  actions,
  onOpenTerminalSettings,
}: {
  state: Pick<
    SessionManagerState,
    | "settings"
    | "isFetching"
    | "contentSearchEnabled"
    | "setWhereOpen"
    | "isTogglingContentSearch"
    | "toggleContentSearch"
    | "readerSession"
  >;
  actions: Pick<SessionManagerActions, "enterSelection" | "refreshList">;
  onOpenTerminalSettings: (() => void) | undefined;
}) {
  const { t } = useTranslation();
  const {
    settings,
    isFetching,
    contentSearchEnabled,
    setWhereOpen,
    isTogglingContentSearch,
    toggleContentSearch,
    readerSession,
  } = state;
  const { enterSelection, refreshList } = actions;
  return (
    <>
      {!readerSession && (
        <AppPageHeader
          icon={<History className="h-5 w-5" strokeWidth={1.5} />}
          title={t("nav.sessions", { defaultValue: "会话" })}
          titleExtra={
            <HelpTip
              title={t("sessionManager.helpTitle", {
                defaultValue: "会话从哪里来",
              })}
            >
              {t("sessionManager.helpBody", {
                defaultValue:
                  "Agent Party 读取各个应用保存在本机的会话记录，位置见右上角 ⋯ 里的「会话记录在哪里」。Claude Desktop 没有单独的会话记录。",
              })}
            </HelpTip>
          }
          actions={
            <>
              <Button
                variant="neutral"
                size="compact"
                disabled={isFetching}
                aria-busy={isFetching}
                onClick={() => void refreshList()}
              >
                <RefreshCw
                  aria-hidden="true"
                  className={cn(
                    "h-3.5 w-3.5",
                    isFetching && "motion-safe:animate-spin",
                  )}
                />
                {t("common.refresh", { defaultValue: "刷新" })}
              </Button>
              <DropdownMenu>
                <HoverTip content={t("common.more", { defaultValue: "更多" })}>
                  <DropdownMenuTrigger asChild>
                    <Button
                      variant="quiet"
                      size="icon-compact"
                      className="h-8 w-8"
                      aria-label={t("sessionManager.moreActions", {
                        defaultValue: "会话的更多操作",
                      })}
                    >
                      <MoreHorizontal className="h-4 w-4" />
                    </Button>
                  </DropdownMenuTrigger>
                </HoverTip>
                <DropdownMenuContent
                  align="end"
                  className="w-[196px] rounded-panel p-1 shadow-v7-md"
                >
                  <DropdownMenuItem
                    className={sessionMenuItemClass}
                    onSelect={() => {
                      enterSelection();
                      focusSoon(["session-search"]);
                    }}
                  >
                    {t("sessionManager.selectMany", {
                      defaultValue: "选择多个…",
                    })}
                  </DropdownMenuItem>
                  {onOpenTerminalSettings && (
                    <DropdownMenuItem
                      className={sessionMenuItemClass}
                      onSelect={onOpenTerminalSettings}
                    >
                      {t("sessionManager.preferredTerminal", {
                        defaultValue: "首选终端…",
                      })}
                    </DropdownMenuItem>
                  )}
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    role="menuitemcheckbox"
                    aria-checked={contentSearchEnabled}
                    disabled={isTogglingContentSearch || !settings}
                    className={sessionMenuItemClass}
                    onSelect={() => toggleContentSearch(!contentSearchEnabled)}
                  >
                    <span className="min-w-0 flex-1 truncate">
                      {t("sessionManager.contentSearchToggle", {
                        defaultValue: "搜索消息正文",
                      })}
                    </span>
                    <Check
                      aria-hidden="true"
                      strokeWidth={1.5}
                      className={cn(
                        "h-3.5 w-3.5 shrink-0",
                        !contentSearchEnabled && "invisible",
                      )}
                    />
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    className={sessionMenuItemClass}
                    onSelect={() => setWhereOpen(true)}
                  >
                    {t("sessionManager.whereMenu", {
                      defaultValue: "会话记录在哪里…",
                    })}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </>
          }
        />
      )}
    </>
  );
}
