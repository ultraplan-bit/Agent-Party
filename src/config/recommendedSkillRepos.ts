import type { SkillRepo } from "@/lib/api/skills";

export interface RecommendedSkillRepo {
  owner: string;
  name: string;
  branch: string;
  category: "official" | "engineering" | "cloud" | "security";
  descriptionKey: string;
  fallbackDescription: string;
}

/**
 * High-signal official and community SKILL.md repositories that users can add
 * with one click from the Repository Manager without slowing down initial sync.
 */
export const RECOMMENDED_SKILL_REPOS: readonly RecommendedSkillRepo[] = [
  {
    owner: "obra",
    name: "superpowers",
    branch: "main",
    category: "engineering",
    descriptionKey: "skills.repo.recommended.superpowers",
    fallbackDescription:
      "TDD, systematic debugging, planning, and subagent engineering workflows",
  },
  {
    owner: "vercel-labs",
    name: "agent-skills",
    branch: "main",
    category: "official",
    descriptionKey: "skills.repo.recommended.vercelAgentSkills",
    fallbackDescription:
      "Official Vercel React, Next.js, web design, and performance skills",
  },
  {
    owner: "google",
    name: "skills",
    branch: "main",
    category: "official",
    descriptionKey: "skills.repo.recommended.googleSkills",
    fallbackDescription:
      "Official Google and Google Cloud Agent Skills collection",
  },
  {
    owner: "huggingface",
    name: "skills",
    branch: "main",
    category: "official",
    descriptionKey: "skills.repo.recommended.huggingfaceSkills",
    fallbackDescription:
      "Hugging Face Hub CLI, dataset, training, and evaluation workflows",
  },
  {
    owner: "trailofbits",
    name: "skills",
    branch: "main",
    category: "security",
    descriptionKey: "skills.repo.recommended.trailofbitsSkills",
    fallbackDescription:
      "Security research, vulnerability auditing, and smart contract analysis",
  },
  {
    owner: "expo",
    name: "skills",
    branch: "main",
    category: "official",
    descriptionKey: "skills.repo.recommended.expoSkills",
    fallbackDescription:
      "Official Expo & React Native app structure, routing, and native UI skills",
  },
  {
    owner: "cloudflare",
    name: "skills",
    branch: "main",
    category: "cloud",
    descriptionKey: "skills.repo.recommended.cloudflareSkills",
    fallbackDescription:
      "Cloudflare Workers, Agents SDK, Durable Objects, R2, and D1 skills",
  },
  {
    owner: "microsoft",
    name: "skills",
    branch: "main",
    category: "cloud",
    descriptionKey: "skills.repo.recommended.microsoftSkills",
    fallbackDescription:
      "Official Azure SDK and Microsoft AI Foundry multi-language skill catalog",
  },
  {
    owner: "supabase",
    name: "agent-skills",
    branch: "main",
    category: "cloud",
    descriptionKey: "skills.repo.recommended.supabaseSkills",
    fallbackDescription:
      "Supabase platform and PostgreSQL query performance best practices",
  },
];

export function toSkillRepo(item: RecommendedSkillRepo): SkillRepo {
  return {
    owner: item.owner,
    name: item.name,
    branch: item.branch,
    enabled: true,
  };
}
