import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import McpFormModal from "@/components/mcp/McpFormModal";
import { McpDiscoverView } from "@/components/mcp/McpDiscoverView";
import { SkillsPage } from "@/components/skills/SkillsPage";
import { SkillImportDialog } from "@/components/skills/SkillImportDialog";
import { RepoManagerContainer } from "@/components/skills/panel/SkillRepoManager";
import type { SkillsPageProps } from "@/components/skills/discovery/skillDiscoveryData";
import { useAllMcpServers } from "@/hooks/useMcp";
import { useImportSkillsFromApps, useInstallSkillsFromZip } from "@/hooks/useSkills";
import { skillsApi, type UnmanagedSkill } from "@/lib/api/skills";
import type { McpCatalogEntry } from "@/config/mcpCatalog";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { ProfileResourceDialog } from "./ProfileResourceDialog";

export type ProfileResourceAction = "mcp-create" | "mcp-market" | "skills-market" | "skills-import";

export function ProfileMcpAddDialog({ market, onSelected, onClose }: {
  market: boolean;
  onSelected: (ids: string[]) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const servers = useAllMcpServers();
  const [preset, setPreset] = useState<McpCatalogEntry | undefined>();
  const [editingId, setEditingId] = useState<string | undefined>();
  if (!servers.data) return <ProfileResourceDialog title={t("profiles.resources.mcpMarket", { defaultValue: "MCP market" })} onClose={onClose}>
    <div className="px-6 py-5" role={servers.isError ? "alert" : "status"}>
      {servers.isError ? <Button variant="neutral" onClick={() => void servers.refetch()}>{t("common.retry")}</Button> : t("common.loading")}
    </div>
  </ProfileResourceDialog>;
  if (!market || preset || editingId) {
    return <McpFormModal
      presentation="dialog"
      libraryOnly
      hideDeployment
      defaultEnabledApps={[]}
      editingId={editingId}
      initialData={editingId ? servers.data?.[editingId] : undefined}
      existingServers={servers.data ?? {}}
      initialPreset={editingId ? undefined : preset}
      onSavedIds={onSelected}
      onSave={onClose}
      onClose={
        editingId
          ? () => setEditingId(undefined)
          : preset
            ? () => setPreset(undefined)
            : onClose
      }
    />;
  }
  return <ProfileResourceDialog title={t("profiles.resources.mcpMarket", { defaultValue: "MCP market" })} onClose={onClose}>
    <div className="flex min-h-0 flex-1 flex-col overflow-auto px-6 pb-5">
      <McpDiscoverView
        existingServers={servers.data ?? {}}
        onInstall={setPreset}
        onEdit={setEditingId}
      />
    </div>
  </ProfileResourceDialog>;
}

export function ProfileSkillAddDialog({ market, onSelected, onClose }: {
  market: boolean;
  onSelected: (ids: string[]) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const writeLock = useRef(false);
  const [unmanaged, setUnmanaged] = useState<UnmanagedSkill[] | null>(null);
  const [reposOpen, setReposOpen] = useState(false);
  const importMutation = useImportSkillsFromApps();
  const zipMutation = useInstallSkillsFromZip();
  const reportError = (error: unknown) => toast.error(extractErrorMessage(error) || t("common.error"));
  const runWrite = async (write: () => Promise<void>) => {
    if (writeLock.current) return;
    writeLock.current = true;
    setBusy(true);
    try { await write(); } catch (error) { reportError(error); }
    finally { writeLock.current = false; setBusy(false); }
  };
  const installTo: SkillsPageProps["installTo"] = async (install) => {
    const installed = await install(null);
    onSelected(installed.map((skill) => skill.id));
    return { installed, failures: [] };
  };
  const importZip = () => runWrite(async () => {
    const filePath = await skillsApi.openZipFileDialog();
    if (!filePath) return;
    const result = await zipMutation.mutateAsync({ filePath, currentApp: null });
    onSelected(result.installed.map((skill) => skill.id));
    if (result.skipped.length) {
      toast.warning(t("skills.installFromZip.skippedTitle", { count: result.skipped.length }), {
        description: result.skipped.map((item) => item.existingName).join(", "),
      });
    }
    if (result.installed.length) toast.success(t("skillsPage.toast.savedManyToLibrary", { count: result.installed.length }));
    else if (!result.skipped.length) toast.info(t("skills.installFromZip.noSkillsFound"));
  });
  const scanLocal = () => runWrite(async () => {
    const skills = await skillsApi.scanUnmanaged();
    if (skills.length) setUnmanaged(skills);
    else toast.info(t("skills.noUnmanagedFound"));
  });
  return <ProfileResourceDialog
    title={market ? t("profiles.resources.skillMarket", { defaultValue: "Skill market" }) : t("profiles.resources.importSkills", { defaultValue: "Import Skills" })}
    busy={busy || unmanaged !== null || reposOpen}
    onClose={onClose}
  >
    {market ? <SkillsPage
      libraryOnly
      visibleAppIds={[]}
      installTargets={[]}
      onInstallTargetsChange={() => {}}
      installTo={installTo}
      onShowInstalled={(id) => onSelected([id])}
      onOpenRepoManager={() => setReposOpen(true)}
      onEnableFailures={() => {}}
      onBusyChange={setBusy}
      renderViewTabs={(trailing) => <div className="px-6 pt-4">{trailing}</div>}
    /> : <div className="space-y-4 px-6 py-5">
      <p className="text-sm text-fg-2">{t("profiles.resources.skillImportHint", { defaultValue: "Import a Skill ZIP or copy existing local Skills into the library. No Agent is enabled by this import." })}</p>
      <div className="flex flex-wrap gap-2">
        <Button variant="neutral" disabled={busy} onClick={() => void importZip()}>{t("profiles.resources.importZip", { defaultValue: "Import ZIP" })}</Button>
        <Button variant="neutral" disabled={busy} onClick={() => void scanLocal()}>{t("profiles.resources.importLocal", { defaultValue: "Import local Skills" })}</Button>
      </div>
    </div>}
    {unmanaged && <SkillImportDialog
      skills={unmanaged}
      visibleAppIds={[]}
      libraryOnly
      isImporting={busy}
      onClose={() => { if (!writeLock.current) setUnmanaged(null); }}
      onImport={(imports) => void runWrite(async () => {
        const imported = await importMutation.mutateAsync(imports);
        onSelected(imported.map((skill) => skill.id));
        setUnmanaged(null);
        toast.success(t("skills.importSuccess", { count: imported.length }));
      })}
    />}
    {reposOpen && <RepoManagerContainer presentation="dialog" onClose={() => setReposOpen(false)} />}
  </ProfileResourceDialog>;
}
