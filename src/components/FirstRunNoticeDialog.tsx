import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import {
  CheckCircle2,
  ClipboardPaste,
  KeyRound,
  LayoutGrid,
  Plug,
  Sparkles,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { APP_IDS } from "@/config/appSpecs";
import { useAgentAvailability } from "@/hooks/useAgentAvailability";
import { useSettingsQuery } from "@/lib/query";
import { settingsApi, type AppId } from "@/lib/api";
import { isMac } from "@/lib/platform";
import { markSeen } from "@/lib/whatsNew";
import { cn } from "@/lib/utils";

interface FirstRunNoticeDialogProps {
  onOpenApps?: () => void;
  onOpenGatewayHub?: () => void;
  onOpenProviderLibrary?: () => void;
  onStartAddProvider?: () => void;
}

/**
 * 首次运行交互式 3 步引导：
 * 1. 自动展示已检测到的本机 AI 编程工具（支持一键前往安装管理）
 * 2. 提供 3 条新手一眼懂的上手路径（智能粘贴 / 官方账号登录 / 供应商库）
 * 3. 极简收尾（直连 vs 智能网关 + ⌘K 快捷键提示）
 */
export function FirstRunNoticeDialog({
  onOpenApps,
  onOpenGatewayHub,
  onOpenProviderLibrary,
  onStartAddProvider,
}: FirstRunNoticeDialogProps = {}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const { installedApps } = useAgentAvailability();
  const [step, setStep] = useState<0 | 1 | 2>(0);

  const isOpen = settings != null && settings.firstRunNoticeConfirmed !== true;

  const detectedApps: AppId[] = APP_IDS.filter(
    (app) => installedApps[app] === true,
  );

  const handleAcknowledge = async (afterAction?: () => void) => {
    if (!settings) return;
    try {
      const { webdavSync: _, ...rest } = settings;
      const version = await getVersion().catch(() => undefined);
      await settingsApi.save({
        ...rest,
        firstRunNoticeConfirmed: true,
        whatsNewSeenVersion: markSeen(settings.whatsNewSeenVersion, version),
      });
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      afterAction?.();
    } catch (error) {
      console.error("Failed to save firstRunNoticeConfirmed:", error);
    }
  };

  const shortcut = isMac() ? "⌘K" : "Ctrl+K";

  return (
    <Dialog
      open={isOpen}
      onOpenChange={(open) => {
        if (!open) void handleAcknowledge();
      }}
    >
      <DialogContent
        className="max-w-lg"
        zIndex="top"
        showCloseButton
        closeLabel={t("common.close")}
      >
        <DialogHeader>
          <div className="flex items-center justify-between gap-2 pe-7">
            <DialogTitle className="flex items-center gap-2">
              <Sparkles className="h-5 w-5 text-action-text" />
              {t("firstRunNotice.title")}
            </DialogTitle>
            <div className="flex items-center gap-1" aria-hidden="true">
              {[0, 1, 2].map((idx) => (
                <span
                  key={idx}
                  className={cn(
                    "h-1.5 rounded-full transition-all duration-150",
                    step === idx ? "w-5 bg-action" : "w-1.5 bg-border-strong",
                  )}
                />
              ))}
            </div>
          </div>
          <DialogDescription>
            {step === 0
              ? t("firstRunNotice.step1Subtitle")
              : step === 1
                ? t("firstRunNotice.step2Subtitle")
                : t("firstRunNotice.step3Subtitle")}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4 px-6 py-2">
          {step === 0 && (
            <div className="space-y-3">
              {detectedApps.length > 0 ? (
                <>
                  <div className="text-caption font-medium text-fg-2">
                    {t("firstRunNotice.detectedCount", {
                      count: detectedApps.length,
                    })}
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    {detectedApps.slice(0, 6).map((app) => (
                      <div
                        key={app}
                        className="flex items-center gap-2.5 rounded-panel border border-border bg-subtle/40 px-3 py-2"
                      >
                        <AppGlyph app={app} size={18} badgeClassName="bg-app" />
                        <span className="min-w-0 flex-1 truncate text-body font-medium text-fg-1">
                          {APP_DISPLAY_NAME[app]}
                        </span>
                        <CheckCircle2
                          className="h-3.5 w-3.5 shrink-0 text-success-text"
                          aria-hidden="true"
                        />
                      </div>
                    ))}
                  </div>
                </>
              ) : (
                <div className="rounded-panel border border-dashed border-border bg-subtle/40 p-4 text-center">
                  <p className="m-0 text-body text-fg-2">
                    {t("firstRunNotice.noAppsDetected")}
                  </p>
                  {onOpenApps && (
                    <Button
                      type="button"
                      variant="neutral"
                      size="compact"
                      className="mt-3"
                      onClick={() => void handleAcknowledge(onOpenApps)}
                    >
                      <LayoutGrid className="h-3.5 w-3.5" />
                      {t("firstRunNotice.goManageApps")}
                    </Button>
                  )}
                </div>
              )}
              <p className="m-0 text-caption leading-relaxed text-fg-2">
                {t("firstRunNotice.bodyDefault")}
              </p>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-2">
              <button
                type="button"
                onClick={() => void handleAcknowledge(onStartAddProvider)}
                className="flex w-full items-start gap-3 rounded-panel border border-border bg-surface p-3.5 text-start transition-colors hover:border-action-border hover:bg-action-soft/35"
              >
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control bg-action-soft text-action-text">
                  <ClipboardPaste className="h-4 w-4" aria-hidden="true" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-body font-semibold text-fg-1">
                    {t("firstRunNotice.pathPasteTitle")}
                  </span>
                  <span className="mt-0.5 block text-caption text-fg-2">
                    {t("firstRunNotice.pathPasteDesc")}
                  </span>
                </span>
              </button>

              <button
                type="button"
                onClick={() => void handleAcknowledge(onOpenGatewayHub)}
                className="flex w-full items-start gap-3 rounded-panel border border-border bg-surface p-3.5 text-start transition-colors hover:border-action-border hover:bg-action-soft/35"
              >
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control bg-route-soft text-route-text">
                  <KeyRound className="h-4 w-4" aria-hidden="true" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-body font-semibold text-fg-1">
                    {t("firstRunNotice.pathOAuthTitle")}
                  </span>
                  <span className="mt-0.5 block text-caption text-fg-2">
                    {t("firstRunNotice.pathOAuthDesc")}
                  </span>
                </span>
              </button>

              <button
                type="button"
                onClick={() => void handleAcknowledge(onOpenProviderLibrary)}
                className="flex w-full items-start gap-3 rounded-panel border border-border bg-surface p-3.5 text-start transition-colors hover:border-action-border hover:bg-action-soft/35"
              >
                <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-control bg-subtle text-fg-1">
                  <Plug className="h-4 w-4" aria-hidden="true" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-body font-semibold text-fg-1">
                    {t("firstRunNotice.pathLibraryTitle")}
                  </span>
                  <span className="mt-0.5 block text-caption text-fg-2">
                    {t("firstRunNotice.pathLibraryDesc")}
                  </span>
                </span>
              </button>
            </div>
          )}

          {step === 2 && (
            <div className="space-y-3">
              <div className="rounded-panel border border-border bg-subtle/40 p-3.5 space-y-2">
                <p className="m-0 text-body leading-relaxed text-fg-1">
                  {t("firstRunNotice.bodyOfficial")}
                </p>
                <p className="m-0 text-caption leading-relaxed text-fg-2">
                  {t("firstRunNotice.shortcutTip", { shortcut })}
                </p>
              </div>
            </div>
          )}
        </div>

        <DialogFooter className="justify-between">
          <div>
            {step > 0 ? (
              <Button
                type="button"
                variant="quiet"
                size="regular"
                onClick={() =>
                  setStep((s) => (s > 0 ? ((s - 1) as 0 | 1 | 2) : 0))
                }
              >
                {t("common.back")}
              </Button>
            ) : (
              <Button
                type="button"
                variant="quiet"
                size="regular"
                onClick={() => void handleAcknowledge()}
              >
                {t("firstRunNotice.skip")}
              </Button>
            )}
          </div>
          <div className="flex items-center gap-2">
            {step < 2 ? (
              <Button
                type="button"
                variant="solid"
                size="regular"
                onClick={() => setStep((s) => (s + 1) as 0 | 1 | 2)}
              >
                {t("firstRunNotice.next")}
              </Button>
            ) : (
              <Button
                type="button"
                variant="solid"
                size="regular"
                onClick={() => void handleAcknowledge()}
              >
                {t("firstRunNotice.confirm")}
              </Button>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
