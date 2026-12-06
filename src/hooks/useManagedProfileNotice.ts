import { useQuery } from "@tanstack/react-query";
import type { AppId } from "@/lib/api/types";
import {
  profilesApi,
  SCOPE_RESPONSE_KEY,
  type ProfileScope,
} from "@/lib/api/profiles";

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
 * manages its resource selections. Claude Desktop has no managed resources.
 */
export function useManagedProfileNotice(
  app: AppId | undefined,
): ManagedProfileInfo | null {
  const scope = app && isProfileScope(app) ? app : null;
  const { data } = useQuery({
    networkMode: "always",
    queryKey: ["profiles"],
    queryFn: () => profilesApi.list(),
    enabled: scope !== null,
    staleTime: 30_000,
    retry: false,
  });

  if (!scope || scope === "claude-desktop" || !data) return null;
  const currentUse = data.current[SCOPE_RESPONSE_KEY[scope]];
  if (!currentUse) return null;

  const profile = data.profiles.find((item) => item.id === currentUse.id);
  if (!profile) return null;

  return {
    profileId: profile.id,
    profileName: profile.name,
    stale: currentUse.stale,
  };
}
