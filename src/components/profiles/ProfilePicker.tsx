import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronsUpDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Command,
  CommandEmpty,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { Profile, ProfileScope, ProfileTarget } from "@/lib/api/profiles";
import type { Provider } from "@/types";

interface ProfilePickerProps {
  profiles: Profile[];
  providers: Record<string, Provider>;
  selected?: Profile;
  scope: ProfileScope;
  target: ProfileTarget;
  disabled: boolean;
  onSelect: (id: string | null) => void;
}

export function ProfilePicker({
  profiles,
  providers,
  selected,
  scope,
  target,
  disabled,
  onSelect,
}: ProfilePickerProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const label = t("profiles.context.switcherAria");
  const empty = t(
    target === "project"
      ? "profiles.context.chooseProjectProfile"
      : "profiles.context.liveConfiguration",
  );
  if (profiles.length <= 5) {
    return (
      <Select
        value={selected?.id ?? "__live__"}
        disabled={disabled}
        onValueChange={(value) => onSelect(value === "__live__" ? null : value)}
      >
        <SelectTrigger
          size="sm"
          aria-label={label}
          className="w-auto min-w-[140px] max-w-[240px] border-border-strong/80 font-medium shadow-[0_0.5px_1px_rgba(0,0,0,0.05)] dark:border-white/[0.11]"
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="__live__">{empty}</SelectItem>
          {profiles.map((profile) => (
            <SelectItem key={profile.id} value={profile.id}>
              {profile.name}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    );
  }
  const choose = (id: string | null) => {
    setOpen(false);
    onSelect(id);
  };
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="outline"
          size="compact"
          role="combobox"
          aria-expanded={open}
          aria-label={label}
          disabled={disabled}
          className="min-w-[140px] max-w-[240px] justify-between gap-2 px-2.5"
        >
          <span className="truncate">{selected?.name ?? empty}</span>
          <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 text-fg-3" />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        className="w-[min(22rem,calc(100vw-3rem))] p-0"
      >
        <Command label={label}>
          <CommandInput placeholder={t("profiles.searchPlaceholder")} />
          <CommandList className="p-1">
            <CommandEmpty>{t("profiles.noMatches")}</CommandEmpty>
            <CommandItem value={empty} onSelect={() => choose(null)}>
              {empty}
              {!selected && <Check className="ms-auto" />}
            </CommandItem>
            {profiles.map((profile) => {
              const providerId = profile.payload.providers[scope];
              const provider =
                scope === "claude" &&
                profile.target === "project" &&
                profile.payload.claudeProjectConnection === "direct"
                  ? t("profiles.editor.projectConnectionDirect")
                  : providerId && (providers[providerId]?.name ?? providerId);
              const model = profile.payload.models?.[scope];
              const detail = [provider, model].filter(Boolean).join(" · ");
              return (
                <CommandItem
                  key={profile.id}
                  value={profile.id}
                  keywords={[profile.name, detail]}
                  onSelect={() => choose(profile.id)}
                >
                  <span className="min-w-0">
                    <span className="block truncate">{profile.name}</span>
                    {detail && (
                      <span className="block truncate text-xs text-fg-2">
                        {detail}
                      </span>
                    )}
                  </span>
                  {selected?.id === profile.id && <Check className="ms-auto" />}
                </CommandItem>
              );
            })}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
