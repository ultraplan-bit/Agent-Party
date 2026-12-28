import { type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { closestCenter, DndContext, type Modifier } from "@dnd-kit/core";
import {
  SortableContext,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import { PositiveIntegerInput } from "../shared/PositiveIntegerInput";
import { Check, ChevronDown, GripVertical, Trash2 } from "lucide-react";
import {
  CONTEXT_WINDOW_PRESETS,
  GptContextWindowHint,
  ModelDropdown,
} from "../shared";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { cn } from "@/lib/utils";
import type { CodexCatalog } from "./useCodexCatalog";
import { ReasoningLevelsEditor } from "./ReasoningLevelsEditor";
// 模型列表只能上下拖。
const verticalOnly: Modifier[] = [({ transform }) => ({ ...transform, x: 0 })];

function contextWindowPresetValue(value: unknown): string {
  const current = Number(value);
  const matchingPreset = CONTEXT_WINDOW_PRESETS.find(
    (preset) =>
      preset.value === current || Boolean(preset.matches?.includes(current)),
  );
  return matchingPreset ? String(matchingPreset.value) : "";
}

function SortableCatalogRow({
  id,
  canDrag,
  children,
}: {
  id: string;
  canDrag: boolean;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const {
    setNodeRef,
    setActivatorNodeRef,
    attributes,
    listeners,
    transform,
    transition,
    isDragging,
  } = useSortable({ id, disabled: !canDrag });
  return (
    <div
      ref={setNodeRef}
      style={{
        transform: CSS.Translate.toString(transform),
        transition,
        position: "relative",
        zIndex: isDragging ? 10 : undefined,
      }}
      className={cn(
        "flex items-start gap-1",
        isDragging && "rounded-control bg-surface shadow-v7-md",
      )}
    >
      {/* 只有一行时没东西可换，手柄隐藏但留着位置，各列照旧和表头对齐 */}
      <button
        ref={setActivatorNodeRef}
        type="button"
        disabled={!canDrag}
        className="flex h-8 w-4 shrink-0 cursor-grab items-center justify-center text-fg-3 hover:text-fg-1 active:cursor-grabbing disabled:invisible"
        aria-label={t("provider.dragHandle", { defaultValue: "拖拽排序" })}
        {...attributes}
        {...listeners}
      >
        <GripVertical className="h-4 w-4" />
      </button>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

export function CodexCatalogRows({
  catalogRows,
  catalogDragSensors,
  handleCatalogDragEnd,
  handleSetDefaultModel,
  defaultRowId,
  handleUpdateCatalogRow,
  handleSelectFetchedCatalogModel,
  handleRemoveCatalogRow,
  fetchedModels,
}: {
  catalogRows: CodexCatalog["catalogRows"];
  catalogDragSensors: CodexCatalog["catalogDragSensors"];
  handleCatalogDragEnd: CodexCatalog["handleCatalogDragEnd"];
  handleSetDefaultModel: CodexCatalog["handleSetDefaultModel"];
  defaultRowId: CodexCatalog["defaultRowId"];
  handleUpdateCatalogRow: CodexCatalog["handleUpdateCatalogRow"];
  handleSelectFetchedCatalogModel: CodexCatalog["handleSelectFetchedCatalogModel"];
  handleRemoveCatalogRow: CodexCatalog["handleRemoveCatalogRow"];
  fetchedModels: FetchedModel[];
}) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2">
      {/* 列头：md+ 显示 */}
      <div className="hidden grid-cols-[minmax(0,1fr)_minmax(0,1fr)_112px_minmax(0,1fr)_116px] gap-2 pe-1 ps-6 text-xs font-medium text-fg-2 md:grid">
        <span>
          {t("codexConfig.catalogColumnDisplay", {
            defaultValue: "菜单显示名",
          })}
        </span>
        <span>
          {t("codexConfig.catalogColumnModel", {
            defaultValue: "实际请求模型",
          })}
        </span>
        <span>
          {t("codexConfig.catalogColumnContext", {
            defaultValue: "上下文窗口",
          })}
        </span>
        <span>
          {t("codexConfig.catalogColumnReasoning", {
            defaultValue: "思考等级",
          })}
        </span>
        <span />
      </div>

      <DndContext
        sensors={catalogDragSensors}
        modifiers={verticalOnly}
        collisionDetection={closestCenter}
        onDragEnd={handleCatalogDragEnd}
      >
        <SortableContext
          items={catalogRows.map((row) => row.rowId)}
          strategy={verticalListSortingStrategy}
        >
          <div className="space-y-2">
            {catalogRows.map((row, index) => (
              <SortableCatalogRow
                key={row.rowId}
                id={row.rowId}
                canDrag={catalogRows.length > 1}
              >
                <div className="grid grid-cols-1 gap-2 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_112px_minmax(0,1fr)_116px]">
                  <Input
                    value={row.displayName ?? ""}
                    onChange={(event) =>
                      handleUpdateCatalogRow(index, {
                        displayName: event.target.value,
                      })
                    }
                    placeholder={t(
                      "codexConfig.catalogDisplayNamePlaceholder",
                      {
                        defaultValue: "例如: DeepSeek V4 Flash",
                      },
                    )}
                    aria-label={t("codexConfig.catalogColumnDisplay", {
                      defaultValue: "菜单显示名",
                    })}
                  />
                  <div className="flex gap-1">
                    <Input
                      value={row.model}
                      onChange={(event) =>
                        handleUpdateCatalogRow(index, {
                          model: event.target.value,
                        })
                      }
                      placeholder={t("codexConfig.catalogModelPlaceholder", {
                        defaultValue: "例如: deepseek-v4-flash",
                      })}
                      aria-label={t("codexConfig.catalogColumnModel", {
                        defaultValue: "实际请求模型",
                      })}
                      className="min-w-0 flex-1"
                    />
                    {fetchedModels.length > 0 && (
                      <ModelDropdown
                        models={fetchedModels}
                        onSelect={(id) =>
                          handleSelectFetchedCatalogModel(row.rowId, id)
                        }
                      />
                    )}
                  </div>
                  <div className="relative min-w-0">
                    <PositiveIntegerInput
                      type="number"
                      min={1}
                      inputMode="numeric"
                      value={row.contextWindow ?? ""}
                      onChange={(event) =>
                        handleUpdateCatalogRow(index, {
                          contextWindow: event.target.value,
                        })
                      }
                      placeholder={t("codexConfig.contextWindowPlaceholder", {
                        defaultValue: "例如: 128000",
                      })}
                      aria-label={t("codexConfig.catalogColumnContext", {
                        defaultValue: "上下文窗口",
                      })}
                      className="[&>input]:pe-8"
                    />
                    <DropdownMenu>
                      <DropdownMenuTrigger
                        type="button"
                        aria-label={t("codexConfig.contextWindowPreset", {
                          defaultValue: "上下文窗口预设",
                        })}
                        title={t("codexConfig.contextWindowPreset", {
                          defaultValue: "上下文窗口预设",
                        })}
                        className="absolute end-0 top-0 flex h-control w-7 items-center justify-center rounded-e-control text-fg-3 transition-colors hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <ChevronDown className="h-3.5 w-3.5" />
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end" sideOffset={4}>
                        <DropdownMenuLabel>
                          {t("codexConfig.contextWindowPreset", {
                            defaultValue: "上下文窗口预设",
                          })}
                        </DropdownMenuLabel>
                        <DropdownMenuRadioGroup
                          value={contextWindowPresetValue(row.contextWindow)}
                          onValueChange={(value) =>
                            handleUpdateCatalogRow(index, {
                              contextWindow: value,
                            })
                          }
                        >
                          {CONTEXT_WINDOW_PRESETS.map((preset) => (
                            <DropdownMenuRadioItem
                              key={preset.label}
                              value={String(preset.value)}
                              className="pl-8"
                            >
                              {preset.label} · {preset.value.toLocaleString()}
                            </DropdownMenuRadioItem>
                          ))}
                        </DropdownMenuRadioGroup>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                  <ReasoningLevelsEditor
                    levels={row.reasoningLevels}
                    defaultLevel={row.defaultReasoningLevel}
                    onLevelsChange={(levels) =>
                      handleUpdateCatalogRow(index, {
                        reasoningLevels: levels,
                      })
                    }
                    onDefaultLevelChange={(level) =>
                      handleUpdateCatalogRow(index, {
                        defaultReasoningLevel: level,
                      })
                    }
                  />
                  <div className="flex items-center justify-between gap-1">
                    {defaultRowId === row.rowId ? (
                      <span className="inline-flex min-h-control min-w-0 flex-1 items-center justify-center gap-1 text-center text-xs font-medium text-success-text [overflow-wrap:anywhere]">
                        <Check className="h-3.5 w-3.5" aria-hidden="true" />
                        {t("codexConfig.catalogDefault")}
                      </span>
                    ) : handleSetDefaultModel ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="neutral"
                        className="h-auto min-h-control-sm min-w-0 flex-1 whitespace-normal px-1 text-xs [overflow-wrap:anywhere]"
                        aria-label={
                          t("codexConfig.setDefaultModel") + " " + row.model
                        }
                        disabled={!row.model.trim()}
                        onClick={() => handleSetDefaultModel(row.model)}
                      >
                        {t("codexConfig.setDefaultModel")}
                      </Button>
                    ) : null}
                    <HoverTip
                      content={t("common.delete", { defaultValue: "删除" })}
                    >
                      <Button
                        aria-label={t("common.delete", {
                          defaultValue: "删除",
                        })}
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="text-fg-2 hover:text-destructive"
                        onClick={() => handleRemoveCatalogRow(index)}
                      >
                        <Trash2 className="h-4 w-4" />
                      </Button>
                    </HoverTip>
                  </div>
                  <GptContextWindowHint
                    modelId={row.model}
                    contextWindow={row.contextWindow}
                    className="col-span-full px-1"
                  />
                </div>
              </SortableCatalogRow>
            ))}
          </div>
        </SortableContext>
      </DndContext>
    </div>
  );
}
