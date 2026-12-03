import { lazy, Suspense, useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { ProviderWorkspace } from "@/hooks/useProviderWorkspace";
import { preloadOnIdle } from "@/lib/preloadOnIdle";
import { EditProviderHost } from "@/components/providers/EditProviderHost";
import { OpenTerminalDialog } from "@/components/providers/OpenTerminalDialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";

const loadAddProviderDialog = () =>
  import("@/components/providers/AddProviderDialog");
const AddProviderDialog = lazy(() =>
  loadAddProviderDialog().then((m) => ({
    default: m.AddProviderDialog,
  })),
);
const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));

export function ProviderOverlays({
  activeApp,
  workspace,
}: {
  activeApp: AppId;
  workspace: ProviderWorkspace;
}) {
  const { t } = useTranslation();
  const {
    isAddOpen,
    setIsAddOpen,
    hasOpenedAdd,
    addProvider,
    formModeView,
    initialPresetId,
    setInitialPresetId,
    editProviderStore,
    handleEditProvider,
    isCurrentAppTakeoverActive,
    currentProviderId,
    effectiveUsageProvider,
    usageProvider,
    setUsageProvider,
    saveUsageScript,
    terminalProvider,
    setTerminalProvider,
    confirmAction,
    confirmActionMessage,
    handleConfirmAction,
    setConfirmAction,
  } = workspace;
  useEffect(() => preloadOnIdle(loadAddProviderDialog), []);
  return (
    <>
      <Suspense fallback={null}>
        {(isAddOpen || hasOpenedAdd) && (
          <AddProviderDialog
            open={isAddOpen}
            onOpenChange={(nextOpen) => {
              setIsAddOpen(nextOpen);
              if (!nextOpen) setInitialPresetId(null);
            }}
            appId={activeApp}
            onSubmit={addProvider}
            modeView={formModeView}
            initialPresetId={initialPresetId}
          />
        )}

        <EditProviderHost
          store={editProviderStore}
          appId={activeApp}
          onSubmit={handleEditProvider}
          isProxyTakeover={isCurrentAppTakeoverActive}
          currentProviderId={currentProviderId}
        />

        {effectiveUsageProvider && (
          <UsageScriptModal
            key={effectiveUsageProvider.id}
            provider={effectiveUsageProvider}
            appId={activeApp}
            isOpen={Boolean(usageProvider)}
            onClose={() => setUsageProvider(null)}
            onSave={(script) => {
              if (usageProvider) {
                void saveUsageScript(usageProvider, script);
              }
            }}
          />
        )}
      </Suspense>

      <OpenTerminalDialog
        provider={terminalProvider}
        appId={activeApp}
        onClose={() => setTerminalProvider(null)}
      />

      <ConfirmDialog
        isOpen={Boolean(confirmAction)}
        title={
          confirmAction?.action === "remove"
            ? t("confirm.removeProvider")
            : t("confirm.deleteProvider")
        }
        message={confirmActionMessage}
        // 「移除」只是从应用配置里拿掉、Agent Party 里还留着，可以再加回去，不用红色
        variant={confirmAction?.action === "remove" ? "info" : "destructive"}
        onConfirm={() => void handleConfirmAction()}
        onCancel={() => setConfirmAction(null)}
      />
    </>
  );
}
