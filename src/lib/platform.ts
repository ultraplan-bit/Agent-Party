// 轻量平台检测，避免在 SSR 或无 navigator 的环境报错
export const isMac = (): boolean => {
  try {
    const ua = navigator.userAgent || "";
    const plat = (navigator.platform || "").toLowerCase();
    return /mac/i.test(ua) || plat.includes("mac");
  } catch {
    return false;
  }
};

export const isWindows = (): boolean => {
  try {
    const ua = navigator.userAgent || "";
    return /windows|win32|win64/i.test(ua);
  } catch {
    return false;
  }
};

export const isLinux = (): boolean => {
  try {
    const ua = navigator.userAgent || "";
    // WebKitGTK/Chromium 在 Linux/Wayland/X11 下 UA 通常包含 Linux 或 X11
    return (
      /linux|x11/i.test(ua) && !/android/i.test(ua) && !isMac() && !isWindows()
    );
  } catch {
    return false;
  }
};

/**
 * 平台主修饰键判定：macOS 只认 Command（避免劫持 Cocoa 原生 Ctrl+K/Ctrl+F/Ctrl+A 光标键），
 * Windows / Linux 只认 Ctrl（避免透传的 Super/Meta 键误触）。
 */
export const isPrimaryMod = (event: {
  metaKey: boolean;
  ctrlKey: boolean;
}): boolean =>
  isMac() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;

// Linux 上禁用所有 drag region，规避 Wayland 下 gtk_window_begin_move_drag
// 相关的窗口事件异常（Tauri #13440）。Windows 保留 Tauri 的事件拖拽和
// 双击最大化，但不启用原生拖拽 CSS，避免 WebView2 更新拖拽区域时持续
// 消耗主线程 CPU 或挂起。macOS 保留原有拖动行为。
//
// 这些常量设计为通过 JSX 属性 spread 消费（`{...DRAG_REGION_ATTR}`），
// 禁用时完全不渲染属性，避免被拖拽脚本或 CSS 选择器识别为拖拽区域。
export const DRAG_REGION_ENABLED = !isLinux();

export const DRAG_REGION_ATTR: Record<string, unknown> = DRAG_REGION_ENABLED
  ? { "data-tauri-drag-region": true }
  : {};

// 与 index.css 中的 .is-mac 规则保持一致：原生拖拽 CSS 只用于 macOS。
export const DRAG_REGION_STYLE: Record<string, unknown> = isMac()
  ? { WebkitAppRegion: "drag" }
  : {};

/**
 * 将本地化示例路径占位符中的家目录风格适配为当前操作系统，避免在 macOS/Linux 上
 * 出现 `C:\Users\...` 或在 Windows/macOS 上出现 `/home/...`。
 */
export function adaptPathPlaceholder(
  placeholder: string,
  defaultFolder: string,
): string {
  const folder = defaultFolder.replace(/^[/\\]+/, "");
  const platformPath = isWindows()
    ? `C:\\Users\\<user>\\${folder.replace(/\//g, "\\")}`
    : isMac()
      ? `/Users/<user>/${folder}`
      : `/home/<user>/${folder}`;
  return placeholder.replace(
    /(?:[A-Za-z]:\\+Users\\+(?:<[^>]+>|[^,\s])+|\/(?:home|Users)\/(?:<[^>]+>|[^,\s])+)/,
    platformPath,
  );
}
