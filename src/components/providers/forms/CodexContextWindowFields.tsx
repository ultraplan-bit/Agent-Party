import { useCallback, useEffect, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";
import { fieldClass } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import {
  extractCodexTopLevelInt,
  removeCodexTopLevelField,
  setCodexTopLevelInt,
} from "@/utils/codexConfigUtils";

export function CodexContextWindowFields({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const contextWindow = extractCodexTopLevelInt(value, "model_context_window");
  const compactLimit = extractCodexTopLevelInt(
    value,
    "model_auto_compact_token_limit",
  );
  const enabled = contextWindow === 1_000_000;
  const displayedCompactLimit = compactLimit ?? 900_000;
  const valueRef = useRef(value);
  const compactTimerRef = useRef<ReturnType<typeof setTimeout>>();
  const applyConfig = useCallback(
    (config: string) => {
      valueRef.current = config;
      onChange(config);
    },
    [onChange],
  );

  useEffect(() => {
    valueRef.current = value;
  }, [value]);

  const handleToggle = useCallback(
    (checked: boolean) => {
      clearTimeout(compactTimerRef.current);
      let config = valueRef.current;
      if (checked) {
        config = setCodexTopLevelInt(config, "model_context_window", 1_000_000);
        if (
          extractCodexTopLevelInt(config, "model_auto_compact_token_limit") ===
          undefined
        ) {
          config = setCodexTopLevelInt(
            config,
            "model_auto_compact_token_limit",
            900_000,
          );
        }
      } else {
        config = removeCodexTopLevelField(config, "model_context_window");
        config = removeCodexTopLevelField(
          config,
          "model_auto_compact_token_limit",
        );
      }
      applyConfig(config);
    },
    [applyConfig],
  );

  const handleCompactLimitChange = useCallback(
    (inputValue: string) => {
      clearTimeout(compactTimerRef.current);
      compactTimerRef.current = setTimeout(() => {
        const parsed = Number.parseInt(inputValue, 10);
        if (Number.isSafeInteger(parsed) && parsed > 0) {
          applyConfig(
            setCodexTopLevelInt(
              valueRef.current,
              "model_auto_compact_token_limit",
              parsed,
            ),
          );
        }
      }, 500);
    },
    [applyConfig],
  );

  useEffect(() => () => clearTimeout(compactTimerRef.current), []);

  const compactInput = useMemo(
    () => String(displayedCompactLimit),
    [displayedCompactLimit],
  );

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
      <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-fg-2">
        <input
          type="checkbox"
          aria-label={t("codexConfig.contextWindow1M")}
          checked={enabled}
          onChange={(event) => handleToggle(event.target.checked)}
          className="ui-checkbox"
        />
        <span>{t("codexConfig.contextWindow1M")}</span>
      </label>
      <label className="inline-flex items-center gap-2 text-sm text-fg-2">
        <span>{t("codexConfig.autoCompactLimit")}:</span>
        <input
          type="text"
          inputMode="numeric"
          pattern="[0-9]*"
          key={compactInput}
          defaultValue={compactInput}
          aria-label={t("codexConfig.autoCompactLimit")}
          disabled={!enabled}
          onChange={(event) => handleCompactLimitChange(event.target.value)}
          className={cn(fieldClass, "h-7 w-28 px-2")}
        />
      </label>
    </div>
  );
}
