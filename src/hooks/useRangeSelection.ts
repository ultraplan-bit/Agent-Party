import { useCallback, useEffect, useRef, type Dispatch, type SetStateAction } from "react";
import { isPrimaryMod } from "@/lib/platform";
import { isTextEditableTarget } from "@/utils/domUtils";

interface UseRangeSelectionOptions {
  /** 当前列表按展示顺序排列的 ID 列表 */
  orderedIds: readonly string[];
  /** 是否处于批量多选模式 */
  enabled: boolean;
  /** 写锁 / 弹窗打开时禁止快捷键 */
  disabled?: boolean;
  setSelected: Dispatch<SetStateAction<Set<string>>>;
  /** 按 Esc 时退出或清空选择 */
  onExitBatchMode?: () => void;
}

/**
 * 桌面级列表区间连选 Hook：
 * - 普通勾选记住锚点；按住 Shift 点击时把 [锚点..当前项] 区间统一设为同一勾选状态；
 * - 批量模式下支持 ⌘A / Ctrl+A 全选当前筛选结果、Esc 退出批量模式。
 */
export function useRangeSelection({
  orderedIds,
  enabled,
  disabled = false,
  setSelected,
  onExitBatchMode,
}: UseRangeSelectionOptions) {
  const anchorRef = useRef<string | null>(null);
  const shiftPressedRef = useRef(false);

  // 跟踪键盘 Shift 状态，便于 Radix Checkbox 这类不透传 MouseEvent 的 onCheckedChange 也能感知 Shift+Click
  useEffect(() => {
    if (!enabled) {
      anchorRef.current = null;
      shiftPressedRef.current = false;
      return;
    }
    const toggleSelectAll = () => {
      setSelected((current) => {
        const allSelected = orderedIds.every((id) => current.has(id));
        const next = new Set(current);
        for (const id of orderedIds) {
          if (allSelected) next.delete(id);
          else next.add(id);
        }
        return next;
      });
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Shift") shiftPressedRef.current = true;
      if (disabled || isTextEditableTarget(event.target)) return;
      if (
        isPrimaryMod(event) &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "a"
      ) {
        if (orderedIds.length === 0) return;
        event.preventDefault();
        toggleSelectAll();
        return;
      }
      if (event.key === "Escape" && !event.defaultPrevented && onExitBatchMode) {
        event.preventDefault();
        onExitBatchMode();
      }
    };
    const onAppSelectAll = (event: Event) => {
      if (disabled || orderedIds.length === 0) return;
      event.preventDefault();
      toggleSelectAll();
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === "Shift") shiftPressedRef.current = false;
    };
    const onBlur = () => {
      shiftPressedRef.current = false;
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("agent-party:select-all", onAppSelectAll);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("agent-party:select-all", onAppSelectAll);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [enabled, disabled, orderedIds, setSelected, onExitBatchMode]);

  const toggleItem = useCallback(
    (id: string, checked: boolean, shiftKey?: boolean) => {
      const useRange = Boolean(shiftKey ?? shiftPressedRef.current);
      const anchor = anchorRef.current;
      if (useRange && anchor && anchor !== id) {
        const startIdx = orderedIds.indexOf(anchor);
        const endIdx = orderedIds.indexOf(id);
        if (startIdx >= 0 && endIdx >= 0) {
          const [from, to] =
            startIdx <= endIdx ? [startIdx, endIdx] : [endIdx, startIdx];
          setSelected((current) => {
            const next = new Set(current);
            for (let i = from; i <= to; i += 1) {
              const targetId = orderedIds[i];
              if (checked) next.add(targetId);
              else next.delete(targetId);
            }
            return next;
          });
          anchorRef.current = id;
          return;
        }
      }
      anchorRef.current = id;
      setSelected((current) => {
        const next = new Set(current);
        if (checked) next.add(id);
        else next.delete(id);
        return next;
      });
    },
    [orderedIds, setSelected],
  );

  return { toggleItem };
}
