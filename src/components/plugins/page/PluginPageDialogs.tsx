import { Loader2 } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { DialogTitle, DialogDescription } from "@/components/ui/dialog";
import {
  FIELD_CLASS,
  LABEL_CLASS,
  V7ConfirmDialog,
  V7Dialog,
} from "@/components/mcp/formBits";
import { usePluginWrites } from "@/hooks/usePlugins";
import {
  PLUGIN_APP_FEATURES,
  type PluginApp,
  type PluginEntry,
  type PluginMarketplace,
} from "@/lib/api/plugins";
import type { TFunction } from "i18next";
import { pluginLabel } from "./pluginPageData";

export function PluginPageDialogs({
  t,
  app,
  appName,
  uninstallTarget,
  setUninstallTarget,
  uninstall,
  installTarget,
  setInstallTarget,
  install,
  removeMarketTarget,
  setRemoveMarketTarget,
  removeMarketplace,
  addOpen,
  setAddOpen,
  busy,
  source,
  setSource,
  addMarketplace,
}: {
  t: TFunction;
  app: PluginApp;
  appName: string;
  uninstallTarget: PluginEntry | null;
  setUninstallTarget: (entry: PluginEntry | null) => void;
  uninstall: (entry: PluginEntry) => Promise<boolean>;
  installTarget: PluginEntry | null;
  setInstallTarget: (entry: PluginEntry | null) => void;
  install: (entry: PluginEntry) => Promise<boolean>;
  removeMarketTarget: PluginMarketplace | null;
  setRemoveMarketTarget: (market: PluginMarketplace | null) => void;
  removeMarketplace: (market: PluginMarketplace) => Promise<boolean>;
  addOpen: boolean;
  setAddOpen: (open: boolean) => void;
  busy: ReturnType<typeof usePluginWrites>["busy"];
  source: string;
  setSource: (source: string) => void;
  addMarketplace: () => Promise<void>;
}) {
  return (
    <>
      <V7ConfirmDialog
        open={uninstallTarget !== null}
        title={t("pluginsPage.confirmUninstallTitle", {
          name: uninstallTarget ? pluginLabel(uninstallTarget) : "",
        })}
        body={t(
          app === "claude"
            ? "pluginsPage.confirmUninstallClaudeBody"
            : PLUGIN_APP_FEATURES[app].discover
              ? "pluginsPage.confirmUninstallBody"
              : "pluginsPage.confirmUninstallNoDiscoverBody",
          { app: appName },
        )}
        confirmLabel={t("pluginsPage.uninstall")}
        onCancel={() => setUninstallTarget(null)}
        onConfirm={() => {
          const target = uninstallTarget;
          setUninstallTarget(null);
          if (target) void uninstall(target);
        }}
      />

      <V7ConfirmDialog
        open={installTarget !== null}
        title={t("pluginsPage.confirmInstallTitle", {
          name: installTarget ? pluginLabel(installTarget) : "",
        })}
        body={t("pluginsPage.confirmInstallBody", { app: appName })}
        details={
          installTarget && (
            <code className="rounded-[8px] bg-subtle px-3 py-2 font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
              {installTarget.id}
            </code>
          )
        }
        confirmLabel={t("pluginsPage.install")}
        danger={false}
        onCancel={() => setInstallTarget(null)}
        onConfirm={() => {
          const target = installTarget;
          setInstallTarget(null);
          if (target) void install(target);
        }}
      />

      <V7ConfirmDialog
        open={removeMarketTarget !== null}
        title={t("pluginsPage.confirmRemoveMarketTitle", {
          name: removeMarketTarget?.name ?? "",
        })}
        body={t("pluginsPage.confirmRemoveMarketBody", { app: appName })}
        confirmLabel={t("pluginsPage.removeMarketplace")}
        onCancel={() => setRemoveMarketTarget(null)}
        onConfirm={() => {
          const target = removeMarketTarget;
          setRemoveMarketTarget(null);
          if (target) void removeMarketplace(target);
        }}
      />

      <V7Dialog
        open={addOpen}
        onOpenChange={(next) => {
          if (next) return;
          // 进行中也能关：克隆照常在后台跑完，成功失败都会弹提示；
          // 输入留着，失败后重新打开就能改了再试
          setAddOpen(false);
          if (!busy["market:+"]) setSource("");
        }}
      >
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            void addMarketplace();
          }}
        >
          <div className="flex flex-col gap-1.5">
            <DialogTitle className="text-section">
              {t("pluginsPage.addMarketplaceTitle", { app: appName })}
            </DialogTitle>
            <DialogDescription className="text-body text-fg-2">
              {t(
                app === "dsh"
                  ? "pluginsPage.addMarketplaceBodyDsh"
                  : "pluginsPage.addMarketplaceBody",
              )}
            </DialogDescription>
          </div>
          <label className="flex flex-col gap-1.5">
            <span className={LABEL_CLASS}>{t("pluginsPage.sourceLabel")}</span>
            <input
              autoFocus
              className={cn(FIELD_CLASS, "font-mono text-caption")}
              value={source}
              placeholder={
                app === "dsh" ? "https://.../index.json" : "owner/repo"
              }
              spellCheck={false}
              autoCapitalize="off"
              autoCorrect="off"
              disabled={Boolean(busy["market:+"])}
              onChange={(event) => setSource(event.target.value)}
            />
          </label>
          {busy["market:+"] && (
            <p role="status" className="text-caption text-fg-2">
              {t("pluginsPage.addMarketplaceWaiting")}
            </p>
          )}
          <div className="flex justify-end gap-2 pt-1">
            <Button
              type="button"
              variant="neutral"
              size="regular"
              onClick={() => {
                setAddOpen(false);
                if (!busy["market:+"]) setSource("");
              }}
            >
              {/* 进行中点它只是关窗口，不会中止添加，所以不叫「取消」 */}
              {busy["market:+"] ? t("common.close") : t("common.cancel")}
            </Button>
            <Button
              type="submit"
              variant="solid"
              size="regular"
              disabled={!source.trim() || Boolean(busy["market:+"])}
              aria-busy={Boolean(busy["market:+"])}
            >
              {busy["market:+"] && (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              )}
              {t("common.add")}
            </Button>
          </div>
        </form>
      </V7Dialog>
    </>
  );
}
