import { useQuery } from "@tanstack/react-query";
import type { AppId } from "@/lib/api/types";
import {
  profilesApi,
  SCOPE_RESPONSE_KEY,
  type ProfileScope,
} from "@/lib/api/profiles";

export type ManagedResourceKind = "mcp" | "skills" | "prompts";

export interface ManagedProfileInfo {
  profileId: string;
  profileName: string;
  stale: boolean;
}

function isProfileScope(app: AppId): app is ProfileScope {
  return app === "claude" || app === "codex" || app === "claude-desktop";
}

/**
 * Checks whether the given Agent currently has a global Profile applied that
 * actively manages the requested resource kind (non-null slot in payload).
 */
export function useManagedProfileNotice(
  app: AppId | undefined,
  resource: ManagedResourceKind,
): ManagedProfileInfo | null {
  const scope = app && isProfileScope(app) ? app : null;
  const { data } = useQuery({
    queryKey: ["profiles"],
    queryFn: () => profilesApi.list(),
    enabled: scope !== null,
    staleTime: 30_000,
    retry: false,
  });

  if (!scope || !data) return null;
  const currentUse = data.current[SCOPE_RESPONSE_KEY[scope]];
  if (!currentUse) return null;

  const profile = data.profiles.find((item) => item.id === currentUse.id);
  if (!profile) return null;

  const slot = profile.payload[resource]?.[scope];
  if (slot === null || slot === undefined) return null;

  return {
    profileId: profile.id,
    profileName: profile.name,
    stale: currentUse.stale,
  };
}
