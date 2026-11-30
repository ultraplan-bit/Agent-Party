import {
  useDiscoverableSkills,
  useDiscoverableSkillsFailures,
  useSkillRepoTokenActions,
  useSkillRepoTokens,
  useSkillRepos,
} from "@/hooks/useSkills";
import { useSkillRepoActions } from "../SkillsPage";
import { RepoManagerPanel } from "../RepoManagerPanel";
export function RepoManagerContainer({ onClose }: { onClose: () => void }) {
  const { data: repos = [] } = useSkillRepos();
  const { data: discoverable = [] } = useDiscoverableSkills();
  const { data: failures = [] } = useDiscoverableSkillsFailures();
  const { addRepo, removeRepo, setRepoEnabled } = useSkillRepoActions();
  const { data: repoTokens } = useSkillRepoTokens();
  const { setToken, deleteToken } = useSkillRepoTokenActions();
  return (
    <RepoManagerPanel
      repos={repos}
      skills={discoverable}
      failures={failures}
      onAdd={addRepo}
      onRemove={removeRepo}
      onToggle={setRepoEnabled}
      tokens={{
        hosts: repoTokens?.hosts ?? [],
        secureStorage: repoTokens?.secureStorage ?? true,
        onSave: setToken,
        onRemove: deleteToken,
      }}
      onClose={onClose}
    />
  );
}
