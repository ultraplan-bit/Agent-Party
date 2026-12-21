import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Check,
  ChevronsUpDown,
  FolderOpen,
  FolderPlus,
  Unlink,
} from "lucide-react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { HoverTip } from "@/components/ui/hover-tip";
import { useRemoveProfileProjectMutation } from "@/lib/query/profiles";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Button } from "@/components/ui/button";
import type { ProfileProject } from "@/lib/api/profiles";
import { cn } from "@/lib/utils";
import { projectName } from "./scope";

interface ProjectPickerProps {
  projects: ProfileProject[];
  selected: ProfileProject | undefined;
  onSelect: (path: string) => void;
  onAdd: () => void;
  beforeProjectChange: (action: () => void) => void;
  adding: boolean;
  disabled?: boolean;
}

/** Chooses which registered project the page shows. Adding a folder is a separate button. */
export function ProjectPicker({
  projects,
  selected,
  onSelect,
  onAdd,
  beforeProjectChange,
  adding,
  disabled = false,
}: ProjectPickerProps) {
  const { t } = useTranslation();
  const labelId = useId();
  const [open, setOpen] = useState(false);
  const [removing, setRemoving] = useState<string | null>(null);
  const removeProject = useRemoveProfileProjectMutation();

  return (
    <div className="flex min-w-0 flex-wrap items-center gap-1.5">
      {projects.length > 0 && (
        <Popover open={open} onOpenChange={setOpen}>
          <span id={labelId} className="sr-only">
            {t("profiles.projects.select")}
          </span>
          <PopoverTrigger asChild>
            <Button
              type="button"
              variant="outline"
              size="compact"
              role="combobox"
              aria-expanded={open}
              aria-labelledby={labelId}
              disabled={disabled || removeProject.isPending}
              title={selected?.path}
              data-project-path={selected?.path ?? ""}
              className="min-w-[120px] max-w-[200px] justify-between gap-1.5 px-2.5"
            >
              <FolderOpen className="h-3.5 w-3.5 shrink-0 text-fg-3" />
              <span className="min-w-0 flex-1 truncate text-start">
                {selected
                  ? projectName(selected.path)
                  : t("profiles.projects.select")}
              </span>
              <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 text-fg-3" />
            </Button>
          </PopoverTrigger>
          <PopoverContent
            align="start"
            className="z-[100] w-[min(26rem,calc(100vw-3rem))] p-0"
          >
            <Command label={t("profiles.projects.search")}>
              <CommandInput placeholder={t("profiles.projects.search")} />
              <CommandList>
                <CommandEmpty>{t("profiles.projects.noMatches")}</CommandEmpty>
                <CommandGroup>
                  {projects.map((project) => (
                    <CommandItem
                      key={project.path}
                      value={project.path}
                      aria-label={project.path}
                      keywords={[projectName(project.path), project.path]}
                      onSelect={() => {
                        onSelect(project.path);
                        setOpen(false);
                      }}
                    >
                      <Check
                        className={cn(
                          "mr-2 h-4 w-4 shrink-0",
                          selected?.path === project.path
                            ? "opacity-100"
                            : "opacity-0",
                        )}
                      />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate">
                          {projectName(project.path)}
                          {!project.available &&
                            ` · ${t("profiles.editor.unavailable")}`}
                        </span>
                        <span
                          className="block truncate text-xs text-fg-3"
                          title={project.path}
                        >
                          {project.path}
                        </span>
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              </CommandList>
            </Command>
          </PopoverContent>
        </Popover>
      )}
      <Button
        type="button"
        variant="outline"
        size="compact"
        disabled={adding || disabled || removeProject.isPending}
        onClick={onAdd}
      >
        <FolderPlus className="h-3.5 w-3.5" />
        {t("profiles.projects.add")}
      </Button>
      {selected && (
        <HoverTip content={t("profiles.projects.remove")}>
          <Button
            type="button"
            variant="quiet"
            size="icon-compact"
            disabled={disabled || adding || removeProject.isPending}
            aria-label={t("profiles.projects.remove")}
            onClick={() => setRemoving(selected.path)}
          >
            <Unlink className="h-3.5 w-3.5" />
          </Button>
        </HoverTip>
      )}
      {removing && (
        <ConfirmDialog
          isOpen
          title={t("profiles.projects.remove")}
          message={t("profiles.projects.removeConfirm", { path: removing })}
          variant="info"
          onConfirm={() => {
            setRemoving(null);
            beforeProjectChange(() => removeProject.mutate(removing));
          }}
          onCancel={() => setRemoving(null)}
        />
      )}
    </div>
  );
}
