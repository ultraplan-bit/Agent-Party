import { lazy, Suspense } from "react";
import { useTranslation } from "react-i18next";
import { Copy } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ToolUpgradeConfirmDialog } from "@/components/settings/ToolUpgradeConfirmDialog";
import { ToolUninstallConfirmDialog } from "../ToolUninstallConfirmDialog";
import { ManualUninstallDialog } from "../ManualUninstallDialog";
import {
  ONE_CLICK_INSTALL_COMMANDS,
  toolDisplayName,
  useToolManagement,
  type ToolName,
} from "../useToolManagement";
import type { ProjectEnvironmentTarget } from "../ProjectEnvironmentPanel";
const ProjectEnvironmentPanel = lazy(() =>
  import("../ProjectEnvironmentPanel").then((module) => ({
    default: module.ProjectEnvironmentPanel,
  })),
);
export function AppsPageDialogs({
  tools,
  projectEnvironment,
  setProjectEnvironment,
  showCommands,
  setShowCommands,
  showUninstallCommands,
  setShowUninstallCommands,
  pendingUninstall,
  setPendingUninstall,
}: {
  tools: ReturnType<typeof useToolManagement>;
  projectEnvironment: ProjectEnvironmentTarget | null;
  setProjectEnvironment: (target: ProjectEnvironmentTarget | null) => void;
  showCommands: boolean;
  setShowCommands: (open: boolean) => void;
  showUninstallCommands: boolean;
  setShowUninstallCommands: (open: boolean) => void;
  pendingUninstall: ToolName | null;
  setPendingUninstall: (tool: ToolName | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      {projectEnvironment && (
        <Suspense fallback={<p role="status">{t("common.loading")}</p>}>
          <ProjectEnvironmentPanel
            key={projectEnvironment.tool}
            target={projectEnvironment}
            tools={tools}
            onClose={() => setProjectEnvironment(null)}
          />
        </Suspense>
      )}

      <Dialog open={showCommands} onOpenChange={setShowCommands}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>{t("settings.manualInstallCommands")}</DialogTitle>
          </DialogHeader>
          <div className="space-y-3 px-6">
            <p className="text-body text-fg-2">
              {t("settings.oneClickInstallHint")}
            </p>
            <pre className="max-h-[50vh] overflow-auto rounded-control border border-border bg-subtle px-3 py-2.5 font-mono text-caption">
              {ONE_CLICK_INSTALL_COMMANDS}
            </pre>
          </div>
          <DialogFooter>
            <Button
              variant="neutral"
              size="regular"
              onClick={() => setShowCommands(false)}
            >
              {t("common.close")}
            </Button>
            <Button
              variant="solid"
              size="regular"
              onClick={() => void tools.handleCopyInstallCommands()}
            >
              <Copy className="h-3.5 w-3.5" />
              {t("common.copy")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ManualUninstallDialog
        open={showUninstallCommands}
        onOpenChange={setShowUninstallCommands}
        toolVersionByName={tools.toolVersionByName}
      />

      {pendingUninstall && (
        <ToolUninstallConfirmDialog
          tool={pendingUninstall}
          wslShellByTool={tools.wslShellByTool}
          onConfirm={(uninstallPlan) => {
            void tools.handleRunToolAction([pendingUninstall], "uninstall", {
              uninstallPlan,
            });
            setPendingUninstall(null);
          }}
          onCancel={() => setPendingUninstall(null)}
          onManualUninstall={() => {
            setPendingUninstall(null);
            setShowUninstallCommands(true);
          }}
        />
      )}

      <ToolUpgradeConfirmDialog
        isOpen={tools.pendingUpgrade !== null}
        plans={tools.pendingUpgrade?.plans ?? []}
        displayName={toolDisplayName}
        onConfirm={tools.handleConfirmUpgrade}
        onCancel={tools.handleCancelUpgrade}
      />
    </>
  );
}
