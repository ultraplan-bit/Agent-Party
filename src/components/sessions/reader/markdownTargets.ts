import { fileUrlToPath } from "./PathChip";
import {
  type MarkdownNode,
  childNodes,
  type LinkReferences,
} from "./markdownParsing";

// `[docs](<https://example.com/page>)` 是合法 Markdown，但 lezer 的 URL 节点
// 文本带着尖括号，需要先剥掉再做协议校验。
const stripAngleBrackets = (value: string) => {
  const trimmed = value.trim();
  return trimmed.length > 1 && trimmed.startsWith("<") && trimmed.endsWith(">")
    ? trimmed.slice(1, -1).trim()
    : trimmed;
};

export const safeExternalUrl = (value: string) => {
  const url = stripAngleBrackets(value);
  if (/^(https?:|mailto:)/i.test(url)) return url;
  if (/^www\./i.test(url)) return `https://${url}`;
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(url)) return `mailto:${url}`;
  return null;
};

const safeRemoteImageUrl = (value: string) => {
  const candidate = stripAngleBrackets(value);
  const normalized = /^www\./i.test(candidate)
    ? `https://${candidate}`
    : candidate;

  try {
    const url = new URL(normalized);
    return url.protocol === "http:" || url.protocol === "https:"
      ? normalized
      : null;
  } catch {
    return null;
  }
};

// 本地路径：`file://` URL，或绝对路径（POSIX、`~/`、Windows 盘符）。
// 相对路径无法可靠解析，仍按字面输出。
const localPathTarget = (value: string) => {
  const target = stripAngleBrackets(value);
  if (/^file:\/\//i.test(target)) {
    const path = fileUrlToPath(target);
    return path ? path : null;
  }
  if (/^(\/(?!\/)|~\/|[A-Za-z]:[\\/])/.test(target)) return target;
  return null;
};

type LinkTarget =
  | { kind: "external"; url: string }
  | { kind: "path"; path: string };

const resolveLinkTargetValue = (value: string): LinkTarget | null => {
  const url = safeExternalUrl(value);
  if (url) return { kind: "external", url };
  const path = localPathTarget(value);
  return path ? { kind: "path", path } : null;
};

type ImageTarget =
  | { kind: "remote"; src: string }
  | { kind: "path"; path: string };

const resolveImageTargetValue = (value: string): ImageTarget | null => {
  const src = safeRemoteImageUrl(value);
  if (src) return { kind: "remote", src };
  const path = localPathTarget(value);
  return path ? { kind: "path", path } : null;
};

const normalizeReferenceLabel = (value: string) => {
  const label =
    value.startsWith("[") && value.endsWith("]") ? value.slice(1, -1) : value;
  return label.trim().replace(/\s+/g, " ").toLowerCase();
};

// 链接可见文本的区间：前两个 LinkMark 之间。URL、title 以及它们之间的
// 空白都在区间之外，不能混进 label。
export const getLinkLabelRange = (node: MarkdownNode) => {
  const marks = childNodes(node).filter((child) => child.name === "LinkMark");
  return marks.length >= 2 ? { from: marks[0].to, to: marks[1].from } : null;
};

export const getLinkLabelSource = (node: MarkdownNode, source: string) => {
  const range = getLinkLabelRange(node);
  return range ? source.slice(range.from, range.to) : "";
};

const getReferenceLabel = (node: MarkdownNode, source: string) => {
  const labelNode = node.getChild("LinkLabel");
  const explicitLabel = labelNode
    ? normalizeReferenceLabel(source.slice(labelNode.from, labelNode.to))
    : "";

  // Collapsed and shortcut references use their source label, not the rendered
  // text. Formatting markers are part of the CommonMark reference key.
  return (
    explicitLabel || normalizeReferenceLabel(getLinkLabelSource(node, source))
  );
};

export const collectLinkReferences = (root: MarkdownNode, source: string) => {
  const references = new Map<string, string>();

  const visit = (node: MarkdownNode) => {
    if (node.name === "LinkReference") {
      const labelNode = node.getChild("LinkLabel");
      const urlNode = node.getChild("URL");
      if (labelNode && urlNode) {
        const label = normalizeReferenceLabel(
          source.slice(labelNode.from, labelNode.to),
        );
        const target = source.slice(urlNode.from, urlNode.to);
        if (
          !references.has(label) &&
          (resolveLinkTargetValue(target) || resolveImageTargetValue(target))
        ) {
          references.set(label, target);
        }
      }
    }

    childNodes(node).forEach(visit);
  };

  visit(root);
  return references;
};

const getTargetSource = (
  node: MarkdownNode,
  source: string,
  linkReferences: LinkReferences,
) => {
  const urlNode = node.getChild("URL");
  return urlNode
    ? source.slice(urlNode.from, urlNode.to)
    : linkReferences.get(getReferenceLabel(node, source));
};

export const resolveLinkTarget = (
  node: MarkdownNode,
  source: string,
  linkReferences: LinkReferences,
) => {
  const target = getTargetSource(node, source, linkReferences);
  return target ? resolveLinkTargetValue(target) : null;
};

export const resolveImageTarget = (
  node: MarkdownNode,
  source: string,
  linkReferences: LinkReferences,
) => {
  const target = getTargetSource(node, source, linkReferences);
  return target ? resolveImageTargetValue(target) : null;
};
