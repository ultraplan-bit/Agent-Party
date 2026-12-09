import {
  useDiscoverableSkills,
  useDiscoverableSkillsFailures,
  useSkillRepoTokenActions,
  useSkillRepoTokens,
  useSkillRepos,
} from "@/hooks/useSkills";
import { useSkillRepoActions } from "../SkillsPage";
import { RepoManagerPanel } from "../RepoManagerPanel";
export function RepoManagerContainer({ onClose, presentation }: { onClose: () => void; presentation?: "page" | "dialog" }) {
  const { data: repos = [] } = useSkillRepos();
  const { data: discoverable = [] } = useDiscoverableSkills();
  const { data: failures = [] } = useDiscoverableSkillsFailures();
  const { addRepo, removeRepo, setRepoEnabled } = useSkillRepoActions();
  const { data: repoTokens } = useSkillRepoTokens();
  const { setToken, deleteToken } = useSkillRepoTokenActions();
  return (
    <RepoManagerPanel
      presentation={presentation}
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
