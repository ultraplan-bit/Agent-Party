import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api/types";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { useManagedProfileNotice } from "@/hooks/useManagedProfileNotice";

interface ManagedProfileNoticeProps {
  app: AppId;
  onOpenProfiles?: () => void;
  className?: string;
}

/**
 * Lightweight banner shown at the top of an Agent's MCP / Skills / Prompts tab
 * when the active global Profile manages its resource selections.
 */
export function ManagedProfileNotice({
  app,
  onOpenProfiles,
  className,
}: ManagedProfileNoticeProps) {
  const { t } = useTranslation();
  const managed = useManagedProfileNotice(app);

  if (!managed) return null;

  return (
    <div className={className}>
      <Notice
        tone="neutral"
        title={t("agentWorkspace.managedByProfileTitle", {
          profile: managed.profileName,
        })}
        actions={
          onOpenProfiles ? (
            <Button
              type="button"
              variant="neutral"
              size="compact"
              onClick={onOpenProfiles}
            >
              {t("agentWorkspace.viewProfile")}
            </Button>
          ) : undefined
        }
      >
        {t("agentWorkspace.managedByProfileBody", {
          profile: managed.profileName,
        })}
      </Notice>
    </div>
  );
}
