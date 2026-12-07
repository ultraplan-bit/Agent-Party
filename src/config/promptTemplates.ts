export interface BuiltinPromptTemplate {
  id: string;
  /** i18n key suffix under `prompts.discover.templates.<id>` */
  i18nKey: string;
  tags: string[];
  content: string;
}

/**
 * Curated general-purpose engineering collaboration templates.
 * Intentionally excludes any jailbreak or offensive/red-team prompt packs.
 */
export const BUILTIN_PROMPT_TEMPLATES: readonly BuiltinPromptTemplate[] = [
  {
    id: "builtin-code-review",
    i18nKey: "codeReview",
    tags: ["review", "quality"],
    content: `# Code Review Guidelines

When reviewing code changes:
1. Prioritize correctness, concurrency/race conditions, error handling, security boundaries, and data integrity over stylistic preferences.
2. Verify that changes satisfy stated requirements without introducing breaking API or behavioral regressions.
3. Point to exact file paths and line numbers, explain concrete failure scenarios, and propose minimal, idiomatic fixes.
4. Call out missing edge-case tests and verify existing tests still cover modified paths.
5. Keep feedback direct, constructive, and ordered from highest severity to minor nits.`,
  },
  {
    id: "builtin-safe-refactor",
    i18nKey: "safeRefactor",
    tags: ["refactor", "architecture"],
    content: `# Incremental Safe Refactoring

When refactoring existing code:
1. Read all call sites and related tests before modifying any signature or module boundary.
2. Preserve observable behavior unless an explicit behavioral change was requested.
3. Prefer small, composable steps that keep the build and test suite green after every step.
4. Eliminate duplication only when the abstraction reduces cognitive load and matches the repository's existing conventions.
5. Avoid unrelated formatting churn or speculative abstractions for hypothetical future requirements.`,
  },
  {
    id: "builtin-testing-edge-cases",
    i18nKey: "testing",
    tags: ["testing", "quality"],
    content: `# Testing & Edge-Case Discipline

When writing or updating tests:
1. Test observable behavior and contracts rather than private implementation details.
2. Cover happy paths, empty/boundary inputs, invalid states, error propagation, and concurrency/idempotency where relevant.
3. Keep tests deterministic: isolate filesystem, clock, network, and global state.
4. When fixing a bug, add a regression test that fails before the fix and passes afterward.
5. Report exact commands executed and any skipped or unverified checks faithfully.`,
  },
  {
    id: "builtin-technical-docs",
    i18nKey: "docs",
    tags: ["docs", "writing"],
    content: `# Technical Documentation & Comments

When authoring documentation or code comments:
1. Explain *why* non-obvious decisions, invariants, and trade-offs exist rather than restating what the code visibly does.
2. Keep architecture overviews, configuration examples, and CLI snippets synchronized with the actual source code.
3. Structure guides with clear prerequisites, minimal runnable examples, and explicit failure/recovery steps.
4. Use concise, unambiguous terminology consistent with the codebase.`,
  },
  {
    id: "builtin-zh-engineering-collab",
    i18nKey: "zhCollab",
    tags: ["workflow", "zh"],
    content: `# 简洁中文工程协作规范

1. 默认使用清晰、直接的简体中文沟通，代码标识符、命令与报错原文保持原样。
2. 动手修改前先阅读相关源码与调用路径，先给结论与最小完整改动方案，再直接实施。
3. 严格控制改动范围：不做无关重构、不引入未经讨论的新依赖、不擅自修改无关文件。
4. 每次修改后运行与改动相称的类型检查、单元测试或构建验证，如实汇报命令与结果。
5. 遇到产品行为歧义或高风险不可逆操作时，先简明列出选项并等待确认，不自行猜测。`,
  },
  {
    id: "builtin-root-cause-debugging",
    i18nKey: "debugging",
    tags: ["debugging", "workflow"],
    content: `# Root-Cause Debugging Protocol

When diagnosing a defect:
1. Reproduce the failure reliably or trace the exact execution path from entry point to failure site before proposing edits.
2. Form explicit hypotheses and verify them against logs, state, or minimal targeted tests.
3. Fix the underlying root cause instead of masking symptoms with defensive catch-all fallbacks.
4. Check sibling code paths for the same class of defect.
5. Add a targeted regression test and re-run the relevant test suite to confirm the fix.`,
  },
  {
    id: "builtin-architecture-rfc",
    i18nKey: "architecture",
    tags: ["architecture", "planning"],
    content: `# Architecture & Design Review

When designing a new feature or subsystem:
1. Clarify user goals, non-goals, constraints, and compatibility boundaries upfront.
2. Map out data models, state ownership, error paths, and security/privacy boundaries explicitly.
3. Compare at most 2-3 viable designs, state the recommended approach clearly, and explain the key trade-offs.
4. Break implementation into independently verifiable milestones with clear acceptance criteria.`,
  },
];
