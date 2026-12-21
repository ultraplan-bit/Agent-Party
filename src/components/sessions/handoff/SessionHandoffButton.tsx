import { memo } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowRightLeft,
  Check,
  ChevronDown,
  Copy,
  GitFork,
  Loader2,
  SlidersHorizontal,
} from "lucide-react";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { cn } from "@/lib/utils";
import type { TargetHandoffCapability } from "@/types";
import { sessionMenuItemClass } from "../SessionItem";
import { isSessionAppId } from "../utils";
import { HANDOFF_PRIMARY_TARGETS } from "./useSessionHandoff";

export interface SessionHandoffButtonProps {
  disabled: boolean;
  running: boolean;
  canFork: boolean;
  targetProvider: string;
  targets: TargetHandoffCapability[];
  onSelectTarget: (target: string) => void;
  onQuickHandoff: () => void;
  onOpenPreview: () => void;
  onCopyContext: () => void;
  onForkSession: () => void;
}

export const SessionHandoffButton = memo(function SessionHandoffButton({
  disabled,
  running,
  canFork,
  targetProvider,
  targets,
  onSelectTarget,
  onQuickHandoff,
  onOpenPreview,
  onCopyContext,
  onForkSession,
}: SessionHandoffButtonProps) {
  const { t } = useTranslation();
  const targetLabel = isSessionAppId(targetProvider)
    ? APP_DISPLAY_NAME[targetProvider]
    : targetProvider;

  const capOf = (id: string) => targets.find((item) => item.providerId === id);

  return (
    <div className="flex shrink-0">
      <Button
        variant="neutral"
        size="regular"
        disabled={disabled || running}
        onClick={onQuickHandoff}
        className="rounded-e-none pe-3 ps-3"
      >
        {running ? (
          <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={2} />
        ) : (
          <ArrowRightLeft className="h-3.5 w-3.5" strokeWidth={1.75} />
        )}
        {t("sessionManager.handoff.transferTo", {
          defaultValue: "转移到 {{target}}",
          target: targetLabel,
        })}
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="neutral"
            size="regular"
            disabled={disabled || running}
            aria-label={t("sessionManager.handoff.moreOptions", {
              defaultValue: "更多跨 Agent 转移选项",
            })}
            className="w-8 rounded-s-none border-s border-s-border px-0"
          >
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="end"
          className="w-[270px] rounded-panel p-1 shadow-v7-md"
        >
          <DropdownMenuLabel className="px-2.5 py-1 text-caption font-medium text-fg-2">
            {t("sessionManager.handoff.selectTarget", {
              defaultValue: "目标 Agent",
            })}
          </DropdownMenuLabel>
          {HANDOFF_PRIMARY_TARGETS.map((id) => {
            const cap = capOf(id);
            const selected = targetProvider === id;
            const label = APP_DISPLAY_NAME[id];
            return (
              <DropdownMenuItem
                key={id}
                className={cn(sessionMenuItemClass, "justify-between")}
                onSelect={() => onSelectTarget(id)}
              >
                <span className="flex items-center gap-2">
                  <AppGlyph app={id} size={14} badgeClassName="bg-transparent" />
                  <span>{label}</span>
                  {cap && !cap.installed && (
                    <span className="text-caption text-fg-3">
                      {t("sessionManager.handoff.cliMissingShort", {
                        defaultValue: "(未检测到 CLI)",
                      })}
                    </span>
                  )}
                </span>
                {selected && <Check className="h-3.5 w-3.5 text-fg-1" />}
              </DropdownMenuItem>
            );
          })}
          <DropdownMenuSeparator />
          <DropdownMenuItem
            className={sessionMenuItemClass}
            onSelect={onOpenPreview}
          >
            <SlidersHorizontal
              className="h-3.5 w-3.5 text-fg-2"
              strokeWidth={1.5}
            />
            {t("sessionManager.handoff.previewAndEdit", {
              defaultValue: "预览与编辑交接上下文…",
            })}
          </DropdownMenuItem>
          <DropdownMenuItem
            className={sessionMenuItemClass}
            onSelect={onCopyContext}
          >
            <Copy className="h-3.5 w-3.5 text-fg-2" strokeWidth={1.5} />
            {t("sessionManager.handoff.copyOnly", {
              defaultValue: "仅复制交接上下文",
            })}
          </DropdownMenuItem>
          {canFork && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                className={sessionMenuItemClass}
                onSelect={onForkSession}
              >
                <GitFork
                  className="h-3.5 w-3.5 text-fg-2"
                  strokeWidth={1.5}
                />
                {t("sessionManager.handoff.nativeFork", {
                  defaultValue: "原生派生分支会话 (Fork)",
                })}
              </DropdownMenuItem>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
});
