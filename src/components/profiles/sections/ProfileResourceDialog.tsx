import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Sheet, SheetDescription, SheetPageContent } from "@/components/ui/sheet";

/** A resource task stays over the profile draft and never navigates away. */
export function ProfileResourceDialog({
  title,
  busy = false,
  onClose,
  children,
}: {
  title: string;
  busy?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <Sheet open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <SheetPageContent
        presentation="dialog"
        title={title}
        closeLabel={t("common.close")}
        onEscapeKeyDown={(event) => { if (busy) event.preventDefault(); }}
      >
        <SheetDescription className="shrink-0 px-6 pt-3 text-sm text-fg-2">
          {t("profiles.resources.libraryDraftHint", {
            defaultValue: "Resources are saved to the shared library and selected only in this profile draft. They take effect when the profile is applied. Cancelling the profile keeps library resources.",
          })}
        </SheetDescription>
        {children}
      </SheetPageContent>
    </Sheet>
  );
}
