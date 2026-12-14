import { useState, useId } from "react";
import { useTranslation } from "react-i18next";
import { Input, type InputProps } from "@/components/ui/input";
import { cn } from "@/lib/utils";

function invalidInteger(raw: string) {
  return (
    raw !== "" &&
    (!/^\d+$/.test(raw) ||
      !Number.isSafeInteger(Number(raw)) ||
      Number(raw) < 1)
  );
}

/** Profiles retain the original input across tabs for correction before saving. */
export function PositiveIntegerInput({
  keepDraft = false,
  className,
  onChange,
  value,
  ...props
}: InputProps & { keepDraft?: boolean }) {
  const { t } = useTranslation();
  const errorId = useId();
  const [rejectedAt, setRejectedAt] = useState<InputProps["value"] | null>(
    null,
  );
  const rejected =
    (rejectedAt !== null && rejectedAt === value) ||
    invalidInteger(String(value ?? ""));
  return (
    <div className={cn("min-w-0", className)}>
      <Input
        {...props}
        value={value}
        aria-invalid={rejected}
        aria-describedby={rejected ? errorId : undefined}
        onChange={(event) => {
          const input = event.currentTarget;
          const raw = input.value;
          if (input.validity.badInput || (!keepDraft && invalidInteger(raw))) {
            setRejectedAt(value);
            return;
          }
          setRejectedAt(null);
          onChange?.(event);
        }}
        onBlur={() => setRejectedAt(null)}
      />
      {rejected && (
        <p
          id={errorId}
          role="alert"
          className="mt-1 text-xs leading-relaxed text-danger-text"
        >
          {t("guidedModels.positiveInteger")}
        </p>
      )}
    </div>
  );
}
