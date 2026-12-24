import { installedIdOf } from "@/hooks/usePlugins";
import { type PluginEntry } from "@/lib/api/plugins";

export type PluginsView = "installed" | "discover" | "marketplaces";

/**
 * 发现页、市场页每页条数的选项。目录整份读进来（Claude Code 的官方目录有几千个插件），
 * 但只挂当前这一页的行，翻页、搜索时才换。
 */
export const PLUGIN_PAGE_SIZES = [20, 50, 100] as const;

export const DEFAULT_PLUGIN_PAGE_SIZE = 50;

/** 名字、显示名、市场、描述、分类、作者、标签里任一包含关键词（不分大小写）。 */
export function filterPlugins(
  entries: PluginEntry[],
  query: string,
): PluginEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return entries;
  return entries.filter((entry) =>
    [
      entry.id,
      entry.name,
      entry.displayName,
      entry.description,
      entry.category,
      entry.marketplace,
      entry.author,
      ...(entry.tags ?? []),
    ].some((field) => field?.toLowerCase().includes(q)),
  );
}

/** 已安装的条目缺描述、显示名或市场元数据时，用目录里同一 id 的补上。 */
export function withCatalogDetails(
  installed: PluginEntry[],
  catalog: PluginEntry[] | undefined,
): PluginEntry[] {
  if (!catalog?.length) return installed;
  const byId = new Map(catalog.map((entry) => [installedIdOf(entry), entry]));
  return installed.map((entry) => {
    const item =
      byId.get(entry.id) ??
      (entry.catalogId ? byId.get(entry.catalogId) : undefined);
    if (!item) return entry;
    return {
      ...entry,
      description: entry.description || item.description,
      displayName: entry.displayName || item.displayName,
      category: entry.category || item.category,
      author: entry.author || item.author,
      downloads: entry.downloads ?? item.downloads,
      stars: entry.stars ?? item.stars,
      homepage: entry.homepage || item.homepage,
      repositoryUrl: entry.repositoryUrl || item.repositoryUrl,
      license: entry.license || item.license,
      updatedAt: entry.updatedAt || item.updatedAt,
      tags: entry.tags?.length ? entry.tags : item.tags,
    };
  });
}

/** 发现 = 目录里还没装的。装、卸只改已安装列表，这里跟着变，不用重读目录。 */
export function availableFromCatalog(
  catalog: PluginEntry[],
  installed: PluginEntry[],
): PluginEntry[] {
  const ids = new Set<string>();
  for (const entry of installed) {
    ids.add(entry.id);
    if (entry.catalogId) ids.add(entry.catalogId);
  }
  return catalog.filter((entry) => !ids.has(installedIdOf(entry)));
}

export function pluginLabel(entry: PluginEntry) {
  return entry.displayName || entry.name;
}
