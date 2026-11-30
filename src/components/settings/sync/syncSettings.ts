import type { SettingsFormState } from "@/hooks/useSettings";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";
interface WebDavPreset {
  id: string;
  label: string;
  baseUrl: string;
  hint: string;
  matchPattern?: string; // substring match on URL
}

export const WEBDAV_PRESETS: WebDavPreset[] = [
  {
    id: "jianguoyun",
    label: "settings.webdavSync.presets.jianguoyun",
    baseUrl: "https://dav.jianguoyun.com/dav/",
    hint: "settings.webdavSync.presets.jianguoyunHint",
    matchPattern: "jianguoyun.com",
  },
  {
    id: "nextcloud",
    label: "settings.webdavSync.presets.nextcloud",
    baseUrl: "https://your-server/remote.php/dav/files/USERNAME/",
    hint: "settings.webdavSync.presets.nextcloudHint",
    matchPattern: "remote.php/dav",
  },
  {
    id: "synology",
    label: "settings.webdavSync.presets.synology",
    baseUrl: "http://your-nas-ip:5005/",
    hint: "settings.webdavSync.presets.synologyHint",
    matchPattern: ":5005",
  },
  {
    id: "custom",
    label: "settings.webdavSync.presets.custom",
    baseUrl: "",
    hint: "",
  },
];

/** Match a URL to one of the preset providers, or "custom". */
export function detectPreset(url: string): string {
  if (!url) return "custom";
  for (const preset of WEBDAV_PRESETS) {
    if (preset.matchPattern && url.includes(preset.matchPattern)) {
      return preset.id;
    }
  }
  return "custom";
}

/** Match an S3 endpoint to one of the preset providers, or "custom". */
function detectS3Preset(endpoint?: string | null): string {
  const value = endpoint?.trim().toLowerCase() ?? "";
  // No endpoint means the AWS default endpoint is in use.
  if (!value) return "aws-s3";
  if (value.includes(".r2.cloudflarestorage.com")) return "s3-r2";
  if (value.includes(".aliyuncs.com")) return "s3-oss";
  if (value.includes(".myqcloud.com")) return "s3-cos";
  if (value.includes(".myhuaweicloud.com")) return "s3-obs";
  if (value.includes("amazonaws.com")) return "aws-s3";
  return "s3-custom";
}

// ─── S3 service presets ──────────────────────────────────────

interface S3Preset {
  id: string;
  label: string;
  hint: string;
  defaultEndpoint?: string;
  regionPlaceholder?: string;
}

export const S3_PRESETS: S3Preset[] = [
  {
    id: "aws-s3",
    label: "settings.s3Sync.presets.awsS3",
    hint: "settings.s3Sync.presets.awsS3Hint",
    regionPlaceholder: "us-east-1",
  },
  {
    id: "s3-minio",
    label: "settings.s3Sync.presets.minio",
    hint: "settings.s3Sync.presets.minioHint",
    regionPlaceholder: "us-east-1",
  },
  {
    id: "s3-r2",
    label: "settings.s3Sync.presets.r2",
    hint: "settings.s3Sync.presets.r2Hint",
    regionPlaceholder: "auto",
  },
  {
    id: "s3-oss",
    label: "settings.s3Sync.presets.oss",
    hint: "settings.s3Sync.presets.ossHint",
    regionPlaceholder: "cn-hangzhou",
  },
  {
    id: "s3-cos",
    label: "settings.s3Sync.presets.cos",
    hint: "settings.s3Sync.presets.cosHint",
    regionPlaceholder: "ap-guangzhou",
  },
  {
    id: "s3-obs",
    label: "settings.s3Sync.presets.obs",
    hint: "settings.s3Sync.presets.obsHint",
    regionPlaceholder: "cn-north-4",
  },
  {
    id: "s3-custom",
    label: "settings.s3Sync.presets.custom",
    hint: "settings.s3Sync.presets.customHint",
    regionPlaceholder: "us-east-1",
  },
];

/** Restore the saved preset, ignoring ids this build does not know. */
export function resolveS3Preset(config?: S3SyncSettings): string {
  const saved = config?.preset;
  return saved && S3_PRESETS.some((preset) => preset.id === saved)
    ? saved
    : detectS3Preset(config?.endpoint);
}

/** Format an RFC 3339 date string for display; falls back to raw string. */
export function formatDate(rfc3339: string): string {
  const d = new Date(rfc3339);
  return Number.isNaN(d.getTime()) ? rfc3339 : d.toLocaleString();
}

export function formatDbCompatVersion(version?: number | null): string | null {
  return typeof version === "number" ? `db-v${version}` : null;
}

export function buildPasswordPreservationKey(values: {
  baseUrl?: string | null;
  username?: string | null;
  remoteRoot?: string | null;
  profile?: string | null;
}) {
  return JSON.stringify({
    baseUrl: values.baseUrl ?? "",
    username: values.username ?? "",
    remoteRoot: values.remoteRoot ?? "agent-party-sync",
    profile: values.profile ?? "default",
  });
}

// ─── Types ──────────────────────────────────────────────────

export type ActionState =
  | "idle"
  | "testing"
  | "saving"
  | "uploading"
  | "downloading"
  | "fetching_remote"
  | "clearing";

export type SyncType = "webdav" | "s3";

export type DialogType = "upload" | "download" | "mutual_exclusion" | null;

export interface WebdavSyncSectionProps {
  config?: WebDavSyncSettings;
  s3Config?: S3SyncSettings;
  settings?: SettingsFormState;
  onAutoSave?: (updates: Partial<SettingsFormState>) => Promise<unknown>;
}
