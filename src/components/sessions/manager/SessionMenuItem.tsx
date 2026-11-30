import { Check } from "lucide-react";
import { DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import { sessionMenuItemClass } from "../SessionItem";
export function AppMenuItem({
  pressed,
  dimmed = false,
  icon,
  label,
  count,
  onSelect,
}: {
  pressed: boolean;
  dimmed?: boolean;
  icon: React.ReactNode;
  label: string;
  count: string;
  onSelect: () => void;
}) {
  return (
    <DropdownMenuItem
      role="menuitemradio"
      aria-checked={pressed}
      onSelect={onSelect}
      className={cn(
        sessionMenuItemClass,
        "gap-2 pe-2",
        pressed && "font-medium",
        dimmed && "text-fg-3",
      )}
    >
      {icon}
      <span className="min-w-0 flex-1 truncate">{label}</span>
      <span
        className={cn(
          "text-caption font-normal tabular-nums",
          dimmed ? "text-fg-3" : "text-fg-2",
        )}
      >
        {count}
      </span>
      <Check
        aria-hidden="true"
        strokeWidth={1.5}
        className={cn("h-3.5 w-3.5 shrink-0", !pressed && "invisible")}
      />
    </DropdownMenuItem>
  );
}
