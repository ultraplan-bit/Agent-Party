import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  Download,
  FileJson,
  FolderSearch,
  Laptop,
  Sparkles,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

interface McpImportMenuProps {
  size: "compact" | "regular";
  variant?: "quiet" | "neutral";
  disabled: boolean;
  canImportFromApps: boolean;
  onImportFromApps: () => void;
  onImportFromFile: () => void;
  onImportFromFolder: () => void;
  onScanExternalClients: () => void;
}

export function McpImportMenu({
  size,
  variant = "quiet",
  disabled,
  canImportFromApps,
  onImportFromApps,
  onImportFromFile,
  onImportFromFolder,
  onScanExternalClients,
}: McpImportMenuProps) {
  const { t } = useTranslation();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant={variant}
          size={size}
          className={size === "compact" ? "pe-2" : "pe-2.5"}
          disabled={disabled}
        >
          <Download className="h-3.5 w-3.5" strokeWidth={1.75} />
          {t("mcpPage.importMenu.trigger")}
          <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-[260px]">
        <DropdownMenuItem
          disabled={!canImportFromApps}
          onSelect={onImportFromApps}
        >
          <Sparkles className="h-3.5 w-3.5 shrink-0 text-fg-2" />
          {t("mcpPage.importFromApps")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={onImportFromFile}>
          <FileJson className="h-3.5 w-3.5 shrink-0 text-fg-2" />
          {t("mcpPage.importMenu.fromFile")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onImportFromFolder}>
          <FolderSearch className="h-3.5 w-3.5 shrink-0 text-fg-2" />
          {t("mcpPage.importMenu.fromFolder")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onScanExternalClients}>
          <Laptop className="h-3.5 w-3.5 shrink-0 text-fg-2" />
          {t("mcpPage.importMenu.fromClients")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
