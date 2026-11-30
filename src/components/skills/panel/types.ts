import { type SkillBackupEntry } from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
export const BACKUP_DIR = "~/.agent-party/skill-backups";

export type SkillsView = "installed" | "discover";
export type StatusFilter = "all" | "updates" | "none" | `app:${AppId}`;

export interface WriteFailure {
  desired: boolean;
  error: string;
}
export const failKey = (id: string, app: AppId) => `${id}\u0000${app}`;

export type ConfirmState =
  | { kind: "uninstall"; ids: string[] }
  | { kind: "updateAll" }
  | { kind: "deleteBackup"; backup: SkillBackupEntry };

export interface UnifiedSkillsPanelProps {
  /** 从旧的 skillsDiscovery 视图进来时直接打开「发现」段 */
  initialView?: SkillsView;
  onInteractionBlockedChange?: (blocked: boolean) => void;
  onNavigationBlockedChange?: (blocked: boolean) => void;
}
