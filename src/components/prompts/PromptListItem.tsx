import React from "react";
import { useTranslation } from "react-i18next";
import { Check, MoreHorizontal } from "lucide-react";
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
import { promptMenuContentClass, promptMenuItemClass } from "./PromptPageFrame";

interface PromptListItemProps {
  id: string;
  prompt: Prompt;
  /** 第二行：说明（没有就用正文第一行）· 大小 · 更新时间 */
  detail: string;
  first: boolean;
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

/** Shared document row; deployment details are shown on demand. */
const PromptListItem: React.FC<PromptListItemProps> = ({
  id,
  prompt,
  detail,
  first,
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
        "flex h-[60px] cursor-pointer items-center gap-3 pe-2 ps-4 transition-colors duration-150 hover:bg-subtle",
        !first && "border-t border-border",
      )}
    >
      {batchMode && onPick ? (
        <Checkbox
          aria-label={t("resourceUsage.selectResource", { name: prompt.name })}
          checked={checked}
          disabled={disabled}
          onCheckedChange={(value) => onPick(value === true)}
        />
      ) : null}
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex min-w-0 items-center gap-1.5">
          <button
            type="button"
            disabled={disabled}
            aria-label={t("prompts.editAria", { name: prompt.name })}
            onClick={() => onEdit(id)}
            title={prompt.name}
            className="min-w-0 truncate rounded-control text-start text-body font-medium text-fg-1 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
          >
            {prompt.name}
          </button>
          {onEditTags ? (
            <ResourceTagEditor
              tags={prompt.tags}
              activeTags={activeTags}
              onToggleTag={onToggleTag}
              onEditTags={onEditTags}
              disabled={disabled}
              className="shrink-0"
            />
          ) : null}
        </div>
        <span
          title={detail}
          className="min-w-0 truncate text-caption text-fg-2"
        >
          {detail}
        </span>
      </div>

      {onApply ? (
        isApplied ? (
          <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-success-soft px-2.5 py-1 text-caption font-medium text-success-text">
            <Check className="h-3.5 w-3.5" aria-hidden="true" />
            {t("prompts.appliedBadge")}
          </span>
        ) : (
          <Button
            type="button"
            variant="neutral"
            size="compact"
            disabled={disabled}
            onClick={() => onApply(id)}
            className="min-w-14 shrink-0"
          >
            {t("prompts.applyToAgent")}
          </Button>
        )
      ) : !libraryOnly ? (
        <Button
          type="button"
          variant="neutral"
          size="compact"
          disabled={disabled}
          aria-label={t("resourceUsage.buttonAria", {
            name: prompt.name,
          })}
          onClick={() => onUsage(id)}
          className="min-w-14 shrink-0"
        >
          {t("resourceUsage.button")}
        </Button>
      ) : null}

      <div className="flex shrink-0 gap-1">
        <DropdownMenu modal={false}>
          <HoverTip content={t("common.more")}>
            <DropdownMenuTrigger asChild>
              <Button
                type="button"
                variant="quiet"
                size="icon-compact"
                disabled={disabled}
                aria-label={t("prompts.rowMoreActions", { name: prompt.name })}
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
    </li>
  );
};

export default PromptListItem;
