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
import { S3_PRESETS } from "./syncSettings";
import type { S3Sync } from "./useS3Sync";
import { ActionButton } from "./SyncActionButton";
import { S3RegionPicker, suggestedEndpoint } from "./S3RegionPicker";
export function S3SyncFields({
  s3,
}: {
  s3: Pick<
    S3Sync,
    | "s3Preset"
    | "s3Region"
    | "setS3Region"
    | "s3Bucket"
    | "setS3Bucket"
    | "s3AccessKeyId"
    | "setS3AccessKeyId"
    | "s3SecretAccessKey"
    | "setS3SecretAccessKey"
    | "s3Endpoint"
    | "setS3Endpoint"
    | "s3RemoteRoot"
    | "setS3RemoteRoot"
    | "s3Profile"
    | "setS3Profile"
    | "s3AutoSync"
    | "setS3AutoSync"
    | "s3Enabled"
    | "setS3Enabled"
    | "setS3SecretTouched"
    | "s3Dirty"
    | "s3JustSaved"
    | "s3ActionState"
    | "activeS3Preset"
    | "setShowS3ClearConfirm"
    | "markS3Dirty"
    | "handleS3PresetChange"
    | "handleS3Test"
    | "handleS3Save"
    | "handleS3UploadClick"
    | "handleS3DownloadClick"
    | "isS3Loading"
    | "hasS3SavedConfig"
    | "s3LastSyncDisplay"
    | "s3LastError"
    | "s3ShowAutoSyncError"
  >;
}) {
  const { t } = useTranslation();
  const {
    s3Preset,
    s3Region,
    setS3Region,
    s3Bucket,
    setS3Bucket,
    s3AccessKeyId,
    setS3AccessKeyId,
    s3SecretAccessKey,
    setS3SecretAccessKey,
    s3Endpoint,
    setS3Endpoint,
    s3RemoteRoot,
    setS3RemoteRoot,
    s3Profile,
    setS3Profile,
    s3AutoSync,
    setS3AutoSync,
    s3Enabled,
    setS3Enabled,
    setS3SecretTouched,
    s3Dirty,
    s3JustSaved,
    s3ActionState,
    activeS3Preset,
    setShowS3ClearConfirm,
    markS3Dirty,
    handleS3PresetChange,
    handleS3Test,
    handleS3Save,
    handleS3UploadClick,
    handleS3DownloadClick,
    isS3Loading,
    hasS3SavedConfig,
    s3LastSyncDisplay,
    s3LastError,
    s3ShowAutoSyncError,
  } = s3;
  const endpoint = suggestedEndpoint(s3Preset, s3Region.trim());
  const chooseRegion = (region: string) => {
    setS3Region(region);
    markS3Dirty();
  };
  return (
    <div className="space-y-4 rounded-lg border border-border bg-subtle p-6">
      <div className="space-y-3">
        {/* S3 preset selector */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.presets.label")}
          </label>
          <Select
            value={s3Preset}
            onValueChange={handleS3PresetChange}
            disabled={isS3Loading}
          >
            <SelectTrigger className="text-xs flex-1">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {S3_PRESETS.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {t(preset.label)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {/* Preset hint */}
        {activeS3Preset?.hint && (
          <div className="flex items-start gap-2 pl-44 text-xs text-fg-2">
            <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
            <span>{t(activeS3Preset.hint)}</span>
          </div>
        )}

        {/* Region */}
        <div className="flex items-center gap-4">
          <label
            htmlFor="s3-region"
            className="w-40 text-xs font-medium text-fg-1 shrink-0"
          >
            {t("settings.s3Sync.region")}
          </label>
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
            <Input
              id="s3-region"
              value={s3Region}
              onChange={(e) => chooseRegion(e.target.value)}
              placeholder={activeS3Preset?.regionPlaceholder ?? "us-east-1"}
              className="text-xs flex-1 min-w-28"
              disabled={isS3Loading}
            />
            <S3RegionPicker
              preset={s3Preset}
              region={s3Region}
              disabled={isS3Loading}
              onSelect={chooseRegion}
            />
          </div>
        </div>

        {/* Bucket */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.bucket")}
          </label>
          <Input
            value={s3Bucket}
            onChange={(e) => {
              setS3Bucket(e.target.value);
              markS3Dirty();
            }}
            placeholder={t("settings.s3Sync.bucketPlaceholder")}
            className="text-xs flex-1"
            disabled={isS3Loading}
          />
        </div>

        {/* Access Key ID */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.accessKeyId")}
          </label>
          <Input
            value={s3AccessKeyId}
            onChange={(e) => {
              setS3AccessKeyId(e.target.value);
              markS3Dirty();
            }}
            placeholder={t("settings.s3Sync.accessKeyIdPlaceholder")}
            className="text-xs flex-1"
            disabled={isS3Loading}
          />
        </div>

        {/* Secret Access Key */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.secretAccessKey")}
          </label>
          <Input
            type="password"
            value={s3SecretAccessKey}
            onChange={(e) => {
              setS3SecretAccessKey(e.target.value);
              setS3SecretTouched(true);
              markS3Dirty();
            }}
            placeholder={t("settings.s3Sync.secretAccessKeyPlaceholder")}
            className="text-xs flex-1"
            autoComplete="off"
            disabled={isS3Loading}
          />
        </div>

        {/* Endpoint (optional) */}
        <div className="flex items-center gap-4">
          <div className="flex w-40 shrink-0 items-center gap-1">
            <label
              htmlFor="s3-endpoint"
              className="text-xs font-medium text-fg-1"
            >
              {t("settings.s3Sync.endpoint")}
            </label>
            <HelpTip title={t("settings.s3Sync.endpoint")}>
              {t("settings.s3Sync.endpointHint")}
            </HelpTip>
          </div>
          <Input
            id="s3-endpoint"
            value={s3Endpoint}
            onChange={(e) => {
              setS3Endpoint(e.target.value);
              markS3Dirty();
            }}
            placeholder={t("settings.s3Sync.endpointPlaceholder")}
            className="text-xs flex-1"
            disabled={isS3Loading}
          />
        </div>
        {endpoint && s3Endpoint.trim() !== endpoint && (
          <div className="flex flex-wrap items-center gap-2 ps-44 text-xs text-fg-2">
            <span className="break-all font-mono">{endpoint}</span>
            <button
              type="button"
              className="font-medium text-fg-1 underline underline-offset-4"
              disabled={isS3Loading}
              onClick={() => {
                setS3Endpoint(endpoint);
                markS3Dirty();
              }}
            >
              {t("settings.s3Sync.useEndpoint")}
            </button>
          </div>
        )}

        {/* Remote Root */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.remoteRoot")}
          </label>
          <Input
            value={s3RemoteRoot}
            onChange={(e) => {
              setS3RemoteRoot(e.target.value);
              markS3Dirty();
            }}
            placeholder="agent-party-sync"
            className="text-xs flex-1"
            disabled={isS3Loading}
          />
        </div>

        {/* Profile */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-fg-1 shrink-0">
            {t("settings.s3Sync.profile")}
          </label>
          <Input
            value={s3Profile}
            onChange={(e) => {
              setS3Profile(e.target.value);
              markS3Dirty();
            }}
            placeholder="default"
            className="text-xs flex-1"
            disabled={isS3Loading}
          />
        </div>

        {/* Auto Sync toggle */}
        <div className="flex items-center gap-4">
          <div className="flex w-40 shrink-0 items-center gap-1">
            <label className="text-xs font-medium text-fg-1">
              {t("settings.s3Sync.autoSync")}
            </label>
            <HelpTip title={t("settings.s3Sync.autoSync")}>
              {t("settings.s3Sync.autoSyncHint")}
            </HelpTip>
          </div>
          <Switch
            checked={s3AutoSync}
            onCheckedChange={(checked) => {
              setS3AutoSync(checked);
              markS3Dirty();
            }}
            aria-label={t("settings.s3Sync.autoSync")}
            disabled={isS3Loading}
          />
        </div>

        {/* Enabled toggle */}
        <div className="flex items-center gap-4">
          <div className="flex w-40 shrink-0 items-center gap-1">
            <label className="text-xs font-medium text-fg-1">
              {t("settings.s3Sync.enabled")}
            </label>
            <HelpTip title={t("settings.s3Sync.enabled")}>
              {t("settings.s3Sync.enabledHint")}
            </HelpTip>
          </div>
          <Switch
            checked={s3Enabled}
            onCheckedChange={(checked) => {
              setS3Enabled(checked);
              markS3Dirty();
            }}
            aria-label={t("settings.s3Sync.enabled")}
            disabled={isS3Loading}
          />
        </div>
      </div>

      {/* Last sync time */}
      {s3LastSyncDisplay && (
        <p className="text-xs text-fg-2">
          {t("settings.s3Sync.lastSync", { time: s3LastSyncDisplay })}
        </p>
      )}
      {s3ShowAutoSyncError && (
        <div className="rounded-lg border border-transparent bg-danger-soft px-3 py-2 text-xs text-danger-text">
          <p className="font-medium">
            {t("settings.s3Sync.autoSyncLastErrorTitle")}
          </p>
          <p className="mt-1 break-all whitespace-pre-wrap">{s3LastError}</p>
          <p className="mt-1 text-[11px] text-danger-text">
            {t("settings.s3Sync.autoSyncLastErrorHint")}
          </p>
        </div>
      )}

      {/* Config buttons + save status */}
      <div className="flex flex-wrap items-center gap-3 pt-2">
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleS3Test}
          actionState={s3ActionState}
          targetState="testing"
          icon={Link2}
          activeLabel={t("settings.s3Sync.testing")}
          idleLabel={t("settings.s3Sync.test")}
        />
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleS3Save}
          actionState={s3ActionState}
          targetState="saving"
          icon={Save}
          activeLabel={t("settings.s3Sync.saving")}
          idleLabel={t("settings.s3Sync.save")}
        />
        {hasS3SavedConfig && (
          <ActionButton
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setShowS3ClearConfirm(true)}
            actionState={s3ActionState}
            targetState="clearing"
            icon={Trash2}
            activeLabel={t("settings.s3Sync.clearing")}
            idleLabel={t("settings.s3Sync.clear")}
          />
        )}

        {/* Save status indicator */}
        {s3Dirty && (
          <span className="inline-flex items-center gap-1.5 text-xs text-warning-text animate-in fade-in duration-200">
            <span className="h-1.5 w-1.5 rounded-full bg-warning" />
            {t("settings.s3Sync.unsaved")}
          </span>
        )}
        {!s3Dirty && s3JustSaved && (
          <span className="inline-flex items-center gap-1.5 text-xs text-success-text animate-in fade-in duration-200">
            <Check className="h-3 w-3" />
            {t("settings.s3Sync.saved")}
          </span>
        )}
      </div>

      {/* Sync buttons */}
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
        <ActionButton
          type="button"
          size="sm"
          onClick={handleS3UploadClick}
          disabled={!hasS3SavedConfig}
          actionState={s3ActionState}
          targetState="uploading"
          alsoActiveFor={["fetching_remote"]}
          icon={UploadCloud}
          activeLabel={
            s3ActionState === "fetching_remote"
              ? t("settings.s3Sync.fetchingRemote")
              : t("settings.s3Sync.uploading")
          }
          idleLabel={t("settings.s3Sync.upload")}
        />
        <ActionButton
          type="button"
          variant="secondary"
          size="sm"
          onClick={handleS3DownloadClick}
          disabled={!hasS3SavedConfig}
          actionState={s3ActionState}
          targetState="downloading"
          alsoActiveFor={["fetching_remote"]}
          icon={DownloadCloud}
          activeLabel={
            s3ActionState === "fetching_remote"
              ? t("settings.s3Sync.fetchingRemote")
              : t("settings.s3Sync.downloading")
          }
          idleLabel={t("settings.s3Sync.download")}
        />
      </div>
      {!hasS3SavedConfig && (
        <p className="text-xs text-fg-2">
          {t("settings.s3Sync.saveBeforeSync")}
        </p>
      )}
    </div>
  );
}
