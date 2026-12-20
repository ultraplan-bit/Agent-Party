import { createContext, useContext, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import {
  type DraggableAttributes,
  type DraggableSyntheticListeners,
} from "@dnd-kit/core";
import { useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { GripVertical } from "lucide-react";
import { type AppId } from "@/lib/api";
import { cn } from "@/lib/utils";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";

type DragHandle = {
  attributes: DraggableAttributes;
  listeners: DraggableSyntheticListeners;
  isDragging: boolean;
};

/** 可拖动的行把拖动把手交给里面的 `AppRow`（ToolRow 自己渲染 AppRow，不必逐层传参）。 */
const DragHandleContext = createContext<DragHandle | null>(null);
export function AppRow({
  app,
  name,
  meta,
  version,
  action,
  visibility,
  menu,
  footer,
}: {
  app: AppId;
  name: React.ReactNode;
  meta?: React.ReactNode;
  version?: React.ReactNode;
  action?: React.ReactNode;
  visibility: React.ReactNode;
  menu?: React.ReactNode;
  footer?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const dragHandle = useContext(DragHandleContext);
  const hasTrailingControls = Boolean(visibility || menu);

  return (
    <div
      data-tool-row={app}
      className="group relative px-4 py-3 transition-colors hover:bg-subtle/40"
    >
      {dragHandle && (
        // 放在行首的内边距里，不占列宽
        <button
          type="button"
          className={cn(
            "absolute start-0.5 top-3 flex h-10 w-3.5 cursor-grab items-center justify-center text-fg-3 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 active:cursor-grabbing",
            dragHandle.isDragging && "cursor-grabbing opacity-100",
          )}
          aria-label={t("appsPage.dragHandle", { name: APP_DISPLAY_NAME[app] })}
          {...dragHandle.attributes}
          {...dragHandle.listeners}
        >
          <GripVertical className="h-3.5 w-3.5" />
        </button>
      )}
      <div className="flex min-h-10 items-center gap-4">
        <div className="flex min-w-0 flex-1 items-center gap-3.5">
          <AppGlyph app={app} size={20} badgeClassName="bg-surface" />
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-1.5 text-strong text-fg-1">
              {name}
            </div>
            {meta && (
              <div className="mt-0.5 flex min-w-0 items-center gap-1.5 text-caption text-fg-2">
                {meta}
              </div>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-3">
          {version && <div className="text-end">{version}</div>}
          {action && (
            <div
              data-tool-actions
              className="flex items-center gap-2 [&>button]:shrink-0"
            >
              {action}
            </div>
          )}
          {hasTrailingControls && (
            <>
              <span
                aria-hidden="true"
                className="h-4 w-px shrink-0 bg-border/80"
              />
              <div className="flex items-center gap-1.5">
                <div className="flex w-9 justify-center">{visibility}</div>
                <div className="flex w-7 justify-end opacity-55 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
                  {menu}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
      {footer && <div className="ms-9 mt-2">{footer}</div>}
    </div>
  );
}

export function Pill({ children }: { children: React.ReactNode }) {
  return (
    <span className="inline-flex h-[18px] shrink-0 items-center rounded-full bg-subtle px-1.5 text-badge text-fg-2">
      {children}
    </span>
  );
}

export function SortableAppRow({
  id,
  children,
}: {
  id: AppId;
  children: React.ReactNode;
}) {
  const {
    setNodeRef,
    attributes,
    listeners,
    transform,
    transition,
    isDragging,
  } = useSortable({ id });
  const style: CSSProperties = {
    transform: CSS.Translate.toString(transform),
    transition,
    position: "relative",
    zIndex: isDragging ? 10 : undefined,
  };
  return (
    <div
      ref={setNodeRef}
      style={style}
      className={cn(isDragging && "bg-surface shadow-v7-md")}
    >
      <DragHandleContext.Provider value={{ attributes, listeners, isDragging }}>
        {children}
      </DragHandleContext.Provider>
    </div>
  );
}

export function SectionTitle({ title }: { title?: string }) {
  return (
    <h2 className="m-0 truncate text-caption font-semibold text-fg-2">
      {title}
    </h2>
  );
}
