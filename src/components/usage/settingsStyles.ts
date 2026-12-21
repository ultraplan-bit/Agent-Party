import { SURFACE_CARD_CLASS } from "@/lib/layout";

/** 用量设置抽屉的分组标题：和用量页图表标题同一级（小字、次要色），卡片自己的标题才是主角 */
export const settingsGroupTitleClass =
  "m-0 text-caption font-semibold text-fg-2";

/** 分组里的每张卡（数据来源、显示、定价）：同一套 macOS Grouped Surface 卡片样式 */
export const settingsCardClass = `flex flex-col gap-3 px-4 py-3.5 ${SURFACE_CARD_CLASS}`;
