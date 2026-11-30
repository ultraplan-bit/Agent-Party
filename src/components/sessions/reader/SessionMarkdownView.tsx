import { memo, type ReactNode, useMemo } from "react";
import { cn } from "@/lib/utils";
import { MARKDOWN_PARSE_LIMIT } from "./markdownParsing";
import { SessionPlainText } from "./SessionPlainText";
import {
  type MarkdownActions,
  defaultOpenLink,
  MarkdownActionsContext,
} from "./MarkdownInteractions";
import { MarkdownTree } from "./MarkdownTree";

export interface SessionMarkdownProps {
  content: string;
  searchQuery?: string;
  /** 会话项目目录：本地路径显示为相对路径 */
  projectDir?: string;
  /** body：最终回复正文；note：过程中的说明（小字、次级色） */
  variant?: "body" | "note";
  /** 打开外链（http/https/mailto）；不传时调用 `open_external` 命令 */
  onOpenLink?: (url: string) => void;
  /** 「在 Finder 中显示」；不传时调用 `reveal_session_path` 命令 */
  onRevealPath?: (path: string) => void;
  /** 远程图片是否直接加载；默认 false，需用户点击后才发请求 */
  autoLoadRemoteImages?: boolean;
  /** 本地图片（`![](/abs/path.png)`）的渲染；不传时显示为路径 chip */
  renderLocalImage?: (path: string, alt: string) => ReactNode;
  className?: string;
}

const VARIANT_CLASS = {
  body: "text-body text-fg-1",
  note: "text-caption text-fg-2",
} as const;

export const SessionMarkdown = memo(function SessionMarkdown({
  content,
  searchQuery,
  projectDir,
  variant = "body",
  onOpenLink,
  onRevealPath,
  autoLoadRemoteImages = false,
  renderLocalImage,
  className,
}: SessionMarkdownProps) {
  const actions = useMemo<MarkdownActions>(
    () => ({
      openLink: onOpenLink ?? defaultOpenLink,
      revealPath: onRevealPath,
      autoLoadRemoteImages,
      renderLocalImage,
    }),
    [autoLoadRemoteImages, onOpenLink, onRevealPath, renderLocalImage],
  );

  if (content.length > MARKDOWN_PARSE_LIMIT) {
    return (
      <SessionPlainText
        content={content}
        searchQuery={searchQuery}
        className={cn(VARIANT_CLASS[variant], className)}
      />
    );
  }

  return (
    <MarkdownActionsContext.Provider value={actions}>
      <div
        data-session-markdown=""
        className={cn(
          "min-w-0 break-words [overflow-wrap:anywhere]",
          VARIANT_CLASS[variant],
          className,
        )}
      >
        <MarkdownTree
          content={content}
          searchQuery={searchQuery}
          projectDir={projectDir}
        />
      </div>
    </MarkdownActionsContext.Provider>
  );
});
