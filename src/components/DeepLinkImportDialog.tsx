import { useState, useEffect, useMemo, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  DeepLinkImportRequest,
  PendingDeepLink,
  deeplinkApi,
} from "@/lib/api/deeplink";
import { providersApi } from "@/lib/api";
import { parseDeepLinkConfigPreview } from "@/utils/deepLinkConfigPreview";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { toast } from "@/lib/toast";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { PromptConfirmation } from "./deeplink/PromptConfirmation";
import { McpConfirmation } from "./deeplink/McpConfirmation";
import { SkillConfirmation } from "./deeplink/SkillConfirmation";
import { ProviderConfirmation } from "./deeplink/ProviderConfirmation";
import { normalizeIconDataUri } from "@/utils/customIcon";
import { appHas } from "@/config/appSpecs";

/**
 * 下载链接里的 `iconUrl`，按上传图标的流程重新编码成 96×96 PNG。
 * 任何一步失败都返回 undefined，确认框退回链接里的内置图标或首字母，不提示用户。
 */
async function loadLinkIcon(url: string): Promise<string | undefined> {
  try {
    const dataUri = await deeplinkApi.fetchDeeplinkIcon(url);
    return dataUri ? await normalizeIconDataUri(dataUri) : undefined;
  } catch (error) {
    console.warn("Failed to load the deep link icon", error);
    return undefined;
  }
}

/**
 * 「导入后立即生效」开关的初始值：链接里的 `enabled` 只是建议，导入时以开关为准。
 *
 * 累加式应用（OpenCode、OpenClaw、Hermes、Pi）的开关决定写不写进应用配置，旧链接没写时
 * 一直是写进去的，初始值保持打开；切换式应用和提示词默认关闭。
 */
function initialActivation(request: DeepLinkImportRequest): boolean {
  // Antigravity 的卡没有「启用」，只导入（后端同样忽略 enabled）
  if (request.resource === "provider" && request.app === "agy") return false;
  if (
    request.resource === "provider" &&
    request.app &&
    appHas(request.app, "additive")
  ) {
    return request.enabled ?? true;
  }
  return request.enabled === true;
}

export function DeepLinkImportDialog() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [request, setRequest] = useState<DeepLinkImportRequest | null>(null);
  const [isImporting, setIsImporting] = useState(false);
  const [isOpen, setIsOpen] = useState(false);
  const [activateAfterImport, setActivateAfterImport] = useState(false);
  // 当前显示的请求：导入是异步的，期间可能来了新链接把确认框换掉，
  // 导入结束时只在确认框仍显示这条请求时才关闭，否则新链接的确认框会被一起关掉
  const shownRequestRef = useRef<DeepLinkImportRequest | null>(null);

  // 链接带 iconUrl 时，确认框一打开就下载图标并直接预览，不再单独询问；
  // 导入时等这次下载结束（最多几秒），拿到的图标随请求交给后端，后端保存时再完整校验
  const [linkIcon, setLinkIcon] = useState<string>();
  const linkIconTaskRef = useRef<Promise<string | undefined>>();
  useEffect(() => {
    setLinkIcon(undefined);
    const url = request?.resource === "provider" ? request.iconUrl : undefined;
    if (!url) {
      linkIconTaskRef.current = undefined;
      return;
    }
    let stale = false;
    linkIconTaskRef.current = loadLinkIcon(url).then((icon) => {
      if (!stale) setLinkIcon(icon);
      return icon;
    });
    return () => {
      stale = true;
    };
  }, [request]);

  // effect 只随挂载/卸载运行，不能依赖 t：启动时校正语言会换掉 t，effect 一重建，
  // 正在处理的链接就被丢下。翻译函数从 ref 读最新值。
  const tRef = useRef(t);
  useEffect(() => {
    tRef.current = t;
  }, [t]);
  // 已显示过的链接编号：同一条链接的重复通知只弹一次框
  const shownIdRef = useRef<number | null>(null);

  useEffect(() => {
    let disposed = false;
    // 串行处理：同一时间只有一次读取在进行，期间来的通知只记一笔，处理完再读一次。
    // 并发读取的话，迟到的旧结果会盖掉已经显示并清除的新链接，新链接就再也取不回来了
    let running = false;
    let rerun = false;

    // 返回是否真的显示了；被卸载打断时返回 false，链接留在后端等下次读取
    const showPending = async (pending: PendingDeepLink): Promise<boolean> => {
      if (pending.kind === "error") {
        if (disposed) return false;
        console.error("Deep link error:", pending);
        toast.error(tRef.current("deeplink.parseError"), {
          description: pending.error,
        });
        return true;
      }

      const incoming = pending.request;
      let next = incoming;
      // If config is present, merge it to get the complete configuration
      if (incoming.config) {
        try {
          next = await deeplinkApi.mergeDeeplinkConfig(incoming);
        } catch (error) {
          if (disposed) return false;
          console.error("Failed to merge config:", error);
          toast.error(tRef.current("deeplink.configMergeError"), {
            description: error instanceof Error ? error.message : String(error),
          });
          return true;
        }
      }
      if (disposed) return false;
      // 与请求一起初始化，避免弹窗先显示旧开关状态，再由 effect 更新。
      setActivateAfterImport(initialActivation(next));
      shownRequestRef.current = next;
      setRequest(next);
      setIsOpen(true);
      return true;
    };

    // 读取不清除，显示之后才按编号确认清除：读到后、显示前被打断，链接也不会丢
    const processOnce = async () => {
      try {
        const entry = await deeplinkApi.peekPendingDeeplink();
        if (!entry || disposed) return;
        if (entry.id === shownIdRef.current) {
          // 显示过但上次确认没送达
          await deeplinkApi.ackPendingDeeplink(entry.id);
          return;
        }
        if (!(await showPending(entry.link))) return;
        shownIdRef.current = entry.id;
        // 处理期间若来了新链接，后端编号已变，这次确认不会清掉它，下一轮读取会显示它
        await deeplinkApi.ackPendingDeeplink(entry.id);
      } catch (error) {
        console.error("Failed to process pending deep link:", error);
      }
    };

    const processPending = async () => {
      if (disposed) return;
      if (running) {
        rerun = true;
        return;
      }
      running = true;
      try {
        do {
          rerun = false;
          await processOnce();
        } while (rerun && !disposed);
      } finally {
        running = false;
      }
    };

    const unlisten = listen("deeplink-pending", () => {
      void processPending();
    });
    // 冷启动或窗口重建时，链接早于本组件挂载到达，挂载后主动读一次
    void unlisten.then(() => processPending());

    return () => {
      disposed = true;
      unlisten.then((fn) => fn());
    };
  }, []);

  // 托盘列出供应商和当前项，导入（以及打开开关时的切换）后要重建
  const refreshTrayMenu = async () => {
    try {
      await providersApi.updateTrayMenu();
    } catch (trayError) {
      console.error(
        "Failed to update tray menu after deep link import",
        trayError,
      );
    }
  };

  const handleImport = async () => {
    if (!request) return;

    setIsImporting(true);

    try {
      // 供应商和提示词的「立即生效」由用户在确认框里决定，覆盖链接里的值
      let payload: DeepLinkImportRequest =
        request.resource === "provider" || request.resource === "prompt"
          ? { ...request, enabled: activateAfterImport }
          : request;
      if (request.resource === "provider" && request.iconUrl) {
        const icon = await linkIconTaskRef.current;
        payload = {
          ...payload,
          icon: icon ?? request.icon,
          iconUrl: undefined,
        };
      }
      const result = await deeplinkApi.importFromDeeplink(payload);
      // Handle different result types
      if (result.type === "provider") {
        await queryClient.invalidateQueries({
          queryKey: ["providers", request.app],
        });
        await queryClient.invalidateQueries({ queryKey: ["profiles"] });
        if (request.app === "opencode") {
          await queryClient.invalidateQueries({
            queryKey: ["opencodeLiveProviderIds"],
          });
          await queryClient.invalidateQueries({
            queryKey: ["opencode", "runtime-models"],
          });
        }
        await refreshTrayMenu();
        toast.success(t("deeplink.importSuccess"), {
          description: t("deeplink.importSuccessDescription", {
            name: request.name,
          }),
          closeButton: true,
        });
      } else if (result.type === "prompt") {
        // Prompts don't use React Query, trigger a custom event for refresh
        window.dispatchEvent(
          new CustomEvent("prompt-imported", {
            detail: { app: request.app },
          }),
        );
        toast.success(t("deeplink.promptImportSuccess"), {
          description: t("deeplink.promptImportSuccessDescription", {
            name: request.name,
          }),
          closeButton: true,
        });
      } else if (result.type === "mcp") {
        // 强制刷新 MCP 相关缓存，确保管理页重新从数据库加载
        await queryClient.invalidateQueries({
          queryKey: ["mcp", "all"],
          refetchType: "all",
        });
        await queryClient.refetchQueries({
          queryKey: ["mcp", "all"],
          type: "all",
        });

        if (result.failed.length > 0) {
          toast.warning(t("deeplink.mcpPartialSuccess"), {
            description: t("deeplink.mcpPartialSuccessDescription", {
              success: result.importedCount,
              failed: result.failed.length,
            }),
          });
        } else {
          toast.success(t("deeplink.mcpImportSuccess"), {
            description: t("deeplink.mcpImportSuccessDescription", {
              count: result.importedCount,
            }),
            closeButton: true,
          });
        }
      } else if (result.type === "skill") {
        // Refresh Skills with aggressive strategy
        queryClient.invalidateQueries({
          queryKey: ["skills"],
          refetchType: "all",
        });
        await queryClient.refetchQueries({
          queryKey: ["skills"],
          type: "all",
        });
        toast.success(t("deeplink.skillImportSuccess"), {
          description: t("deeplink.skillImportSuccessDescription", {
            repo: request.repo,
          }),
          closeButton: true,
        });
      }

      // Close dialog after all refreshes complete, unless a newer link replaced it meanwhile
      if (shownRequestRef.current === request) setIsOpen(false);
    } catch (error) {
      console.error("Failed to import from deep link:", error);
      toast.error(t("deeplink.importError"), {
        description: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setIsImporting(false);
    }
  };

  const handleCancel = () => {
    setIsOpen(false);
  };

  const parsedConfig = useMemo(
    () => (request ? parseDeepLinkConfigPreview(request) : null),
    [request],
  );

  const getTitle = () => {
    if (!request) return t("deeplink.confirmImport");
    switch (request.resource) {
      case "prompt":
        return t("deeplink.importPrompt");
      case "mcp":
        return t("deeplink.importMcp");
      case "skill":
        return t("deeplink.importSkill");
      default:
        return t("deeplink.confirmImport");
    }
  };

  const getDescription = () => {
    if (!request) return t("deeplink.confirmImportDescription");
    switch (request.resource) {
      case "prompt":
        return t("deeplink.importPromptDescription");
      case "mcp":
        return t("deeplink.importMcpDescription");
      case "skill":
        return t("deeplink.importSkillDescription");
      default:
        return t("deeplink.confirmImportDescription");
    }
  };

  return (
    <Dialog open={isOpen && !!request} onOpenChange={setIsOpen}>
      <DialogContent className="sm:max-w-[500px]" zIndex="top">
        {request && (
          <>
            {/* 标题显式左对齐，避免默认居中样式影响 */}
            <DialogHeader className="text-left sm:text-left">
              <DialogTitle>{getTitle()}</DialogTitle>
              <DialogDescription>{getDescription()}</DialogDescription>
            </DialogHeader>

            {/* 主体内容整体右移，略大于标题内边距，让内容看起来不贴边 */}
            <div className="space-y-4 px-8 py-4 max-h-[60vh] overflow-y-auto [scrollbar-width:thin] [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:block [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-subtle">
              {request.resource === "prompt" && (
                <PromptConfirmation
                  request={request}
                  enableAfterImport={activateAfterImport}
                  onEnableAfterImportChange={setActivateAfterImport}
                />
              )}
              {request.resource === "mcp" && (
                <McpConfirmation request={request} />
              )}
              {request.resource === "skill" && (
                <SkillConfirmation request={request} />
              )}

              {/* Legacy Provider View */}
              {(request.resource === "provider" || !request.resource) && (
                <ProviderConfirmation
                  request={request}
                  linkIcon={linkIcon}
                  parsedConfig={parsedConfig}
                  activateAfterImport={activateAfterImport}
                  onActivateAfterImportChange={setActivateAfterImport}
                />
              )}
            </div>

            <DialogFooter>
              <Button
                variant="outline"
                onClick={handleCancel}
                disabled={isImporting}
              >
                {t("common.cancel")}
              </Button>
              <Button onClick={handleImport} disabled={isImporting}>
                {isImporting ? t("deeplink.importing") : t("deeplink.import")}
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}
