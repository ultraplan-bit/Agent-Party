import { Check, ChevronDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import { cn } from "@/lib/utils";
export function FilterMenu({
  label,
  active,
  items,
}: {
  label: string;
  active: boolean;
  items: Array<{
    key: string;
    label: string;
    checked: boolean;
    onSelect: () => void;
    count?: number;
    mono?: boolean;
  }>;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="quiet"
          size="compact"
          className={cn(
            "shrink-0 pe-1.5 ps-2.5",
            active ? "text-fg-1" : "text-fg-2",
          )}
        >
          <span className="max-w-[180px] truncate">{label}</span>
          <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        className="min-w-[210px] max-w-[280px]"
      >
        {items.map((item) => (
          <DropdownMenuItem key={item.key} onSelect={item.onSelect}>
            <span className="flex w-4 shrink-0 justify-center">
              {item.checked && (
                <Check className="h-3.5 w-3.5" strokeWidth={2} />
              )}
            </span>
            <span
              className={cn(
                "min-w-0 flex-1 truncate",
                item.mono && "font-mono text-caption",
              )}
            >
              {item.label}
            </span>
            {item.count !== undefined && (
              <span className="shrink-0 text-caption tabular-nums text-fg-3">
                {item.count}
              </span>
            )}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

// ─── 多选条的「启用到 / 停用」应用菜单 ────────────────────────────────────
export function AppMenuButton({
  label,
  ariaLabel,
  apps,
  disabled,
  onPick,
}: {
  label: string;
  ariaLabel: string;
  apps: AppId[];
  disabled: boolean;
  onPick: (app: AppId) => void;
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="quiet"
          size="compact"
          className="shrink-0 pe-1.5 ps-2"
          disabled={disabled}
        >
          {label}
          <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        aria-label={ariaLabel}
        className="min-w-[200px]"
      >
        {apps.map((app) => (
          <DropdownMenuItem key={app} onSelect={() => onPick(app)}>
            <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
            {APP_DISPLAY_NAME[app]}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
