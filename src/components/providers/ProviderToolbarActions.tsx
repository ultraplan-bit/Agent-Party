import { Search } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useSettingsQuery } from "@/lib/query";
import { isMac } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";

export function ProviderToolbarActions({
  searchOpen,
  onToggleSearch,
  hideSearchToggle = false,
}: {
  searchOpen: boolean;
  onToggleSearch: () => void;
  onCreate?: () => void;
  hideSearchToggle?: boolean;
}) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  if (hideSearchToggle || !(settings?.showProviderSearch ?? true)) {
    return null;
  }
  return (
    <HoverTip
      content={t("provider.searchButtonTip", {
        shortcut: isMac() ? "⌘F" : "Ctrl+F",
      })}
    >
      <Button
        type="button"
        variant="quiet"
        size="icon-compact"
        aria-label={t("provider.searchAriaLabel")}
        aria-pressed={searchOpen}
        onClick={onToggleSearch}
      >
        <Search className="h-4 w-4" />
      </Button>
    </HoverTip>
  );
}
