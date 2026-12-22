import { useCallback, useEffect, useRef } from "react";
import type { SyntheticEvent } from "react";

interface DirtyEditorEntry {
  onDiscard?: () => void;
  onSave?: () => Promise<boolean | void> | boolean | void;
}

/**
 * 整页编辑器的「未保存改动」登记。
 *
 * 编辑器只盖住内容区，侧栏、托盘、⌘, 仍能离开当前页，离开会卸载编辑器、丢掉草稿。
 * 编辑器把真正修改过表单的状态登记在这里；浏览、搜索、切换视图标签不触发脏状态。
 */
const dirtyEditors = new Map<object, DirtyEditorEntry>();

export const hasUnsavedChanges = () => dirtyEditors.size > 0;

export const hasSavableUnsavedChanges = () =>
  [...dirtyEditors.values()].some((entry) => typeof entry.onSave === "function");

/** 依次保存登记了 onSave 的草稿；全部成功时清空登记并返回 true。 */
export const saveUnsavedChanges = async (): Promise<boolean> => {
  const savers = [...dirtyEditors.values()]
    .map((entry) => entry.onSave)
    .filter((fn): fn is NonNullable<DirtyEditorEntry["onSave"]> =>
      Boolean(fn),
    );
  if (savers.length === 0) return false;
  for (const save of savers) {
    const ok = await save();
    if (ok === false) return false;
  }
  dirtyEditors.clear();
  return true;
};

/** 用户确认放弃后，先重置仍挂载的草稿，再清空登记。 */
export const discardUnsavedChanges = () => {
  const entries = [...dirtyEditors.values()];
  dirtyEditors.clear();
  entries.forEach((entry) => entry.onDiscard?.());
};

/** Register drafts whose state can change without a DOM input event. */
export function useUnsavedChanges(
  dirty: boolean,
  onDiscard?: () => void,
  onSave?: () => Promise<boolean | void> | boolean | void,
) {
  const token = useRef({}).current;
  const onDiscardRef = useRef(onDiscard);
  onDiscardRef.current = onDiscard;
  const onSaveRef = useRef(onSave);
  onSaveRef.current = onSave;
  useEffect(() => {
    if (dirty) {
      dirtyEditors.set(token, {
        onDiscard: () => onDiscardRef.current?.(),
        onSave: onSave ? () => onSaveRef.current?.() : undefined,
      });
    } else {
      dirtyEditors.delete(token);
    }
    return () => {
      dirtyEditors.delete(token);
    };
  }, [dirty, token, Boolean(onSave)]);
}

/**
 * 真正代表表单值变动的控件：勾选、开关、单选、下拉选项、显式标注的编辑控件。
 * 注意：故意不包含通用 `[aria-pressed]` 与 `[role="tab"]`，避免点筛选/预览/搜索/切标签误报未保存。
 */
const EDIT_CONTROL_SELECTOR = [
  '[role="checkbox"]',
  '[role="switch"]',
  '[role="radio"]',
  '[role="option"]',
  '[role="menuitemcheckbox"]',
  '[role="menuitemradio"]',
  "[data-unsaved-edit]",
].join(",");

function isIgnoredTarget(target: Element | null): boolean {
  if (!target) return true;
  if (target.closest?.("[data-unsaved-ignore]")) return true;
  if (target.closest?.('[role="tab"], [role="tablist"], [data-search-input]')) {
    return true;
  }
  if (
    target instanceof HTMLInputElement &&
    (target.type === "search" ||
      target.getAttribute("role") === "searchbox" ||
      target.getAttribute("aria-label")?.toLowerCase().includes("search"))
  ) {
    return true;
  }
  return false;
}

/**
 * 挂到编辑器内容区：文字输入、原生选择变化、以及点到真正修改数据的控件时登记为有未保存改动。
 * 搜索框、页签、预览/复制/测试等非编辑控件不触发，避免切换侧栏时误弹提醒。
 */
export function useUnsavedChangesTracker(enabled = true) {
  const token = useRef({}).current;
  useEffect(() => {
    if (!enabled) dirtyEditors.delete(token);
    return () => {
      dirtyEditors.delete(token);
    };
  }, [enabled, token]);

  const markDirty = useCallback(() => {
    if (enabled) dirtyEditors.set(token, {});
  }, [enabled, token]);

  const onInputOrChangeCapture = useCallback(
    (event: SyntheticEvent) => {
      const target = event.target as Element | null;
      if (!isIgnoredTarget(target)) {
        markDirty();
      }
    },
    [markDirty],
  );

  const onClickCapture = useCallback(
    (event: SyntheticEvent) => {
      const target = event.target as Element | null;
      if (
        !isIgnoredTarget(target) &&
        target?.closest?.(EDIT_CONTROL_SELECTOR)
      ) {
        markDirty();
      }
    },
    [markDirty],
  );

  return {
    onInputCapture: onInputOrChangeCapture,
    onChangeCapture: onInputOrChangeCapture,
    onClickCapture,
  };
}
