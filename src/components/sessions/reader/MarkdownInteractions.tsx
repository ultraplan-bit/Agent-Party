import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight } from "lucide-react";
import {
  createContext,
  type MouseEvent,
  type ReactNode,
  useContext,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { PathChip } from "./PathChip";
import { renderText } from "./markdownText";

// ---------------------------------------------------------------------------
// 交互：链接打开、路径显示、远程图片加载。经 Context 下发，回调变化不触发重新渲染整棵树。
// ---------------------------------------------------------------------------

/** 默认的外链打开：后端 `open_external` 只放行 http/https/mailto */
export const openSessionLink = async (url: string) => {
  await invoke("open_external", { url });
};

export interface MarkdownActions {
  openLink: (url: string) => void;
  revealPath?: (path: string) => void;
  autoLoadRemoteImages: boolean;
  renderLocalImage?: (path: string, alt: string) => ReactNode;
}

export const defaultOpenLink = (url: string) => {
  openSessionLink(url).catch((error: unknown) => {
    toast.error(
      error instanceof Error && error.message ? error.message : String(error),
    );
  });
};

export const MarkdownActionsContext = createContext<MarkdownActions>({
  openLink: defaultOpenLink,
  autoLoadRemoteImages: false,
});

const LINK_CLASS =
  "rounded-[2px] text-action-text underline-offset-[3px] hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

interface ExternalLinkProps {
  url: string;
  children: ReactNode;
}

/**
 * 外链：保留 href 供辅助技术识别为链接，但拦截默认导航，统一交给
 * `open_external`（系统浏览器）打开。
 */
export const ExternalLink = ({ url, children }: ExternalLinkProps) => {
  const { openLink } = useContext(MarkdownActionsContext);
  const isWeb = /^https?:/i.test(url);

  const handleClick = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    openLink(url);
  };

  return (
    <a
      href={url}
      title={url}
      rel="noopener noreferrer"
      onClick={handleClick}
      onAuxClick={(event) => event.preventDefault()}
      className={LINK_CLASS}
    >
      {children}
      {isWeb && (
        <ArrowUpRight
          aria-hidden
          className="ms-px inline size-3 align-[-1px] opacity-70"
        />
      )}
    </a>
  );
};

export const MarkdownPathChip = (props: {
  path: string;
  projectDir?: string;
  label?: ReactNode;
  searchQuery?: string;
}) => {
  const { revealPath } = useContext(MarkdownActionsContext);
  return <PathChip {...props} onReveal={revealPath} />;
};

/** 本地图片：调用方提供渲染器（阅读页用 SessionImage）时显示图片，否则退回路径 chip */
export const MarkdownLocalImage = (props: {
  path: string;
  alt: string;
  projectDir?: string;
  searchQuery?: string;
}) => {
  const { renderLocalImage } = useContext(MarkdownActionsContext);
  if (renderLocalImage) return <>{renderLocalImage(props.path, props.alt)}</>;
  return (
    <MarkdownPathChip
      path={props.path}
      projectDir={props.projectDir}
      searchQuery={props.searchQuery}
    />
  );
};

interface RemoteImageProps {
  src: string;
  alt: string;
  searchQuery?: string;
}

export const RemoteImage = ({ src, alt, searchQuery }: RemoteImageProps) => {
  const { t } = useTranslation();
  const { autoLoadRemoteImages } = useContext(MarkdownActionsContext);
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null);
  const [failedSrc, setFailedSrc] = useState<string | null>(null);

  const label =
    alt ||
    t("sessionManager.remoteImage", {
      defaultValue: "远程图片",
    });

  // 加载失败退化为链接
  if (failedSrc === src) {
    return (
      <ExternalLink url={src}>{renderText(label, searchQuery)}</ExternalLink>
    );
  }

  if (autoLoadRemoteImages || loadedSrc === src) {
    return (
      <img
        src={src}
        alt={alt}
        title={src}
        loading="lazy"
        decoding="async"
        referrerPolicy="no-referrer"
        onError={() => setFailedSrc(src)}
        className="my-2 block max-h-80 max-w-full rounded-[8px] border border-border object-contain"
      />
    );
  }

  const loadLabel = t("sessionManager.reader.image.loadRemote", {
    defaultValue: "加载远程图片",
  });
  return (
    <button
      type="button"
      title={src}
      aria-label={`${loadLabel}: ${label}`}
      onClick={() => setLoadedSrc(src)}
      className="my-2 flex max-w-full flex-col items-start rounded-[8px] border border-dashed border-border-strong bg-subtle px-3 py-2 text-left text-caption text-fg-2 transition-colors hover:text-fg-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <span className="max-w-full truncate font-medium">
        {renderText(label, searchQuery)}
      </span>
      <span className="text-fg-3">{loadLabel}</span>
    </button>
  );
};
