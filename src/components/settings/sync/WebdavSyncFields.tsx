import {
  Link2,
  UploadCloud,
  DownloadCloud,
  Save,
  Check,
  Info,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { WEBDAV_PRESETS } from "./syncSettings";
import type { WebdavSync } from "./useWebdavSync";
import { ActionButton } from "./SyncActionButton";
export function WebdavSyncFields({
  webdav,
}: {
  webdav: Pick<
    WebdavSync,
    | "actionState"
    | "dirty"
    | "justSaved"
    | "form"
    | "presetId"
    | "activePreset"
    | "setShowClearConfirm"
    | "updateField"
    | "handlePresetChange"
    | "handleBaseUrlBlur"
    | "handleAutoSyncChange"
    | "handleTest"
    | "handleSave"
    | "handleUploadClick"
    | "handleDownloadClick"
    | "isLoading"
    | "hasSavedConfig"
    | "lastSyncDisplay"
    | "lastError"
    | "showAutoSyncError"
  >;
}) {
  const { t } = useTranslation();
  const {
    actionState,
    dirty,
    justSaved,
    form,
    presetId,
    activePreset,
    setShowClearConfirm,
    updateField,
    handlePresetChange,
    handleBaseUrlBlur,
    handleAutoSyncChange,
    handleTest,
    handleSave,
    handleUploadClick,
    handleDownloadClick,
    isLoading,
    hasSavedConfig,
    lastSyncDisplay,
    lastError,
    showAutoSyncError,
  } = webdav;
  return (
    <div className="space-y-4 rounded-lg border border-border bg-subtle p-6">
      {/* Config fields */}
      <div className="space-y-3">
        {/* Service preset selector */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.presets.label")}
          </label>
          <Select
            value={presetId}
            onValueChange={handlePresetChange}
            disabled={isLoading}
          >
            <SelectTrigger className="text-xs flex-1">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {WEBDAV_PRESETS.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {t(preset.label)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {/* Server URL */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.baseUrl")}
          </label>
          <Input
            value={form.baseUrl}
            onChange={(e) => updateField("baseUrl", e.target.value)}
            onBlur={handleBaseUrlBlur}
            placeholder={t("settings.webdavSync.baseUrlPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Username */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.username")}
          </label>
          <Input
            value={form.username}
            onChange={(e) => updateField("username", e.target.value)}
            placeholder={t("settings.webdavSync.usernamePlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Password */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.password")}
          </label>
          <Input
            type="password"
            value={form.password}
            onChange={(e) => updateField("password", e.target.value)}
            placeholder={t("settings.webdavSync.passwordPlaceholder")}
            className="text-xs flex-1"
            autoComplete="off"
            disabled={isLoading}
          />
        </div>

        {/* Preset hint */}
        {activePreset?.hint && (
          <div className="flex items-start gap-2 pl-44 text-xs text-fg-2">
            <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
            <span>{t(activePreset.hint)}</span>
          </div>
        )}

        {/* Remote Root */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.remoteRoot")}
          </label>
          <Input
            value={form.remoteRoot}
            onChange={(e) => updateField("remoteRoot", e.target.value)}
            placeholder="agent-party-sync"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Profile */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.webdavSync.profile")}
          </label>
          <Input
            value={form.profile}
            onChange={(e) => updateField("profile", e.target.value)}
            placeholder="default"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        <div className="flex items-center gap-4">
          <div className="flex w-40 shrink-0 items-center gap-1">
            <label className="text-xs font-medium text-fg-1">
              {t("settings.webdavSync.autoSync")}
            </label>
            <HelpTip title={t("settings.webdavSync.autoSync")}>
              {t("settings.webdavSync.autoSyncHint")}
            </HelpTip>
          </div>
          <Switch
            checked={form.autoSync}
            onCheckedChange={handleAutoSyncChange}
            aria-label={t("settings.webdavSync.autoSync")}
            disabled={isLoading}
          />
        </div>
      </div>

      {/* Last sync time */}
      {lastSyncDisplay && (
        <p className="text-xs text-fg-2">
          {t("settings.webdavSync.lastSync", { time: lastSyncDisplay })}
        </p>
      )}
      {showAutoSyncError && (
        <div className="rounded-lg border border-transparent bg-danger-soft px-3 py-2 text-xs text-danger-text">
          <p className="font-medium">
            {t("settings.webdavSync.autoSyncLastErrorTitle")}
          </p>
          <p className="mt-1 break-all whitespace-pre-wrap">{lastError}</p>
          <p className="mt-1 text-[11px] text-danger-text">
            {t("settings.webdavSync.autoSyncLastErrorHint")}
          </p>
        </div>
      )}

      {/* Config buttons + save status */}
      <div className="flex flex-wrap items-center gap-3 pt-2">
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleTest}
          actionState={actionState}
          targetState="testing"
          icon={Link2}
          activeLabel={t("settings.webdavSync.testing")}
          idleLabel={t("settings.webdavSync.test")}
        />
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleSave}
          actionState={actionState}
          targetState="saving"
          icon={Save}
          activeLabel={t("settings.webdavSync.saving")}
          idleLabel={t("settings.webdavSync.save")}
        />
        {hasSavedConfig && (
          <ActionButton
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setShowClearConfirm(true)}
            actionState={actionState}
            targetState="clearing"
            icon={Trash2}
            activeLabel={t("settings.webdavSync.clearing")}
            idleLabel={t("settings.webdavSync.clear")}
          />
        )}

        {/* Save status indicator */}
        {dirty && (
          <span className="inline-flex items-center gap-1.5 text-xs text-warning-text animate-in fade-in duration-200">
            <span className="h-1.5 w-1.5 rounded-full bg-warning" />
            {t("settings.webdavSync.unsaved")}
          </span>
        )}
        {!dirty && justSaved && (
          <span className="inline-flex items-center gap-1.5 text-xs text-success-text animate-in fade-in duration-200">
            <Check className="h-3 w-3" />
            {t("settings.webdavSync.saved")}
          </span>
        )}
      </div>

      {/* Sync buttons */}
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
        <ActionButton
          type="button"
          size="sm"
          onClick={handleUploadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="uploading"
          alsoActiveFor={["fetching_remote"]}
          icon={UploadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t("settings.webdavSync.fetchingRemote")
              : t("settings.webdavSync.uploading")
          }
          idleLabel={t("settings.webdavSync.upload")}
        />
        <ActionButton
          type="button"
          variant="secondary"
          size="sm"
          onClick={handleDownloadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="downloading"
          alsoActiveFor={["fetching_remote"]}
          icon={DownloadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t("settings.webdavSync.fetchingRemote")
              : t("settings.webdavSync.downloading")
          }
          idleLabel={t("settings.webdavSync.download")}
        />
      </div>
      {!hasSavedConfig && (
        <p className="text-xs text-fg-2">
          {t("settings.webdavSync.saveBeforeSync")}
        </p>
      )}
    </div>
  );
}
