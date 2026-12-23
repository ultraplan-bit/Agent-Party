import { type SkillBackupEntry } from "@/hooks/useSkills";
import type { AppId } from "@/lib/api/types";
import type { AppIdWith } from "@/config/appSpecs";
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
  | { kind: "removeMissing"; ids: string[] }
  | { kind: "updateAll" }
  | { kind: "deleteBackup"; backup: SkillBackupEntry };

export interface UnifiedSkillsPanelProps {
  /** Single-Agent mode inside AgentPage's Skills tab. */
  agentApp?: AppIdWith<"skills">;
  /** Pure shared library mode inside GlobalPage (no cross-app toggle matrix). */
  libraryOnly?: boolean;
  /** Embedded inside unified ResourceHubPage (omits duplicate AppPageHeader). */
  inHub?: boolean;
  /** Jump to the Agent's Profiles tab from the managed-profile banner. */
  onOpenProfiles?: () => void;
  /** 从旧的 skillsDiscovery 视图进来时直接打开「发现」段 */
  initialView?: SkillsView;
  onInteractionBlockedChange?: (blocked: boolean) => void;
  onNavigationBlockedChange?: (blocked: boolean) => void;
}
