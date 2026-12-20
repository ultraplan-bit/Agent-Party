/**
 * 全站页面画布宽度与表面质感规范（macOS 居中工作区体系）：
 * - WORKSPACE (1120px): 所有常规工作区页（Agent 页全套含方案条/页签/供应商/MCP/Skills/提示词/插件/设置、
 *   全局 MCP/Skills/提示词、授权中心、CPA 插件、Agent 管理、路由与网关全 4 Tab）
 * - SETTINGS (780px): 独立单栏系统设置页（常规 / 外观 / 同步与数据 / 关于）
 * - WIDE (1440px): 宽图表与多列数据表（用量统计）
 *
 * 约定：所有带 px-6 的居中容器内部净宽统一为 max-w - 48px（标准工作区 1072px）；
 * 全屏滚动区保持外层 w-full（保证滚动条贴紧窗口右边沿），居中容器放在滚动区内部。
 */
export const PAGE_MAX_WIDTH = {
  workspace: "max-w-[1120px]",
  settings: "max-w-[780px]",
  wide: "max-w-[1440px]",
} as const;

/** 标准工作区居中容器（含水平内边距 px-6，净宽 1072px） */
export const WORKSPACE_CONTAINER_CLASS = "mx-auto w-full max-w-[1120px] px-6";

/** 标准工作区居中壳层（不含水平内边距，供内部自带 px-6 的多行面板复用，净宽同为 1072px） */
export const WORKSPACE_FRAME_CLASS = "mx-auto w-full max-w-[1120px]";

/** 独立单栏设置居中容器（含水平内边距 px-6） */
export const SETTINGS_CONTAINER_CLASS = "mx-auto w-full max-w-[780px] px-6";

/** 宽数据看板居中容器（含水平内边距 px-6） */
export const WIDE_CONTAINER_CLASS = "mx-auto w-full max-w-[1440px] px-6";

/** 统一的 macOS Grouped Surface 卡片表面样式（与 SettingsCard / AppsPage 一致） */
export const SURFACE_CARD_CLASS =
  "rounded-panel border border-black/[0.07] bg-surface shadow-v7-card dark:border-white/[0.08]";
