import { useTranslation } from "react-i18next";
import { Info } from "lucide-react";

export function ModelFetchHint() {
  const { t } = useTranslation();
  return (
    <p
      role="status"
      className="flex items-start gap-1.5 text-xs leading-relaxed text-fg-2"
    >
      <Info aria-hidden className="mt-0.5 h-3.5 w-3.5 shrink-0" />
      {t("providerForm.fetchModelsManualHint")}
    </p>
  );
}
