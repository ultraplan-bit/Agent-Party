import { type ReactNode } from "react";
import { HelpTip } from "@/components/ui/help-tip";
import { FormLabel } from "@/components/ui/form";
export const labelWithHelp = (
  label: string,
  help: ReactNode,
  htmlFor?: string,
) => (
  <div className="flex items-center gap-0.5">
    <FormLabel htmlFor={htmlFor}>{label}</FormLabel>
    <HelpTip title={label}>{help}</HelpTip>
  </div>
);
