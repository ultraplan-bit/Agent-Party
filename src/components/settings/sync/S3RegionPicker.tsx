import { useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { useTranslation } from "react-i18next";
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

// These are suggestions only. The region input remains editable for every service.
const regionNames: Record<string, Record<string, string>> = {
  "aws-s3": {
    "us-east-1": "virginia",
    "ap-northeast-1": "tokyo",
    "ap-southeast-1": "singapore",
    "eu-west-1": "ireland",
    "us-west-2": "oregon",
  },
  "s3-minio": { "us-east-1": "example" },
  "s3-r2": { auto: "auto" },
  "s3-oss": {
    "cn-hangzhou": "hangzhou",
    "cn-shanghai": "shanghai",
    "cn-beijing": "beijing",
    "cn-guangzhou": "guangzhou",
    "ap-southeast-1": "singapore",
  },
  "s3-cos": {
    "ap-guangzhou": "guangzhou",
    "ap-beijing": "beijing",
    "ap-shanghai": "shanghai",
    "ap-singapore": "singapore",
  },
  "s3-obs": {
    "cn-north-4": "beijing4",
    "cn-east-3": "shanghai1",
    "cn-south-1": "guangzhou",
  },
};

export function suggestedEndpoint(preset: string, region: string) {
  if (!Object.prototype.hasOwnProperty.call(regionNames[preset] ?? {}, region))
    return;
  if (preset === "s3-oss") return "https://oss-" + region + ".aliyuncs.com";
  if (preset === "s3-cos") return "https://cos." + region + ".myqcloud.com";
  if (preset === "s3-obs")
    return "https://obs." + region + ".myhuaweicloud.com";
}

export function S3RegionPicker({
  preset,
  region,
  disabled,
  onSelect,
}: {
  preset: string;
  region: string;
  disabled: boolean;
  onSelect: (value: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const names = regionNames[preset];
  if (!names) return null;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          type="button"
          variant="outline"
          disabled={disabled}
          className="shrink-0 gap-1 text-xs"
        >
          {t("settings.s3Sync.regionOptions")}
          <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        className="w-[min(22rem,calc(100vw-3rem))] p-0"
      >
        <Command label={t("settings.s3Sync.regionOptions")}>
          <CommandInput placeholder={t("settings.s3Sync.regionSearch")} />
          <CommandList className="p-1">
            <CommandEmpty>{t("settings.s3Sync.regionEmpty")}</CommandEmpty>
            {Object.entries(names).map(([code, name]) => {
              const label = t("settings.s3Sync.regions." + name);
              return (
                <CommandItem
                  key={code}
                  value={code}
                  keywords={[label, name]}
                  disabled={disabled}
                  onSelect={() => {
                    if (region !== code) onSelect(code);
                    setOpen(false);
                  }}
                >
                  <Check
                    className={
                      region === code ? "text-success-text" : "invisible"
                    }
                    aria-hidden="true"
                  />
                  <span className="flex-1">{label}</span>
                  <span className="font-mono text-xs text-fg-2">{code}</span>
                </CommandItem>
              );
            })}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
