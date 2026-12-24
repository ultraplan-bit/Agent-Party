import { useCallback, useEffect, useRef, useState } from "react";
import type { AppId } from "@/lib/api/types";
import { useToggleSkillApp } from "@/hooks/useSkills";
import { APP_IDS_WITH, appHas } from "@/config/appSpecs";

const STORAGE_KEY = "agent-party:skills:install-to";
const DEFAULT_TARGETS: AppId[] = ["claude", "codex"];

export interface UseSkillInstallTargetsOptions {
  /** 锁定的安装目标（如纯资源库 `[]`），不允许更改 */
  fixedTargets?: readonly AppId[];
  /** 非持久化模式的初始目标（如 Agent 页签默认 `[agentApp]`，允许切换为仅存资源库 `[]`） */
  defaultTargets?: readonly AppId[];
  /** 是否持久化到 localStorage（默认 true；Agent 页签内设为 false，避免覆盖全局选择） */
  persist?: boolean;
}

function readStored(): AppId[] | null {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return null;
    const apps = parsed.filter((app): app is AppId => appHas(app, "skills"));
    return apps;
  } catch {
    return null;
  }
}

function writeStored(apps: AppId[]) {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(apps));
  } catch {
    // 只是记住上次的选择，存不了不影响安装
  }
}

/**
 * 「安装到」：发现、ZIP、备份恢复共用目标；空选择仅保存到资源库。
 * 后端 install_skill_unified 只收一个应用，所以先装到第一个、再逐个启用其余的，不是原子的。
 */
export function useSkillInstallTargets(
  visibleAppIds: readonly AppId[],
  options?: UseSkillInstallTargetsOptions,
) {
  const persist = options?.persist ?? true;
  const fixedTargets = options?.fixedTargets;
  const defaultTargets = options?.defaultTargets;
  const defaultTargetsKey = defaultTargets ? defaultTargets.join(",") : "";

  const [stored, setStored] = useState<AppId[]>(() =>
    persist
      ? (readStored() ?? DEFAULT_TARGETS)
      : [...(defaultTargets ?? DEFAULT_TARGETS)],
  );
  const prevDefaultKeyRef = useRef(defaultTargetsKey);
  useEffect(() => {
    if (!persist && prevDefaultKeyRef.current !== defaultTargetsKey) {
      prevDefaultKeyRef.current = defaultTargetsKey;
      setStored([...(defaultTargets ?? DEFAULT_TARGETS)]);
    }
  }, [persist, defaultTargetsKey, defaultTargets]);

  const toggleMutation = useToggleSkillApp();

  // 隐藏的应用不参与安装；空选择不会偷偷启用其他应用。
  // 当传入 fixedTargets 时（如纯资源库固定 `[]`），直接使用它。
  const targets =
    fixedTargets !== undefined
      ? APP_IDS_WITH.skills.filter(
          (app) => fixedTargets.includes(app) && visibleAppIds.includes(app),
        )
      : APP_IDS_WITH.skills.filter(
          (app) => stored.includes(app) && visibleAppIds.includes(app),
        );

  const setTargets = useCallback(
    (apps: AppId[]) => {
      if (fixedTargets !== undefined) return;
      setStored(apps);
      if (persist) {
        writeStored(apps);
      }
    },
    [fixedTargets, persist],
  );

  /**
   * 先用 first 应用调用 install，再把其余应用逐个打开。
   * 返回装好的 Skill 和没能启用的应用（不抛错；install 本身失败才抛）。
   */
  const installTo = async <T extends { id: string }>(
    install: (firstApp: AppId | null) => Promise<T[]>,
    apps: AppId[] = targets,
  ) => {
    const [first, ...rest] = apps.filter((app) => visibleAppIds.includes(app));
    const installed = await install(first ?? null);
    const failures: Array<{ id: string; app: AppId; error: unknown }> = [];
    for (const skill of installed) {
      for (const app of rest) {
        try {
          await toggleMutation.mutateAsync({
            id: skill.id,
            app,
            enabled: true,
          });
        } catch (error) {
          failures.push({ id: skill.id, app, error });
        }
      }
    }
    return { installed, failures };
  };

  return { targets, setTargets, installTo };
}
