import { useEffect, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { promptsApi, type PiPromptFileSnapshot } from "@/lib/api/prompts";
import { cn } from "@/lib/utils";
import { formatSize, showPromptToast, utf8Bytes } from "../promptUtils";
import {
  type EditablePiPromptFileKind,
  EDITABLE_FILES,
  promptFileKey,
  PI_PROMPT_SAVE_MUTATION_KEY,
  showMutationError,
  type PiResourceAvailabilityProps,
} from "./piPromptResources";
import { PiInstructionFileEditor } from "./PiInstructionFileEditor";

/** Pi · 系统提示：两个固定文件，文件存在就生效，不加启用开关（Pi 规范 §5）。 */
export function PiSystemPromptFiles({
  available = true,
  onEditingChange,
}: PiResourceAvailabilityProps = {}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [editing, setEditing] = useState<EditablePiPromptFileKind | null>(null);
  useEffect(() => {
    onEditingChange?.(editing !== null);
    return () => onEditingChange?.(false);
  }, [editing, onEditingChange]);
  const files = [
    useQuery({
      queryKey: promptFileKey("system_append"),
      queryFn: () => promptsApi.getPiPromptFile("system_append"),
    }),
    useQuery({
      queryKey: promptFileKey("system_override"),
      queryFn: () => promptsApi.getPiPromptFile("system_override"),
    }),
  ];

  // 删除不弹确认框：直接删、关抽屉，toast 给「撤销」（原样写回）；原本是空白的文件不给撤销
  const remove = useMutation({
    mutationKey: PI_PROMPT_SAVE_MUTATION_KEY,
    mutationFn: async ({
      kind,
      snapshot,
    }: {
      kind: EditablePiPromptFileKind;
      snapshot: PiPromptFileSnapshot;
    }) => promptsApi.deletePiPromptFile(kind, snapshot.revision),
    onSuccess: async (_removed, { kind, snapshot }) => {
      const file = EDITABLE_FILES.find((item) => item.kind === kind)!;
      setEditing(null);
      await queryClient.invalidateQueries({ queryKey: promptFileKey(kind) });
      const blank = !snapshot.content.trim();
      showPromptToast(t, {
        title: t(
          kind === "system_append"
            ? "pi.prompts.appendDeleted"
            : "pi.prompts.overrideDeleted",
        ),
        description: `${t(
          blank ? "pi.prompts.deletedBlank" : "pi.prompts.deletedUndoable",
        )}${t("pi.prompts.reloadAfterDelete")}`,
        undoneTitle: t("pi.prompts.fileRestored", {
          filename: file.filename,
        }),
        onUndo: blank
          ? undefined
          : async () => {
              await promptsApi.replacePiPromptFile(
                kind,
                "missing",
                snapshot.content,
              );
              await queryClient.invalidateQueries({
                queryKey: promptFileKey(kind),
              });
            },
      });
    },
    onError: async (error, { kind }) => {
      showMutationError(error, t("pi.prompts.deleteFailed"));
      await queryClient.invalidateQueries({ queryKey: promptFileKey(kind) });
    },
  });

  return (
    <ul
      aria-label={t("pi.prompts.systemFilesLabel")}
      className="m-0 shrink-0 list-none rounded-panel border border-border bg-surface p-0"
    >
      {EDITABLE_FILES.map((file, index) => {
        const query = files[index];
        const data = query.data;
        const status = query.isLoading
          ? t("common.loading")
          : query.isError
            ? t("pi.prompts.unavailable")
            : !data?.exists
              ? t("pi.prompts.notConfigured")
              : !data.content.trim()
                ? t("pi.prompts.configuredEmpty")
                : t("pi.prompts.configuredSize", {
                    size: formatSize(utf8Bytes(data.content)),
                  });
        const statusId = `pi-sys-status-${file.kind}`;
        return (
          <li
            key={file.kind}
            className={cn(
              "flex min-h-[72px] items-center gap-4 py-3 pe-3 ps-4",
              index > 0 && "border-t border-border",
            )}
          >
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <div className="flex min-w-0 items-center gap-2">
                <span className="whitespace-nowrap text-body font-medium text-fg-1">
                  {t(file.titleKey)}
                </span>
                <code className="whitespace-nowrap font-mono text-caption text-fg-2">
                  {file.filename}
                </code>
                {file.recommended ? (
                  <span className="inline-flex h-[18px] shrink-0 items-center whitespace-nowrap rounded-full border border-border-strong px-[7px] text-badge text-fg-2">
                    {t("pi.prompts.recommended")}
                  </span>
                ) : null}
              </div>
              <span className="text-caption text-fg-2">
                {t(file.descriptionKey)}
              </span>
            </div>
            <span
              id={statusId}
              className={cn(
                "shrink-0 whitespace-nowrap text-caption tabular-nums",
                query.isError
                  ? "text-danger-text"
                  : data?.exists
                    ? "text-fg-1"
                    : "text-fg-2",
              )}
            >
              {status}
            </span>
            {query.isError ? (
              <Button
                type="button"
                variant="neutral"
                size="compact"
                onClick={() => void query.refetch()}
                disabled={query.isFetching}
                className="min-w-16 shrink-0"
              >
                <RefreshCw
                  className={cn(
                    "h-3.5 w-3.5",
                    query.isFetching && "animate-spin",
                  )}
                  aria-hidden="true"
                />
                {t("common.refresh")}
              </Button>
            ) : (
              <Button
                type="button"
                variant="neutral"
                size="compact"
                aria-describedby={statusId}
                aria-label={`${t(data?.exists ? "common.edit" : "pi.prompts.create")} ${file.filename}`}
                disabled={!available || !data || remove.isPending}
                onClick={() => setEditing(file.kind)}
                className="min-w-16 shrink-0"
              >
                {t(data?.exists ? "common.edit" : "pi.prompts.create")}
              </Button>
            )}

            {editing === file.kind && data ? (
              <PiInstructionFileEditor
                available={available}
                file={file}
                snapshot={data}
                onClose={() => setEditing(null)}
                onDelete={(snapshot) => {
                  if (available) remove.mutate({ kind: file.kind, snapshot });
                }}
              />
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
