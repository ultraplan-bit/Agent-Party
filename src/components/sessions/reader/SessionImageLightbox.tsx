import { memo, useState } from "react";
import { Copy, Maximize2, Minimize2, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { HoverTip } from "@/components/ui/hover-tip";
import { copyImageRgbaToClipboard } from "@/lib/clipboard";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { useReaderT } from "./i18n";

const toolButton =
  "inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-control text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

export interface SessionImageLightboxProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 已加载好的 Blob URL */
  url: string;
  alt: string;
  mediaType?: string;
}

const bytesToBase64 = (bytes: Uint8Array): string => {
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += chunkSize) {
    parts.push(String.fromCharCode(...bytes.subarray(i, i + chunkSize)));
  }
  return btoa(parts.join(""));
};

const copyImageViaNative = async (url: string): Promise<void> => {
  const blob = await fetch(url).then((response) => response.blob());
  const bitmap = await createImageBitmap(blob);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("2d context unavailable");
    ctx.drawImage(bitmap, 0, 0);
    const imageData = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const rgbaBase64 = bytesToBase64(
      new Uint8Array(
        imageData.data.buffer,
        imageData.data.byteOffset,
        imageData.data.byteLength,
      ),
    );
    await copyImageRgbaToClipboard(canvas.width, canvas.height, rgbaBase64);
  } finally {
    bitmap.close?.();
  }
};

/**
 * 写剪贴板：浏览器普遍只收 image/png，其他格式先经 canvas 转一次。
 * 把异步转码封装进 Promise<Blob> 后同步传入 ClipboardItem，避免 Safari/WKWebView
 * 在 await 之后丢失用户点击手势上下文而抛出 NotAllowedError；若 Web Clipboard API
 * 不可用或被拒（如旧版 WebKitGTK / 受限 Wayland），回退到 Tauri 原生剪贴板命令。
 */
const copyImage = async (url: string) => {
  if (
    typeof ClipboardItem !== "undefined" &&
    typeof navigator !== "undefined" &&
    navigator.clipboard &&
    typeof navigator.clipboard.write === "function"
  ) {
    try {
      const pngPromise = (async (): Promise<Blob> => {
        const blob = await fetch(url).then((response) => response.blob());
        if (blob.type === "image/png") return blob;
        const bitmap = await createImageBitmap(blob);
        try {
          const canvas = document.createElement("canvas");
          canvas.width = bitmap.width;
          canvas.height = bitmap.height;
          canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
          return await new Promise<Blob>((resolve, reject) =>
            canvas.toBlob(
              (result) =>
                result ? resolve(result) : reject(new Error("toBlob")),
              "image/png",
            ),
          );
        } finally {
          bitmap.close?.();
        }
      })();

      await navigator.clipboard.write([
        new ClipboardItem({ "image/png": pngPromise }),
      ]);
      return;
    } catch {
      // 回退到原生剪贴板写入
    }
  }

  await copyImageViaNative(url);
};

/**
 * 图片灯箱：基于 Dialog（焦点陷阱、Esc 关闭），原图默认适应窗口，可切到 100% 原始大小并滚动查看。
 */
export const SessionImageLightbox = memo(function SessionImageLightbox({
  open,
  onOpenChange,
  url,
  alt,
  mediaType,
}: SessionImageLightboxProps) {
  const { t } = useTranslation();
  const rt = useReaderT();
  const [actualSize, setActualSize] = useState(false);

  const handleCopy = async () => {
    try {
      await copyImage(url);
      toast.success(rt("image.copied"));
    } catch {
      toast.error(t("common.error", { defaultValue: "复制失败" }));
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        zIndex="top"
        className="w-fit max-w-[min(92vw,1280px)] gap-0 overflow-hidden p-0"
        onInteractOutside={() => onOpenChange(false)}
      >
        <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border pe-1.5 ps-4">
          <DialogTitle className="min-w-0 flex-1 truncate text-body font-medium">
            {alt}
          </DialogTitle>
          <DialogDescription className="sr-only">
            {mediaType ?? ""}
          </DialogDescription>
          <HoverTip
            content={actualSize ? rt("image.fit") : rt("image.actualSize")}
          >
            <button
              type="button"
              aria-pressed={actualSize}
              aria-label={actualSize ? rt("image.fit") : rt("image.actualSize")}
              onClick={() => setActualSize((value) => !value)}
              className={toolButton}
            >
              {actualSize ? (
                <Minimize2 aria-hidden className="h-3.5 w-3.5" />
              ) : (
                <Maximize2 aria-hidden className="h-3.5 w-3.5" />
              )}
            </button>
          </HoverTip>
          <HoverTip content={rt("image.copy")}>
            <button
              type="button"
              aria-label={rt("image.copy")}
              onClick={() => void handleCopy()}
              className={toolButton}
            >
              <Copy aria-hidden className="h-3.5 w-3.5" />
            </button>
          </HoverTip>
          <DialogClose asChild>
            <button
              type="button"
              aria-label={rt("image.close")}
              className={toolButton}
            >
              <X aria-hidden className="h-4 w-4" />
            </button>
          </DialogClose>
        </div>
        <div
          className={cn(
            "flex max-h-[80vh] min-h-[160px] min-w-[240px] bg-subtle",
            actualSize
              ? "items-start justify-start overflow-auto"
              : "items-center justify-center overflow-hidden",
          )}
        >
          <img
            src={url}
            alt={alt}
            className={cn(
              "block",
              actualSize
                ? "max-w-none"
                : "max-h-[80vh] max-w-full object-contain",
            )}
          />
        </div>
      </DialogContent>
    </Dialog>
  );
});
