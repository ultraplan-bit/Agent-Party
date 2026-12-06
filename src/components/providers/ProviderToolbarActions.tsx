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
}: {
  searchOpen: boolean;
  onToggleSearch: () => void;
  onCreate: () => void;
}) {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  return (
    <>
      {(settings?.showProviderSearch ?? true) && (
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
      <Button type="button" variant="solid" size="regular" onClick={onCreate}>
        <Plus className="h-4 w-4" />
        {t("provider.addProvider")}
      </Button>
    </>
  );
}
