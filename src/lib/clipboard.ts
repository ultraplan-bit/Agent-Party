import { invoke } from "@tauri-apps/api/core";
import { isLinux } from "@/lib/platform";

async function copyViaNative(text: string): Promise<void> {
  await invoke("copy_text_to_clipboard", { text });
}

async function copyViaWeb(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}

// Linux 上先走 WebView 的剪贴板：arboard 写完即释放剪贴板所有权，
// 没有剪贴板管理器接手时（如 KDE Wayland）会“提示成功、剪贴板为空”，
// 而且后端不报错，前端也就不会回落。GTK 会一直持有 WebView 写入的内容（#9384）。
// macOS / Windows 仍先走后端，WebView 剪贴板在失去焦点等情况下会被拒绝。
export async function copyText(text: string): Promise<void> {
  const [first, second] = isLinux()
    ? [copyViaWeb, copyViaNative]
    : [copyViaNative, copyViaWeb];
  try {
    await first(text);
    return;
  } catch (firstError) {
    try {
      await second(text);
      return;
    } catch (secondError) {
      throw secondError instanceof Error
        ? secondError
        : firstError instanceof Error
          ? firstError
          : new Error(String(secondError || firstError));
    }
  }
}

async function readViaNative(): Promise<string | null> {
  const result = await invoke<string | null>("read_text_from_clipboard");
  return result ?? "";
}

async function readViaWeb(): Promise<string | null> {
  if (
    typeof navigator !== "undefined" &&
    navigator.clipboard &&
    typeof navigator.clipboard.readText === "function"
  ) {
    return await navigator.clipboard.readText();
  }
  throw new Error("navigator.clipboard.readText unavailable");
}

/**
 * 读取系统剪贴板文本：优先走 Tauri 原生剪贴板命令（绕过 WKWebView / WebKitGTK
 * 的异步读取权限限制），不可用时回退 Web Clipboard API；均失败则返回 null 由调用方温和提示手动粘贴。
 */
export async function readClipboardText(): Promise<string | null> {
  const [first, second] = isLinux()
    ? [readViaWeb, readViaNative]
    : [readViaNative, readViaWeb];
  try {
    return await first();
  } catch {
    try {
      return await second();
    } catch {
      return null;
    }
  }
}

/**
 * 将 RGBA 像素数据通过 Tauri 原生剪贴板写入（供 WebKitGTK / Wayland 下
 * `ClipboardItem` / `navigator.clipboard.write` 失败时兜底）。
 */
export async function copyImageRgbaToClipboard(
  width: number,
  height: number,
  rgbaBase64: string,
): Promise<void> {
  await invoke("copy_image_rgba_to_clipboard", {
    width,
    height,
    rgbaBase64,
  });
}
