import { useEffect, useState } from "react";
import type { AppId } from "@/lib/api";
import type { EnvConflict } from "@/types/env";
import { checkAllEnvConflicts } from "@/lib/api/env";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";

export function AppEnvironmentBanner({
  activeApp,
  availableAppIds,
}: {
  activeApp: AppId;
  availableAppIds: AppId[];
}) {
  const [envConflictsByApp, setEnvConflicts] = useState<
    Record<string, EnvConflict[]>
  >({});
  const envConflicts = availableAppIds.flatMap(
    (app) => envConflictsByApp[app] ?? [],
  );
  const [showEnvBanner, setShowEnvBanner] = useState(false);
  useEffect(() => {
    let cancelled = false;
    const checkEnvOnStartup = async () => {
      try {
        const allConflicts = await checkAllEnvConflicts(availableAppIds);
        if (cancelled) return;
        setEnvConflicts(allConflicts);
        const flatConflicts = Object.values(allConflicts).flat();

        if (flatConflicts.length > 0) {
          const dismissed = sessionStorage.getItem("env_banner_dismissed");
          if (!dismissed) {
            setShowEnvBanner(true);
          }
        }
      } catch (error) {
        console.error(
          "[App] Failed to check environment conflicts on startup:",
          error,
        );
      }
    };

    checkEnvOnStartup();
    return () => {
      cancelled = true;
    };
  }, [activeApp, availableAppIds]);

  if (!showEnvBanner || envConflicts.length === 0) return null;
  return (
    <EnvWarningBanner
      conflicts={envConflicts}
      onDismiss={() => {
        setShowEnvBanner(false);
        sessionStorage.setItem("env_banner_dismissed", "true");
      }}
      onDeleted={async () => {
        try {
          const allConflicts = await checkAllEnvConflicts(availableAppIds);
          const flatConflicts = Object.values(allConflicts).flat();
          setEnvConflicts(allConflicts);
          if (flatConflicts.length === 0) {
            setShowEnvBanner(false);
          }
        } catch (error) {
          console.error(
            "[App] Failed to re-check conflicts after deletion:",
            error,
          );
        }
      }}
    />
  );
}
