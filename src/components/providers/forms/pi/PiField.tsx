import { Label } from "@/components/ui/label";
import { REQUIRED_LABEL } from "../BasicFormFields";
export function PiField({
  label,
  htmlFor,
  required,
  children,
}: {
  label: React.ReactNode;
  htmlFor: string;
  required?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div className="space-y-2">
      <Label
        htmlFor={htmlFor}
        className={required ? REQUIRED_LABEL : undefined}
      >
        {label}
      </Label>
      {children}
    </div>
  );
}
