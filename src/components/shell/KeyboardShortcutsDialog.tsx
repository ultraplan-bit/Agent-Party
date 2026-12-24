import { useTranslation } from "react-i18next";
import { Keyboard } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { isMac } from "@/lib/platform";

interface KeyboardShortcutsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

interface ShortcutRow {
  labelKey: string;
  keys: string[];
}

interface ShortcutGroup {
  titleKey: string;
  rows: ShortcutRow[];
}

export function KeyboardShortcutsDialog({
  open,
  onOpenChange,
}: KeyboardShortcutsDialogProps) {
  const { t } = useTranslation();
  const mac = isMac();
  const mod = mac ? "⌘" : "Ctrl";
  const alt = mac ? "⌥" : "Alt";

  const groups: ShortcutGroup[] = [
    {
      titleKey: "shortcuts.groups.navigation",
      rows: [
        { labelKey: "shortcuts.items.commandPalette", keys: [mod, "K"] },
        { labelKey: "shortcuts.items.switchAgent", keys: [mod, "1–9"] },
        {
          labelKey: "shortcuts.items.historyBack",
          keys: mac ? ["⌘", "["] : ["Alt", "←"],
        },
        {
          labelKey: "shortcuts.items.historyForward",
          keys: mac ? ["⌘", "]"] : ["Alt", "→"],
        },
        { labelKey: "shortcuts.items.toggleSidebar", keys: [mod, "\\"] },
        { labelKey: "shortcuts.items.openSettings", keys: [mod, ","] },
        { labelKey: "shortcuts.items.showShortcuts", keys: [mod, "/"] },
      ],
    },
    {
      titleKey: "shortcuts.groups.actions",
      rows: [
        { labelKey: "shortcuts.items.searchList", keys: [mod, "F"] },
        { labelKey: "shortcuts.items.saveChanges", keys: [mod, "S"] },
        {
          labelKey: "shortcuts.items.paletteTerminal",
          keys: [mod, "↵"],
        },
        {
          labelKey: "shortcuts.items.paletteEdit",
          keys: [alt, "↵"],
        },
      ],
    },
    {
      titleKey: "shortcuts.groups.selectionAndView",
      rows: [
        { labelKey: "shortcuts.items.rangeSelect", keys: ["Shift", "Click"] },
        { labelKey: "shortcuts.items.selectAll", keys: [mod, "A"] },
        { labelKey: "shortcuts.items.zoomInOut", keys: [mod, "+ / -"] },
        { labelKey: "shortcuts.items.zoomReset", keys: [mod, "0"] },
        { labelKey: "shortcuts.items.closeOrBack", keys: ["Esc"] },
      ],
    },
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        dismissOnOutsideClick
        zIndex="top"
        className="macos-popover max-w-[520px] gap-4 rounded-2xl border-black/[0.09] p-5 dark:border-white/[0.12]"
      >
        <div className="space-y-1">
          <DialogTitle className="flex items-center gap-2 text-section font-semibold text-fg-1">
            <Keyboard className="h-4 w-4 text-fg-2" aria-hidden="true" />
            {t("shortcuts.title")}
          </DialogTitle>
          <DialogDescription className="m-0 text-caption text-fg-2">
            {t("shortcuts.description")}
          </DialogDescription>
        </div>

        <div className="max-h-[60vh] space-y-4 overflow-y-auto scroll-stable pe-1">
          {groups.map((group) => (
            <section key={group.titleKey} className="space-y-1.5">
              <h3 className="m-0 px-1 text-[11px] font-semibold uppercase tracking-wide text-fg-3">
                {t(group.titleKey)}
              </h3>
              <div className="overflow-hidden rounded-panel border border-border bg-surface">
                {group.rows.map((row, idx) => (
                  <div
                    key={row.labelKey}
                    className={
                      idx > 0
                        ? "flex items-center justify-between gap-3 border-t border-border px-3 py-2"
                        : "flex items-center justify-between gap-3 px-3 py-2"
                    }
                  >
                    <span className="text-body text-fg-1">
                      {t(row.labelKey)}
                    </span>
                    <span className="flex shrink-0 items-center gap-1">
                      {row.keys.map((key) => (
                        <kbd
                          key={key}
                          className="inline-flex min-w-[22px] items-center justify-center rounded-[5px] border border-border bg-subtle px-1.5 py-0.5 font-sans text-[11px] font-medium leading-none text-fg-2"
                        >
                          {key}
                        </kbd>
                      ))}
                    </span>
                  </div>
                ))}
              </div>
            </section>
          ))}
        </div>
      </DialogContent>
    </Dialog>
  );
}
