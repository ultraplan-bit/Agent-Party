import { useTranslation } from "react-i18next";
import {
  ArrowUpCircle,
  LayoutGrid,
  Loader2,
  MoreHorizontal,
  RefreshCw,
} from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { useToolManagement } from "../useToolManagement";

export function AppsPageHeader({
  tools,
  lastChecked,
  updatableCount,
  refetchDesktopStatus,
  refetchCodexDesktopStatus,
  refetchWorkbuddyStatus,
  refreshBaseRuntimes,
  setShowCommands,
  setShowUninstallCommands,
}: {
  tools: ReturnType<typeof useToolManagement>;
  lastChecked: string;
  updatableCount: number;
  refetchDesktopStatus: () => Promise<unknown>;
  refetchCodexDesktopStatus: () => Promise<unknown>;
  refetchWorkbuddyStatus: () => Promise<unknown>;
  refreshBaseRuntimes?: () => Promise<unknown>;
  setShowCommands: (open: boolean) => void;
  setShowUninstallCommands: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  return (
    <AppPageHeader
      icon={<LayoutGrid className="h-5 w-5" strokeWidth={1.5} />}
      title={t("nav.apps")}
      titleExtra={
        <HelpTip title={t("appsPage.helpTitle")}>
          {t("appsPage.helpBody")}
        </HelpTip>
      }
      actions={
        <>
          <span className="hidden whitespace-nowrap text-caption text-fg-3 sm:inline">
            {lastChecked}
          </span>
          {(updatableCount > 0 || tools.batchAction) && (
            <Button
              variant="solid"
              size="compact"
              disabled={tools.isLoadingTools || Boolean(tools.batchAction)}
              aria-busy={Boolean(tools.batchAction)}
              onClick={() =>
                void tools.handleRunToolAction(
                  tools.updatableToolNames,
                  "update",
                  { fromBatchEntry: true },
                )
              }
            >
              {tools.batchAction === "update" ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <ArrowUpCircle className="h-3.5 w-3.5" />
              )}
              {t("settings.updateAllTools", { count: updatableCount })}
            </Button>
          )}
          <Button
            variant="neutral"
            size="compact"
            disabled={tools.isLoadingTools || tools.isAnyBusy}
            onClick={() =>
              void Promise.all([
                tools.checkForUpdates(),
                refetchDesktopStatus(),
                refetchCodexDesktopStatus(),
                refetchWorkbuddyStatus(),
                refreshBaseRuntimes?.(),
              ])
            }
          >
            <RefreshCw
              className={cn(
                "h-3.5 w-3.5",
                tools.isLoadingTools && "animate-spin",
              )}
            />
            {/* 两种文案叠在同一格，按钮按较宽的那个定宽，切换时不改变宽度 */}
            <span className="grid justify-items-center [&>*]:col-start-1 [&>*]:row-start-1">
              <span
                aria-hidden={tools.isLoadingTools}
                className={cn(tools.isLoadingTools && "invisible")}
              >
                {t("appsPage.checkUpdates")}
              </span>
              <span
                aria-hidden={!tools.isLoadingTools}
                className={cn(!tools.isLoadingTools && "invisible")}
              >
                {t("appsPage.checking")}
              </span>
            </span>
          </Button>
          <DropdownMenu>
            <HoverTip content={t("common.more")}>
              <DropdownMenuTrigger asChild>
                <Button
                  variant="quiet"
                  size="icon-compact"
                  className="h-8 w-8"
                  aria-label={t("appsPage.moreActions")}
                >
                  <MoreHorizontal className="h-4 w-4" />
                </Button>
              </DropdownMenuTrigger>
            </HoverTip>
            <DropdownMenuContent align="end">
              <DropdownMenuItem
                disabled={
                  tools.isLoadingTools ||
                  tools.isAnyBusy ||
                  tools.isDiagnosingAll
                }
                onSelect={() => void tools.handleDiagnoseAll()}
              >
                {t("settings.toolDiagnose")}
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => setShowCommands(true)}>
                {t("appsPage.manualCommands")}
              </DropdownMenuItem>
              <DropdownMenuItem
                className="text-danger-text focus:text-danger-text"
                onSelect={() => setShowUninstallCommands(true)}
              >
                {t("settings.manualUninstallCommands")}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </>
      }
    />
  );
}
