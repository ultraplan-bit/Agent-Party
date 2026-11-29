import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { toast } from "@/lib/toast";
import type { AppId } from "@/lib/api/types";
import { SearchField } from "@/components/ui/search-field";
import { cn } from "@/lib/utils";

/** Shared controls and feedback for MCP and Skills resource lists. */
const OMP_DISCOVERY_DOCS_URL =
  "https://github.com/can1357/oh-my-pi/blob/main/docs/context-files.md#disabling-discovery-providers";

/** Oh My Pi may also discover resources from other Agents' directories. */
export function ompDiscoveryColumnNote(
  app: AppId,
  t: TFunction,
): {
  help?: { title: string; body: ReactNode };
  docsLink?: { label: string; url: string };
} {
  if (app !== "omp") return {};
  return {
    help: {
      title: t("appMatrix.ompDiscovery.title"),
      body: t("appMatrix.ompDiscovery.help"),
    },
    docsLink: {
      label: t("appMatrix.ompDiscovery.docsLink"),
      url: OMP_DISCOVERY_DOCS_URL,
    },
  };
}
interface MatrixSearchProps {
  value: string;
  onValueChange: (value: string) => void;
  placeholder: string;
  ariaLabel: string;
  /** 有内容时读屏报「找到 N 个」 */
  status?: string;
  className?: string;
  onEnter?: () => void;
  inputId?: string;
}

export function MatrixSearch({
  value,
  onValueChange,
  placeholder,
  ariaLabel,
  status,
  className,
  onEnter,
  inputId,
}: MatrixSearchProps) {
  const { t } = useTranslation();
  return (
    <>
      <SearchField
        id={inputId}
        value={value}
        onValueChange={onValueChange}
        clearLabel={t("appMatrix.clearSearch")}
        placeholder={placeholder}
        aria-label={ariaLabel}
        autoComplete="off"
        containerClassName={className}
        onKeyDown={(event) => {
          if (event.key === "Enter" && onEnter) {
            event.preventDefault();
            onEnter();
          }
        }}
      />
      <span role="status" className="sr-only">
        {status}
      </span>
    </>
  );
}

// ─── 小徽标 ─────────────────────────────────────────────────────────────
export function NeutralBadge({
  children,
  mono,
  className,
}: {
  children: ReactNode;
  mono?: boolean;
  className?: string;
}) {
  return (
    <span
      className={cn(
        "inline-flex h-[18px] shrink-0 items-center whitespace-nowrap rounded-full border border-border-strong px-1.5 text-badge font-medium text-fg-2",
        mono && "font-mono",
        className,
      )}
    >
      {children}
    </span>
  );
}

// ─── 可撤销的批量 toast ───────────────────────────────────────────────────
export function showUndoToast(
  text: string,
  undoLabel: string,
  onUndo?: () => void,
  severity: "success" | "warning" | "error" = "success",
) {
  if (!onUndo) {
    toast[severity](text, { closeButton: true });
    return;
  }
  toast[severity](text, {
    closeButton: true,
    duration: 8000,
    action: { label: undoLabel, onClick: onUndo },
  });
}
