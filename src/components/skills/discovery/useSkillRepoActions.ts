import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { useAddSkillRepo, useRemoveSkillRepo } from "@/hooks/useSkills";
import type { SkillRepo } from "@/lib/api/skills";
import { countRepoSkills } from "../RepoManagerPanel";
import { describeRepoFailures } from "../repoFailures";

/** 仓库的增删和停用（发现段的「仓库」弹层和仓库管理抽屉共用） */
export function useSkillRepoActions() {
  const { t } = useTranslation();
  const addRepoMutation = useAddSkillRepo();
  const removeRepoMutation = useRemoveSkillRepo();

  const addRepo = async (repo: SkillRepo) => {
    const discovery = await addRepoMutation.mutateAsync(repo);
    // 已入库但没读到（下载失败、不是压缩包…）：别报「识别到 0 个」，把原因说出来（#9812）
    const failures = discovery?.failures ?? [];
    if (failures.length > 0) {
      toast.warning(
        t("skillsPage.repoFail.title", {
          count: failures.length,
          repos: describeRepoFailures(failures, t),
        }),
        { closeButton: true },
      );
      return;
    }
    toast.success(
      t("skills.repo.addSuccess", {
        owner: repo.owner,
        name: repo.name,
        count: countRepoSkills(discovery?.skills ?? [], repo),
      }),
      { closeButton: true },
    );
  };

  const removeRepo = async (owner: string, name: string) => {
    try {
      await removeRepoMutation.mutateAsync({ owner, name });
      toast.success(t("skills.repo.removeSuccess", { owner, name }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  /** 勾掉 = 停用：add_skill_repo 是 INSERT OR REPLACE，带 enabled=false 写回即可 */
  const setRepoEnabled = async (repo: SkillRepo, enabled: boolean) => {
    try {
      await addRepoMutation.mutateAsync({ ...repo, enabled });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  return { addRepo, removeRepo, setRepoEnabled };
}
