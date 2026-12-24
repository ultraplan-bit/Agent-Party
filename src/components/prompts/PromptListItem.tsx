import React from "react";
import { useTranslation } from "react-i18next";
import { Check, Copy, MoreHorizontal, Pencil } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { ResourceTagEditor } from "@/components/resources/ResourceTagFilterBar";
import type { Prompt } from "@/lib/api";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { promptMenuContentClass, promptMenuItemClass } from "./PromptPageFrame";

interface PromptListItemProps {
  id: string;
  prompt: Prompt;
  /** 描述或正文首行预览 */
  summary: string;
  /** 大小 · 更新时间 */
  meta: string;
  disabled?: boolean;
  libraryOnly?: boolean;
  batchMode?: boolean;
  checked?: boolean;
  onPick?: (checked: boolean) => void;
  /** Single-Agent mode: whether this prompt is currently applied to the Agent. */
  isApplied?: boolean;
  /** Single-Agent mode: one-click apply to the Agent's instruction file. */
  onApply?: (id: string) => void;
  activeTags?: string[];
  onToggleTag?: (tag: string) => void;
  /** Opens the shared tag editor for this prompt. */
  onEditTags?: () => void;
  onUsage: (id: string) => void;
  onEdit: (id: string) => void;
  onDelete: (id: string) => void;
  onCopyContent?: (id: string) => void;
}

/** Shared prompt document card; deployment details are shown on demand. */
const PromptListItem: React.FC<PromptListItemProps> = ({
  id,
  prompt,
  summary,
  meta,
  disabled = false,
  libraryOnly = false,
  batchMode = false,
  checked = false,
  onPick,
  isApplied = false,
  onApply,
  activeTags = [],
  onToggleTag,
  onEditTags,
  onUsage,
  onEdit,
  onDelete,
  onCopyContent,
}) => {
  const { t } = useTranslation();

  return (
    <li
      data-testid={`prompt-row-${id}`}
      onClick={(event) => {
        if (disabled) return;
        const target = event.target as HTMLElement;
        if (target.closest("button, a, input, label, [role='menu']")) return;
        if (batchMode && onPick) {
          onPick(!checked);
          return;
        }
        onEdit(id);
      }}
      className={cn(
        "flex cursor-pointer flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
        SURFACE_CARD_CLASS,
        batchMode && checked && "border-action-border bg-action-soft/20",
      )}
    >
      <div className="space-y-2">
        <div className="flex items-start justify-between gap-2">
          <div className="flex min-w-0 items-start gap-2">
            {batchMode && onPick ? (
              <Checkbox
                className="mt-0.5"
                aria-label={t("resourceUsage.selectResource", {
                  name: prompt.name,
                })}
                checked={checked}
                disabled={disabled}
                onCheckedChange={(value) => onPick(value === true)}
              />
            ) : null}
            <div className="min-w-0">
              <button
                type="button"
                disabled={disabled}
                aria-label={t("prompts.editAria", { name: prompt.name })}
                onClick={() => onEdit(id)}
                title={prompt.name}
                className="block max-w-full truncate rounded-control text-start text-body font-semibold text-fg-1 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
              >
                {prompt.name}
              </button>
              {meta && (
                <span className="block truncate text-badge tabular-nums text-fg-3">
                  {meta}
                </span>
              )}
            </div>
          </div>

          {onApply && isApplied ? (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-success-soft px-2 py-0.5 text-badge font-medium text-success-text">
              <Check className="h-3 w-3" aria-hidden="true" />
              {t("prompts.appliedBadge")}
            </span>
          ) : null}
        </div>

        <p
          title={summary}
          className="m-0 line-clamp-3 whitespace-normal break-words text-caption leading-relaxed text-fg-2"
        >
          {summary}
        </p>

        {onEditTags ? (
          <div className="flex flex-wrap items-center gap-1.5">
            <ResourceTagEditor
              tags={prompt.tags}
              activeTags={activeTags}
              onToggleTag={onToggleTag}
              onEditTags={onEditTags}
              disabled={disabled}
            />
          </div>
        ) : null}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
        {onCopyContent ? (
          <button
            type="button"
            disabled={disabled}
            onClick={() => onCopyContent(id)}
            className="inline-flex min-w-0 items-center gap-1 truncate text-caption text-fg-2 hover:text-fg-1 disabled:opacity-50"
          >
            <Copy className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="truncate">{t("prompts.copyContent")}</span>
          </button>
        ) : (
          <span />
        )}

        <div className="flex shrink-0 items-center gap-1.5">
          {onApply && !isApplied ? (
            <Button
              type="button"
              variant="solid"
              size="compact"
              disabled={disabled}
              onClick={() => onApply(id)}
              className="min-w-14 shrink-0"
            >
              {t("prompts.applyToAgent")}
            </Button>
          ) : !onApply && !libraryOnly ? (
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={disabled}
              aria-label={t("resourceUsage.buttonAria", {
                name: prompt.name,
              })}
              onClick={() => onUsage(id)}
              className="shrink-0"
            >
              {t("resourceUsage.button")}
            </Button>
          ) : null}

          <Button
            type="button"
            variant="neutral"
            size="compact"
            disabled={disabled}
            onClick={() => onEdit(id)}
          >
            <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
            {t("common.edit")}
          </Button>

          <DropdownMenu modal={false}>
            <HoverTip content={t("common.more")}>
              <DropdownMenuTrigger asChild>
                <Button
                  type="button"
                  variant="quiet"
                  size="icon-compact"
                  disabled={disabled}
                  aria-label={t("prompts.rowMoreActions", {
                    name: prompt.name,
                  })}
                >
                  <MoreHorizontal
                    className="h-[15px] w-[15px]"
                    strokeWidth={1.5}
                  />
                </Button>
              </DropdownMenuTrigger>
            </HoverTip>
            <DropdownMenuContent
              align="end"
              className={cn(promptMenuContentClass, "w-[240px]")}
            >
              {onCopyContent ? (
                <DropdownMenuItem
                  className={promptMenuItemClass}
                  onSelect={() => onCopyContent(id)}
                >
                  {t("prompts.copyContent")}
                </DropdownMenuItem>
              ) : null}
              {onCopyContent ? (
                <DropdownMenuSeparator className="mx-1.5 my-1 bg-border" />
              ) : null}
              {onEditTags ? (
                <DropdownMenuItem
                  className={promptMenuItemClass}
                  onSelect={onEditTags}
                >
                  {t("resourceTags.editTags")}
                </DropdownMenuItem>
              ) : null}
              <DropdownMenuItem
                onSelect={() => onDelete(id)}
                className={cn(
                  promptMenuItemClass,
                  "text-danger-text focus:text-danger-text",
                )}
              >
                <span>{t("common.delete")}</span>
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>
    </li>
  );
};

export default PromptListItem;
