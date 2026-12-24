import { useTranslation } from "react-i18next";
import { ChevronDown, MoreHorizontal, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { SkillsIcon } from "@/components/BrandIcons";
import { NeutralBadge } from "@/components/mcp/AppMatrix";
import type { SkillsPanelState } from "./useSkillsPanelState";
import type { SkillWriteActions } from "./useSkillWriteActions";
import type { SkillTransferActions } from "./useSkillTransferActions";
export function SkillsHeaderActions({
  state,
  writes,
  transfers,
  compact = false,
}: {
  state: Pick<
    SkillsPanelState,
    | "setView"
    | "setStorageOpen"
    | "setRepoManagerOpen"
    | "resyncPending"
    | "canResync"
    | "controlsDisabled"
    | "nInstalled"
    | "nUnmanaged"
  >;
  writes: Pick<SkillWriteActions, "handleCheckUpdates" | "handleResyncToApps">;
  transfers: Pick<
    SkillTransferActions,
    | "handleOpenImport"
    | "handleImportFromFolder"
    | "handleInstallFromZip"
    | "handleInstallFromMdFile"
    | "handleOpenRestoreFromBackup"
  >;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const {
    setView,
    setStorageOpen,
    setRepoManagerOpen,
    resyncPending,
    canResync,
    controlsDisabled,
    nInstalled,
    nUnmanaged,
  } = state;
  const { handleCheckUpdates, handleResyncToApps } = writes;
  const {
    handleOpenImport,
    handleImportFromFolder,
    handleInstallFromZip,
    handleInstallFromMdFile,
    handleOpenRestoreFromBackup,
  } = transfers;
  return (
    <div className="flex items-center gap-1.5">
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            type="button"
            variant="solid"
            size={compact ? "compact" : "regular"}
            className="pe-2.5"
            disabled={controlsDisabled}
          >
            <Plus className="h-4 w-4" strokeWidth={2} />
            {t("skillsPage.add")}
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="min-w-[240px]">
          <DropdownMenuItem onSelect={() => setView("discover")}>
            {t("skillsPage.addMenu.discover")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void handleOpenImport()}>
            <span className="flex-1">{t("skillsPage.addMenu.import")}</span>
            {nUnmanaged > 0 && <NeutralBadge>{nUnmanaged}</NeutralBadge>}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void handleImportFromFolder()}>
            {t("skillsPage.addMenu.folder")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void handleInstallFromZip()}>
            {t("skillsPage.addMenu.zip")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => void handleInstallFromMdFile()}>
            {t("skillsPage.addMenu.file")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <DropdownMenu>
        <HoverTip content={t("common.more")}>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="quiet"
              size="icon-compact"
              className="h-8 w-8"
              aria-label={t("skills.moreActions")}
            >
              <MoreHorizontal className="h-4 w-4" strokeWidth={1.5} />
            </Button>
          </DropdownMenuTrigger>
        </HoverTip>
        <DropdownMenuContent align="end" className="min-w-[200px]">
          <DropdownMenuItem
            disabled={controlsDisabled || nInstalled === 0}
            onSelect={() => void handleCheckUpdates()}
          >
            {t("skills.checkUpdates")}
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={controlsDisabled}
            onSelect={() => void handleOpenRestoreFromBackup()}
          >
            {t("skillsPage.moreMenu.restore")}
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={controlsDisabled}
            onSelect={() => setRepoManagerOpen(true)}
          >
            {t("skillsPage.moreMenu.repos")}
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={
              controlsDisabled ||
              resyncPending ||
              nInstalled === 0 ||
              !canResync
            }
            onSelect={() => void handleResyncToApps()}
          >
            {t("skills.storageSheet.resync")}
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => setStorageOpen(true)}>
            {t("skills.storageSheet.open")}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}

export function SkillsPanelHeader({
  state,
  writes,
  transfers,
}: {
  state: Pick<
    SkillsPanelState,
    | "libraryOnly"
    | "setView"
    | "setStorageOpen"
    | "setRepoManagerOpen"
    | "resyncPending"
    | "canResync"
    | "controlsDisabled"
    | "nInstalled"
    | "nUnmanaged"
  >;
  writes: Pick<SkillWriteActions, "handleCheckUpdates" | "handleResyncToApps">;
  transfers: Pick<
    SkillTransferActions,
    | "handleOpenImport"
    | "handleImportFromFolder"
    | "handleInstallFromZip"
    | "handleInstallFromMdFile"
    | "handleOpenRestoreFromBackup"
  >;
}) {
  const { t } = useTranslation();
  return (
    <AppPageHeader
      icon={<SkillsIcon size={20} />}
      title={state.libraryOnly ? t("nav.skillsLibrary") : t("nav.skills")}
      titleExtra={
        <HelpTip title={t("skillsPage.helpTitle")}>
          {t("skillsPage.help")}
        </HelpTip>
      }
      actions={
        <SkillsHeaderActions
          state={state}
          writes={writes}
          transfers={transfers}
        />
      }
    />
  );
}
