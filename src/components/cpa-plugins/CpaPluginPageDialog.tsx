import { useTranslation } from "react-i18next";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import type { CpaPluginEntry, CpaPluginMenu } from "@/lib/api/cpaManagement";
import { CpaPluginFrame } from "./CpaPluginFrame";

interface CpaPluginPageDialogProps {
  target: { plugin: CpaPluginEntry; menu: CpaPluginMenu } | null;
  onClose: () => void;
}

export function CpaPluginPageDialog({
  target,
  onClose,
}: CpaPluginPageDialogProps) {
  const { t } = useTranslation();

  const title =
    target?.menu.menu || target?.plugin.metadata?.name || target?.plugin.id || "";
  const subtitle = target?.menu.description || target?.plugin.metadata?.name;

  return (
    <FullScreenPanel
      isOpen={Boolean(target)}
      title={title}
      subtitle={subtitle && subtitle !== title ? subtitle : undefined}
      backLabel={t("common.back")}
      onClose={onClose}
      contentClassName="flex h-full flex-col space-y-0 p-4"
    >
      {target && (
        <CpaPluginFrame
          plugin={target.plugin}
          entryPath={target.menu.path}
          className="min-h-0 w-full flex-1 rounded-panel border border-border bg-surface"
        />
      )}
    </FullScreenPanel>
  );
}
