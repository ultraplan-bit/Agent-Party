import { useEffect, useRef, useState } from "react";

interface DropHandler {
  onEnter?: () => void;
  onLeave?: () => void;
  onDrop: (paths: string[]) => void;
}

/**
 * 窗口级原生文件拖放栈：同一时刻只让最顶层注册的页面/面板接管拖放，
 * 优先监听 Tauri 2 `getCurrentWebview().onDragDropEvent`，在非 Tauri（浏览器/测试）环境降级为 HTML5 drag/drop。
 */
const handlerStack: DropHandler[] = [];
let tauriUnlisten: (() => void) | null = null;
let domCleanup: (() => void) | null = null;
let attachPromise: Promise<void> | null = null;

function activeHandler(): DropHandler | undefined {
  return handlerStack[handlerStack.length - 1];
}

function isTauriEnv(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

function attachDomFallback() {
  if (domCleanup || typeof window === "undefined") return;
  let depth = 0;

  const hasFiles = (event: DragEvent) =>
    Array.from(event.dataTransfer?.types ?? []).includes("Files");

  const onDragEnter = (event: DragEvent) => {
    if (!hasFiles(event) || handlerStack.length === 0) return;
    event.preventDefault();
    depth += 1;
    if (depth === 1) activeHandler()?.onEnter?.();
  };
  const onDragOver = (event: DragEvent) => {
    if (!hasFiles(event) || handlerStack.length === 0) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  };
  const onDragLeave = (event: DragEvent) => {
    if (depth <= 0) return;
    event.preventDefault();
    depth -= 1;
    if (depth === 0) activeHandler()?.onLeave?.();
  };
  const onDrop = (event: DragEvent) => {
    if (handlerStack.length === 0) return;
    if (!hasFiles(event)) return;
    event.preventDefault();
    depth = 0;
    const handler = activeHandler();
    handler?.onLeave?.();
    const files = Array.from(event.dataTransfer?.files ?? []);
    const paths = files
      .map((file) => (file as File & { path?: string }).path || file.name)
      .filter(Boolean);
    if (paths.length > 0) {
      handler?.onDrop(paths);
    }
  };

  window.addEventListener("dragenter", onDragEnter);
  window.addEventListener("dragover", onDragOver);
  window.addEventListener("dragleave", onDragLeave);
  window.addEventListener("drop", onDrop);
  domCleanup = () => {
    window.removeEventListener("dragenter", onDragEnter);
    window.removeEventListener("dragover", onDragOver);
    window.removeEventListener("dragleave", onDragLeave);
    window.removeEventListener("drop", onDrop);
    domCleanup = null;
  };
}

function ensureGlobalListener() {
  if (isTauriEnv()) {
    if (tauriUnlisten || attachPromise) return;
    attachPromise = import("@tauri-apps/api/webview")
      .then(async ({ getCurrentWebview }) => {
        const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
          const handler = activeHandler();
          if (!handler) return;
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            handler.onEnter?.();
          } else if (payload.type === "leave") {
            handler.onLeave?.();
          } else if (payload.type === "drop") {
            handler.onLeave?.();
            if (payload.paths.length > 0) {
              handler.onDrop(payload.paths);
            }
          }
        });
        if (handlerStack.length === 0) {
          unlisten();
        } else {
          tauriUnlisten = unlisten;
        }
      })
      .catch(() => {
        attachDomFallback();
      })
      .finally(() => {
        attachPromise = null;
      });
  } else {
    attachDomFallback();
  }
}

function teardownIfIdle() {
  if (handlerStack.length > 0) return;
  tauriUnlisten?.();
  tauriUnlisten = null;
  domCleanup?.();
  domCleanup = null;
}

export function useFileDrop({
  enabled = true,
  onDrop,
}: {
  enabled?: boolean;
  onDrop: (paths: string[]) => void;
}) {
  const [isDragging, setIsDragging] = useState(false);
  const onDropRef = useRef(onDrop);
  onDropRef.current = onDrop;

  useEffect(() => {
    if (!enabled) {
      setIsDragging(false);
      return;
    }
    const handler: DropHandler = {
      onEnter: () => setIsDragging(true),
      onLeave: () => setIsDragging(false),
      onDrop: (paths) => {
        setIsDragging(false);
        onDropRef.current(paths);
      },
    };
    handlerStack.push(handler);
    ensureGlobalListener();

    return () => {
      const idx = handlerStack.indexOf(handler);
      if (idx >= 0) handlerStack.splice(idx, 1);
      setIsDragging(false);
      teardownIfIdle();
    };
  }, [enabled]);

  return { isDragging };
}
