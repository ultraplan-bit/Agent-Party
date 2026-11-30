import { useTranslation } from "react-i18next";
import {
  Sheet,
  SheetDescription,
  SheetPageContent,
} from "@/components/ui/sheet";

/** 编辑页外壳：整页（带返回按钮的页头）、正文滚动、底栏 56。 */
export function PromptDrawer({
  title,
  description,
  onClose,
  busy,
  footer,
  children,
}: {
  title: string;
  description: string;
  onClose: () => void;
  busy: boolean;
  footer: React.ReactNode;
  children: React.ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <Sheet
      open
      modal={false}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <SheetPageContent title={title} closeLabel={t("common.back")}>
        <SheetDescription className="sr-only">{description}</SheetDescription>
        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto scroll-stable overscroll-contain px-6 pb-6 pt-5">
          {children}
        </div>
        <div className="flex h-14 shrink-0 items-center gap-2 border-t border-border px-6">
          {footer}
        </div>
      </SheetPageContent>
    </Sheet>
  );
}
