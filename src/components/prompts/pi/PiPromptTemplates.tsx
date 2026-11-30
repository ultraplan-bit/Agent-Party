import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useMemo,
  useState,
} from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Loader2, MoreHorizontal, Pencil, Plus, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { promptsApi, type PiPromptTemplate } from "@/lib/api/prompts";
import {
  getPiPromptTemplateSummary,
  stripPiPromptTemplateDescription,
} from "@/lib/piPromptTemplate";
import { cn } from "@/lib/utils";
import {
  promptMenuContentClass,
  promptMenuItemClass,
} from "../PromptPageFrame";
import { copyText, renderSegs, showPromptToast } from "../promptUtils";
import {
  promptTemplatesKey,
  PI_PROMPT_SAVE_MUTATION_KEY,
  usePiPromptTemplatesQuery,
  showMutationError,
  type PiResourceAvailabilityProps,
} from "./piPromptResources";
import { PiPromptTemplateEditor } from "./PiPromptTemplateEditor";

export interface PiPromptTemplatesHandle {
  openCreate: () => void;
}

interface PiPromptTemplatesProps extends PiResourceAvailabilityProps {
  /** 搜索框在页面工具行里，这里只按它过滤 */
  search?: string;
  onClearSearch?: () => void;
}

/** Pi · 模板：~/.pi/agent/prompts/<命令>.md，不用启用，在 Pi 里输入 /命令名 调用。 */
export const PiPromptTemplates = forwardRef<
  PiPromptTemplatesHandle,
  PiPromptTemplatesProps
>(function PiPromptTemplates(
  { search = "", onClearSearch, available = true, onEditingChange },
  ref,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [editor, setEditor] = useState<
    { mode: "create" } | { mode: "edit"; template: PiPromptTemplate } | null
  >(null);
  useEffect(() => {
    onEditingChange?.(editor !== null);
    return () => onEditingChange?.(false);
  }, [editor, onEditingChange]);

  const templates = usePiPromptTemplatesQuery();

  useImperativeHandle(ref, () => ({
    openCreate: () => {
      if (available) setEditor({ mode: "create" });
    },
  }));

  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: promptTemplatesKey });
  };

  // 删除不弹确认框：直接删，toast 给「撤销」（按 expectedRevision="missing" 原样写回）
  const remove = useMutation({
    mutationKey: PI_PROMPT_SAVE_MUTATION_KEY,
    mutationFn: (template: PiPromptTemplate) =>
      promptsApi.deletePiPromptTemplate(template.slug, template.revision),
    onSuccess: async (_removed, template) => {
      setEditor(null);
      await refresh();
      showPromptToast(t, {
        title: t("pi.prompts.templateDeletedUndo", { slug: template.slug }),
        description: `${t("pi.prompts.templateDeletedSub", {
          slug: template.slug,
        })}${t("pi.prompts.reloadAfterDelete")}`,
        undoneTitle: t("pi.prompts.templateRestored", { slug: template.slug }),
        onUndo: async () => {
          await promptsApi.upsertPiPromptTemplate(
            template.slug,
            "missing",
            template.content,
          );
          await refresh();
        },
      });
    },
    onError: (error) =>
      showMutationError(error, t("pi.prompts.templateDeleteFailed")),
  });

  const filteredTemplates = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    if (!query) return templates.data ?? [];
    return (templates.data ?? []).filter((template) => {
      const summary = getPiPromptTemplateSummary(template.content);
      return (
        template.slug.toLocaleLowerCase().includes(query) ||
        summary.description?.toLocaleLowerCase().includes(query) ||
        summary.argumentHint?.toLocaleLowerCase().includes(query) ||
        template.content.toLocaleLowerCase().includes(query)
      );
    });
  }, [search, templates.data]);

  const existingSlugs = useMemo(
    () => new Set((templates.data ?? []).map((template) => template.slug)),
    [templates.data],
  );

  const body = (() => {
    if (templates.isLoading) {
      return (
        <div className="flex min-h-48 items-center justify-center gap-2 text-body text-fg-2">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" />
          {t("common.loading")}
        </div>
      );
    }
    if (templates.isError) {
      return (
        <div className="flex min-h-48 flex-col items-center justify-center gap-3 rounded-panel border border-border bg-surface px-6 text-center">
          <span className="text-body text-fg-2">
            {t("pi.prompts.templateLoadFailed")}
          </span>
          <Button
            type="button"
            variant="neutral"
            size="compact"
            onClick={() => void templates.refetch()}
          >
            <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
            {t("common.refresh")}
          </Button>
        </div>
      );
    }
    if ((templates.data ?? []).length === 0) {
      return (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 px-10 pb-10 text-center">
          <h2 className="m-0 text-section text-fg-1">
            {t("pi.prompts.noTemplates")}
          </h2>
          <p className="m-0 max-w-[460px] text-body text-fg-2">
            {renderSegs(t("pi.prompts.noTemplatesDescription"))}
          </p>
          <div className="mt-2 flex gap-2">
            <Button
              variant="neutral"
              size="regular"
              onClick={() => setEditor({ mode: "create" })}
              disabled={!available}
            >
              <Plus className="h-3.5 w-3.5" />
              {t("pi.prompts.newTemplate")}
            </Button>
          </div>
        </div>
      );
    }
    if (filteredTemplates.length === 0) {
      return (
        <div className="flex flex-col items-center gap-3 rounded-panel border border-border bg-surface px-6 py-10 text-center">
          <span className="text-body text-fg-2">
            {t("pi.prompts.noTemplateResults", { query: search.trim() })}
          </span>
          {onClearSearch ? (
            <Button variant="neutral" size="compact" onClick={onClearSearch}>
              {t("prompts.clearSearch")}
            </Button>
          ) : null}
        </div>
      );
    }
    return (
      <ul
        aria-label={t("pi.prompts.templatesLabel")}
        className="m-0 min-h-0 shrink list-none overflow-y-auto scroll-stable rounded-panel border border-border bg-surface p-0"
      >
        {filteredTemplates.map((template, index) => {
          const summary = getPiPromptTemplateSummary(template.content);
          const desc =
            summary.description ||
            stripPiPromptTemplateDescription(template.content)
              .split("\n")
              .map((line) => line.trim())
              .find((line) => line && line !== "---") ||
            "";
          return (
            <li
              key={template.slug}
              onClick={(event) => {
                if (!available) return;
                const el = event.target as HTMLElement;
                if (el.closest("button, a, input, label, [role='menu']")) {
                  return;
                }
                setEditor({ mode: "edit", template });
              }}
              className={cn(
                "flex h-[60px] cursor-pointer items-center gap-3 pe-2 ps-4 transition-colors duration-150 hover:bg-subtle",
                index > 0 && "border-t border-border",
              )}
            >
              <div className="flex min-w-0 flex-1 flex-col">
                <div className="flex min-w-0 items-baseline gap-2">
                  <code className="whitespace-nowrap font-mono text-body font-medium text-fg-1">
                    /{template.slug}
                  </code>
                  {summary.argumentHint ? (
                    <code className="truncate font-mono text-caption text-fg-2">
                      {summary.argumentHint}
                    </code>
                  ) : null}
                </div>
                {desc ? (
                  <span
                    title={desc}
                    className="min-w-0 truncate text-caption text-fg-2"
                  >
                    {desc}
                  </span>
                ) : null}
              </div>
              <div className="flex shrink-0 gap-1">
                <HoverTip content={t("common.edit")}>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    aria-label={t("prompts.editAria", {
                      name: `/${template.slug}`,
                    })}
                    onClick={() => setEditor({ mode: "edit", template })}
                    disabled={!available}
                  >
                    <Pencil className="h-[15px] w-[15px]" strokeWidth={1.5} />
                  </Button>
                </HoverTip>
                <DropdownMenu modal={false}>
                  <HoverTip content={t("common.more")}>
                    <DropdownMenuTrigger asChild>
                      <Button
                        type="button"
                        variant="quiet"
                        size="icon-compact"
                        aria-label={t("prompts.rowMoreActions", {
                          name: `/${template.slug}`,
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
                    <DropdownMenuItem
                      className={promptMenuItemClass}
                      onSelect={() => {
                        void copyText(`/${template.slug}`).then((ok) => {
                          if (ok) {
                            showPromptToast(t, {
                              title: t("pi.prompts.copiedCommand", {
                                slug: template.slug,
                              }),
                            });
                          } else {
                            toast.error(t("prompts.copyFailed"));
                          }
                        });
                      }}
                    >
                      {t("pi.prompts.copyCommand")}
                    </DropdownMenuItem>
                    <DropdownMenuSeparator className="mx-1.5 my-1 bg-border" />
                    <DropdownMenuItem
                      disabled={remove.isPending || !available}
                      className={cn(
                        promptMenuItemClass,
                        "text-danger-text focus:text-danger-text",
                      )}
                      onSelect={() => {
                        if (available) remove.mutate(template);
                      }}
                    >
                      {t("common.delete")}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </div>
            </li>
          );
        })}
      </ul>
    );
  })();

  return (
    <>
      {body}
      {editor && (
        <PiPromptTemplateEditor
          available={available}
          template={editor.mode === "edit" ? editor.template : undefined}
          existingSlugs={existingSlugs}
          onClose={() => setEditor(null)}
          onChanged={refresh}
        />
      )}
    </>
  );
});
