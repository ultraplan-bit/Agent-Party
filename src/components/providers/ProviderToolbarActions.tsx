import { Plus, Search } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useSettingsQuery } from "@/lib/query";
import { isMac } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";

export function ProviderToolbarActions({
  searchOpen,
  onToggleSearch,
  onCreate,
  hideSearchToggle = false,
}: {
  searchOpen: boolean;
  onToggleSearch: () => void;
  onCreate?: () => void;
  hideSearchToggle?: boolean;
}) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const showSearchToggle =
    !hideSearchToggle && (settings?.showProviderSearch ?? true);
  if (!showSearchToggle && !onCreate) {
    return null;
  }
  return (
    <>
      {showSearchToggle && (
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
      )}
      {onCreate && (
        <Button
          type="button"
          variant="solid"
          size="compact"
          onClick={onCreate}
        >
          <Plus className="h-3.5 w-3.5" strokeWidth={2} />
          {t("provider.addProvider")}
        </Button>
      )}
    </>
  );
}
