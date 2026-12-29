# Contributing to Agent Party

> [中文版本](#贡献指南)

Thank you for your interest in contributing to Agent Party! Please read our [Code of Conduct](./CODE_OF_CONDUCT.md) before participating.

## How to Contribute

There are many ways to contribute:

- **Report bugs** — Found something broken? [Open a bug report](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=bug_report.yml).
- **Suggest features** — Have an idea? [Submit a feature request](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=feature_request.yml).
- **Improve docs** — Spot a typo or missing info? [Report a doc issue](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=doc_issue.yml).
- **Contribute code** — Fix bugs or implement features via pull requests.
- **Translate** — Help us improve translations for Simplified Chinese, Traditional Chinese, English, German, Japanese, Korean, Turkish, and Russian.

> **Security vulnerabilities**: Please do NOT use public issues. See our [Security Policy](./SECURITY.md) instead.

## Development Setup

### Prerequisites

- **Node.js** 20.19+ or 22.12+ (`.node-version` at the repository root is 22.12.0)
- **pnpm** 10: the version is pinned by the `packageManager` field in `package.json`; run `corepack enable` once and that version is used automatically. To upgrade pnpm, edit this field directly (Dependabot no longer does it)
- **Rust** 1.95: pinned by `rust-toolchain.toml`; rustup installs it automatically on the first build
- Platform-specific [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/): Windows needs the Microsoft C++ Build Tools and WebView2 (usually preinstalled on Windows 10/11); macOS needs the Xcode Command Line Tools; on Debian / Ubuntu you can use the install command from CI:

  ```bash
  sudo apt-get install build-essential pkg-config libssl-dev libgtk-3-dev librsvg2-dev \
    libayatana-appindicator3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev
  ```

- The Tauri CLI is a dev dependency installed by `pnpm install`; no global install is needed

### Quick Start

```bash
# Install dependencies
pnpm install

# Start development server with hot reload
pnpm dev
```

`pnpm dev` first starts Vite on `http://localhost:3000`, then opens the Tauri window. If port 3000 is already in use, it fails with an error instead of switching to another port.

### Useful Commands

| Command | Description |
|---------|-------------|
| `pnpm dev` | Start dev server (hot reload) |
| `pnpm build` | Production build and packaging |
| `pnpm build:renderer` | Build the frontend only, output to `dist/` |
| `pnpm typecheck` | TypeScript type checking (strict; unused imports or parameters are errors) |
| `pnpm format` | Format `src/` and `tests/` with Prettier |
| `pnpm format:check` | Check code formatting in `src/` and `tests/` |
| `pnpm test:unit` | Run frontend unit tests |
| `pnpm test:unit:watch` | Run frontend unit tests in watch mode |

Rust backend commands (run inside `src-tauri/`):

```bash
cd src-tauri
cargo fmt                     # Format Rust code
cargo clippy --all-targets -- -D warnings   # Clippy check (same as CI, warnings are errors)
cargo test --features test-hooks                    # Run the backend regression suite
cargo test --features test-hooks some_test_name      # Run tests matching a name
```

> On a fresh clone where the frontend has never been built, first run `mkdir -p dist` (or `pnpm build:renderer`) at the repository root. Otherwise, cargo commands under `src-tauri` fail to compile because the frontend output directory is missing.

### Local Build

Run `pnpm build` for local installers or `pnpm tauri build --debug` for a debug build. The default configuration disables updater artifacts, so local builds do not require a release signing key.

Before publishing signed updates for this project, configure the repository variable `TAURI_SIGNING_PUBLIC_KEY` and secret `TAURI_SIGNING_PRIVATE_KEY`. The release workflow uses this repository's GitHub release endpoint and fails if its signing configuration is missing. Configuring these values does not authorize publishing a release.

## Testing

**Frontend**: vitest runs `*.test.ts(x)` under `tests/` and `src/`; Tauri calls are mocked with MSW (see `tests/msw/`); component tests use @testing-library/react.

**Backend**: unit tests live next to the source (`#[cfg(test)]`), and integration tests are modules of the single test binary in `src-tauri/tests/integration/` (register new ones in its `main.rs`; every top-level file under `tests/` would link the whole app again). CI runs `cargo nextest run --features test-hooks` on Linux, macOS, and Windows. The file-transaction test helpers explicitly mock CPA lifecycle readiness; the separate `cpa::native_tests` suite uses the real pinned core.

> **Isolate your real config**: some backend tests read and write directories such as `~/.agent-party` and `~/.codex`. When running them locally, point `AGENT_PARTY_TEST_HOME` at a temporary directory:
>
> ```bash
> AGENT_PARTY_TEST_HOME="$(mktemp -d)" cargo test --features test-hooks
> ```
>
> Set only this variable, not `HOME`: changing `HOME` also changes the default Cargo and rustup directories, which triggers a full rebuild.

On Windows, the Codex catalog path, Grok session traversal, and Skill sync tests create directory symlinks in the temporary directory. Windows error 1314 during fixture setup means the test process lacks permission to create those links. Rerun the affected tests in an environment that allows directory symlinks.

## Architecture

### System Overview

```
Frontend (React + TypeScript)
  Components ── Hooks ── TanStack Query ── src/lib/api
                              │ Tauri IPC (invoke)
Backend (Tauri 2 + Rust)
  Commands ─► Services ─┬─► DAO ─► SQLite (~/.agent-party/agent-party.db)
                        ├─► Live config writers (atomic write)
                        │     ~/.claude, ~/.codex, ~/.gemini, ...
                        └─► Local gateway (proxy/) → CPA (cpa/)
                              protocol conversion, retries, usage archive
```

### Core Design

- **SSOT** (single source of truth): providers, MCP, prompts, Skills, projects, usage, and other data are all stored in `~/.agent-party/agent-party.db` (SQLite)
- **Current database format**: schema version 34. Empty databases initialize the current tables. Startup initializes the default Skill repositories once, preserving existing selections and the initialization marker; existing databases must use the current format. Unsupported versions fail explicitly without migration, backfill, deletion, or replacement.
- **Device-level settings**: settings that belong to this machine only, such as directory overrides and backup policy, are stored in `~/.agent-party/settings.json` and are not cloud-synced
- **Two write modes**: for switch-mode tools (such as Claude Code and Codex), direct switching updates provider-owned fields in the live config while preserving unrelated settings, without backfilling the previous live config into the previous provider; for coexist-mode tools (such as OpenCode and Hermes), all providers coexist in a single live file and nothing is backfilled. Each tool's mode is the `additive` flag of its `AppSpec` in `src-tauri/src/app_config.rs`. The flag does not cover launch-only cards, which write no config file and only open a terminal with the card's settings: Antigravity CLI (`additive` is false, yet it is not switch-mode) and GitHub Copilot CLI's official sign-in card (Copilot is `additive`, but only its bring-your-own-model cards coexist)
- **Atomic writes**: all live configs are written via "temp file + rename" to avoid corruption
- **Concurrency safety**: the database connection is protected by a Mutex to avoid race conditions
- **Layered architecture**: Commands (parameter validation and forwarding) → Services (business logic) → DAO → Database; the Commands layer stays thin
- **Local routing**: a separate path from "writing live configs" that takes over requests from Claude Code, Codex, Gemini CLI, and Grok Build on the local machine (Claude Desktop also routes through it when "Model Mapping" is selected), using CPA for forwarding, protocol conversion and retry selection while Agent Party archives usage and owns native configuration transactions

### Core Components

- **Application shell**: `src/App.tsx` composes pages and dialogs; `src/components/shell/` owns page layout, while `src/hooks/useApp*.ts` owns startup, navigation, native window behavior, and backend event subscriptions.
- **Provider editor**: `ProviderForm.tsx` coordinates the draft and save flow; its adjacent Agent editor hooks, field components, and `helpers/providerForm*.ts` separate editing, validation, and payload construction.
- Provider lists share card types and launcher actions in `components/providers/presentation.ts`. The adjacent `presentation/switchSections.ts` handles direct, route and stack views. `additiveSections.ts` groups providers that coexist in an Agent's config and defines their actions.
- Provider and DSH account cards share their badges through `CardChipBadge.tsx`. The provider card owns its account queries and expansion state.
- `mode/stack/models.rs` builds the models that Stack publishes to each client. `mode/stack.rs` manages membership and resolves incoming model IDs.
- The privacy filter selects candidate rules in `privacy_filter/secrets/keyword_gate.rs` before checking for secrets. The Grok subscription service decodes billing frames in `subscription_grok/billing_response.rs`.
- Rust provider fields live in `provider.rs`. The cross-app configuration and its projections live in `provider/universal.rs`, and OpenCode's native configuration types live in `provider/opencode.rs`.
- `database/dao/providers_seed.rs` owns official presets, first-time initialization and explicit additions. A new database marks its presets as pending when it creates its tables. Startup adds them after importing native settings. An existing database without that marker skips initialization. Users can add a deleted preset again.
- **Preset selection**: `ProviderPresetSelector.tsx` owns step registration and the selected preset bar; `PresetPicker.tsx` owns search and category selection, while `PresetVersionSwitch.tsx` owns version confirmation and form edit tracking. `PresetIdentity.tsx` shares icons and routing badges.
- **Pi / OMP editor**: `forms/PiProviderForm.tsx` composes the form; `forms/pi/` owns configuration drafts, model editing, native JSON/YAML synchronization, and submission validation.
- **ProviderService**: provider CRUD, switching, live config writes, and sorting
- **Claude Desktop import**: `services/provider/claude_desktop_import.rs` converts current Claude providers and maps their models; the command only adapts the database task. Import does not restore deleted official presets.
- **Provider account lines**: `ProviderCard.tsx` owns account queries, quota selection and expansion; `ProviderCardAccountLines.tsx` renders Codex, Copilot and xAI account subtitles.
- **McpService**: MCP server management, importing from each tool, and syncing to live files
- **SkillService / PromptService**: installing and syncing Skills, and each tool's prompt files
- **ProfileService**: saving and switching project snapshots
- **Profile operations** in `services/profile/` cover payloads, model configuration, snapshots, editing, and application. Each supported Agent page hosts its own profile controls. A shared lock serializes profile changes and connection edits.
- **Project profile deployment**: `services/project_profile/` groups model selection, instructions, MCP, Skills, file safety, and deployment planning; `deploy.rs` keeps the apply order and rollback orchestration together. Tests live under the corresponding feature's `tests/` directory.
- **Tool runtime**: `tool_runtime/` owns CLI discovery, local version probes, process execution, shell/environment handling, and output decoding. Commands retain application-facing tool management and installation policy.
- **ProxyService**: starting and stopping the local routing service, and toggling local routing per tool
- **session_manager module**: scanning, browsing, and resuming each tool's session history
- **Session content search**: `session_manager/search.rs` owns the shared index state, locking and background synchronization; `search/index.rs` keeps SQL/FTS transactions together, while `search/text.rs` handles text collection and Unicode highlights.
- **Codex sessions**: `session_manager/providers/codex/` separates scanning and titles from rollout parsing. The parser keeps one state owner while message and tool handlers live in dedicated modules; `codex_items/` separates borrowed content decoding from command and output parsing.
- **Pi / OMP sessions**: `session_manager/providers/pi.rs` retains the shared dialect and scan/load/delete entry points. `pi/discovery.rs` owns roots, enumeration and source validation; `pi/tree.rs` owns the session tree, summaries and active transcript.
- **Codex live writes**: `services/provider/codex_direct.rs` owns authentication preparation and the file transaction; `codex_direct/plan.rs` computes the in-memory projection and contract, while `catalog.rs` handles aggregated model catalogs and sub-agent options.
- **Codex config projection**: `live/project/codex.rs` owns row projection and catalog pointers; `codex/routes.rs` parses routes and credential sources, while `codex/patch.rs` applies the TOML changes and validates the effective route.
- **Codex official models**: `services/provider/codex_official_models.rs` owns the cache, injected environment and background refresh state; `codex_official_models/sources.rs` handles native version discovery and HTTP fetching.
- **Deep-link confirmation**: `DeepLinkImportDialog.tsx` owns request queues and import lifecycle; `components/deeplink/` contains resource confirmations and the provider's masked configuration preview.
- **Usage statistics**: `services/usage_stats/` separates summaries, trends, breakdowns, request logs, filters, deduplication, and pricing. Request counts retain their connection-scoped cache, and SQL filters are shared by the relevant queries.
- **Usage dashboard**: `UsageDashboard.tsx` owns filtering state, refresh/sync, pagination and layout; `UsageFilterMenus.tsx` contains the provider/model menu and log display controls, keeping model queries scoped to expanded submenus.
- **Tray panel**: `tray_panel.rs` owns window state and IPC; `tray_panel/` contains platform implementations and texts. The frontend `TrayPanel.tsx` retains interaction and layout state, with display controls and quotas in adjacent components.
- **Account authentication**: `services/workbuddy_account/` separates account coordination from native credentials and reauthentication; `quota/` separates authenticated IPC from response parsing, with quota locks and caching in `quota.rs`. `services/kimi_oauth/` keeps the login state machine together and separates native account operations from HTTP and response parsing.
- **SpeedtestService**: endpoint latency testing
- **database/backup.rs**: database import/export and backup rotation

### Tech Stack

**Frontend**: React 18 · TypeScript · Vite 7 · TailwindCSS 3.4 · shadcn/ui (Radix) · TanStack Query v5 · react-hook-form + zod · react-i18next · @dnd-kit · CodeMirror 6 · Recharts

**Backend**: Tauri 2 · Rust · tokio · serde · rusqlite (bundled SQLite) · axum / hyper / reqwest (local routing) · rquickjs (usage scripts) · Tauri plugins updater / process / dialog / store / log / deep-link / single-instance / window-state / opener

**Testing**: vitest · MSW · @testing-library/react · cargo test (serial_test, tempfile)

### Project Structure

```
├── src/                      # Frontend (React + TypeScript)
│   ├── components/           # One directory per feature: providers, mcp, prompts, skills, sessions,
│   │                         #   proxy, usage, profiles, hermes, openclaw, workspace, settings, ui, etc.
│   ├── config/               # Provider presets per tool (*ProviderPresets.ts), MCP presets
│   ├── hooks/                # Custom hooks (business logic)
│   ├── lib/api/              # Tauri invoke wrappers (lib/query/ holds the TanStack Query config)
│   ├── i18n/locales/         # UI strings (zh / zh-TW / en / de / ja / ko / tr / ru)
│   ├── icons/                # Provider icons (index is maintained by hand)
│   ├── types.ts              # Public re-exports of domain types
│   └── types/ utils/ contexts/
├── src-tauri/                # Backend (Rust)
│   ├── src/
│   │   ├── lib.rs            # Plugins, tray, command registration
│   │   ├── commands/         # Tauri command layer (one file per domain)
│   │   ├── services/         # Business logic layer
│   │   ├── database/         # Current schema (schema.rs), backup (backup.rs), DAO (dao/)
│   │   ├── proxy/            # Local HTTP boundary, native model catalogs and request protection
│   │   ├── mcp/              # MCP sync for each tool
│   │   ├── session_manager/  # Session scanning and terminal resume
│   │   ├── deeplink/         # agentparty:// protocol
│   │   └── *_config.rs, pi_config/  # Live config read/write for each tool
│   └── tests/                # Backend integration tests
├── tests/                    # Frontend tests (vitest)
├── docs/                     # Documentation index, manuals, guides, integrations, design, archive
├── flatpak/                  # Flatpak manifest and build notes
└── assets/                   # Screenshots and partner assets
```

## Code Style

- **Frontend**: Prettier for formatting (`src/` only, default config), strict TypeScript (`pnpm typecheck`); the project does not use ESLint
- **Backend**: `cargo fmt` for formatting, `cargo clippy --all-targets -- -D warnings` for linting
- **Tauri 2 commands**: the command name is the Rust function name and stays snake_case; when calling `invoke` from the frontend, write argument names in camelCase (e.g., Rust `provider_id` becomes `providerId` on the frontend). Register new commands in `generate_handler!` in `src-tauri/src/lib.rs`, and put the frontend wrappers in `src/lib/api/`
- **Rules the frontend mirrors from the backend** (constants, URL detection, app capabilities, languages): don't rely on a "keep in sync" comment. A Rust test writes the backend values to a JSON fixture in `tests/config/` and a vitest test compares the frontend copy with it, so changing one side alone fails a test. See `src-tauri/src/frontend_parity_tests.rs` and `tests/config/backendConstants.test.ts`; after an intended backend change, regenerate with `AGENT_PARTY_UPDATE_GOLDEN=1 cargo test <test name>` and review the fixture diff

Run the same checks as CI before submitting:

```bash
pnpm typecheck && pnpm format:check && pnpm test:unit && pnpm build:renderer
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --features test-hooks
```

### File Responsibilities and Size

- Give each production file a clear responsibility: page composition, a domain operation, state/cache coordination, or an external boundary. Keep Agent-specific behavior with that Agent and reuse existing shared helpers before adding abstractions.
- Keep dependencies directed from Commands to Services. Shared operation locks belong to the owning service; process discovery and execution belong to the runtime layer. Production services must not obtain these facilities by importing command handlers or command modules.
- Keep ordinary production files around 300–600 lines where practical; smaller files are welcome. Review files above 800 lines for a useful split. These are review signals, not hard limits or a reason to split a cohesive function.
- Split along behavior and dependencies, so each extracted module can be understood and verified on its own. Do not divide files into numbered parts, move code behind broad context objects, or add forwarding layers just to meet a line count.
- Preset catalogs, translations, fixtures, generated code, and other declarative data are exceptions. Keep their format and generation source clear instead of mechanically fragmenting them.
- Organize tests by behavior or scenario. Share only genuinely reusable setup, preserve regression coverage, and keep Rust integration modules registered in the existing test binary.
- Use the [documentation index](docs/README.md) for document placement. Keep root README, contribution, governance, license, changelog, and upstream files at the root; keep component and fixture READMEs beside their code. Build artifacts belong in ignored output directories such as `dist/` and `release/`. Save temporary build/test logs under `release/logs/` and local task notes under `docs/local/` (both ignored); remove disposable logs when the task is complete.

## Pull Request Guidelines

1. **Open an issue first** for new features — PRs for features that are not a good fit may be closed.
2. **Fork and branch** — Create a feature branch from `main` (e.g., `feat/my-feature` or `fix/issue-123`).
3. **Keep PRs focused** — One feature or fix per PR. Avoid unrelated changes.
4. **Follow the PR template** — Fill in the summary, related issue, and checklist.
5. **Discuss schema changes with the project maintainer** — Keep the current format initialization, reads, writes and validation consistent. Do not add legacy data migrations or fallback formats.

### PR Checklist

- [ ] `pnpm typecheck` passes
- [ ] `pnpm format:check` passes
- [ ] `pnpm test:unit` passes
- [ ] If Rust code changed: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --features test-hooks` pass
- [ ] If user-facing text changed: all eight locale files are updated

### Commit Convention

We use [Conventional Commits](https://www.conventionalcommits.org/):

```
feat(provider): add support for new provider
fix(tray): resolve menu not updating after switch
docs(readme): update installation instructions
ci: add format check workflow
chore(deps): update dependencies
```

## AI-Assisted Contributions

We welcome AI-assisted contributions, but **the responsibility stays with you**. AI tools lower the cost of writing code — they do not lower the cost of reviewing it. Maintainers are not obligated to clean up AI-generated output.

By submitting a PR, you agree to the following:

1. **You have read and understood your code.** You must be able to explain any line in your PR. If you cannot, it is not ready for review.
2. **You have tested it yourself.** Every change must be verified locally — not just "it looks right." Do not submit code for platforms or features you cannot test.
3. **PRs must be small and focused.** One issue, one PR. Large, sprawling, multi-topic PRs will be closed.
4. **Open an issue first.** Drive-by PRs with no prior discussion — especially AI-generated ones — may be closed without review.
5. **Maintainers may close without explanation.** PRs that appear to be unreviewed AI output — hallucinated fixes, unnecessary refactors, bulk changes with no context — may be closed at the maintainer's discretion.
6. **Write the Human Note yourself.** The "Human Note / 本人说明" section of the PR template must say, in your own words, what you want to do. It must not be AI-generated. PRs that leave it empty or fill it with obviously AI-written text may be closed without review.

**In short**: AI is a tool, not a substitute for understanding. Use it to help you contribute better, not to shift work onto maintainers.

## Provider Presets

There are a great many relay and aggregator services, so to keep the preset list short enough for users to actually browse, we limit which services get a built-in preset:

- **Accepted**: model vendors (e.g., DeepSeek, Moonshot AI, Zhipu AI) and cloud platforms that serve models under their own brand (e.g., Alibaba Cloud Bailian, Volcano Engine).
- **Not included**: third-party relay and aggregator platforms.
- **Everything else** still works through **Custom Provider** — a service does not need a preset to be usable in Agent Party.

If you are unsure whether a service qualifies, open an issue before writing the PR.

## Internationalization (i18n)

The Agent Party UI supports Simplified Chinese, Traditional Chinese, English, German, Japanese, Korean, Turkish, and Russian. When modifying user-facing text:

1. Update **all eight** locale files in `src/i18n/locales/`: `zh.json`, `zh-TW.json`, `en.json`, `de.json`, `ja.json`, `ko.json`, `tr.json`, `ru.json`. CI fails when a key is missing from any of them (`tests/config/localeParity.test.ts`). If you cannot write one of the languages, a careful machine translation is fine; say so in the PR description.
2. Keep `{{variables}}`, `<1>` tags, file names, commands, and other technical literals unchanged in every language.
3. Use the `t()` function from i18next for all UI text.
4. Never hardcode user-facing strings.

Tray texts are not in the JSON files: the native tray menu (`src-tauri/src/tray/text.rs`) and the tray panel (`src-tauri/src/tray_panel/texts.rs`) have one block per language, and every block must set every field.

> At runtime, a missing string falls back to English, and if the English file lacks it too, the UI shows the raw key. That is why the parity test above fails CI instead.

## Questions?

- [Open a question](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=question.yml)
- [GitHub Discussions](https://github.com/ultraplan-bit/Agent-Party/discussions)

---

# 贡献指南

> [English Version](#contributing-to-agent-party)

感谢你对 Agent Party 的贡献兴趣！参与之前请阅读我们的[行为准则](./CODE_OF_CONDUCT.md)。

## 如何贡献

你可以通过多种方式参与贡献：

- **报告 Bug** — 发现问题？[提交 Bug 报告](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=bug_report.yml)。
- **建议功能** — 有想法？[提交功能请求](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=feature_request.yml)。
- **改进文档** — 发现错误或缺失？[报告文档问题](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=doc_issue.yml)。
- **贡献代码** — 通过 Pull Request 修复 Bug 或实现新功能。
- **翻译** — 帮助改进简体中文、繁体中文、英文、德文、日文、韩语、土耳其语和俄语的翻译。

> **安全漏洞**：请不要使用公开 Issue 报告。请参阅我们的[安全策略](./SECURITY.md)。

## 开发环境搭建

### 前提条件

- **Node.js** 20.19+ 或 22.12+（仓库根目录的 `.node-version` 为 22.12.0）
- **pnpm** 10：版本由 `package.json` 的 `packageManager` 字段固定，执行一次 `corepack enable` 后会自动使用该版本；升级 pnpm 时直接修改这个字段（不再由 Dependabot 代劳）
- **Rust** 1.95：由 `rust-toolchain.toml` 固定，rustup 会在首次构建时自动安装
- 各平台的 [Tauri 2 前置依赖](https://v2.tauri.app/zh-cn/start/prerequisites/)：Windows 需要 Microsoft C++ 生成工具和 WebView2（Windows 10/11 通常已预装 WebView2）；macOS 需要 Xcode Command Line Tools；Debian / Ubuntu 可以参考 CI 使用的安装命令：

  ```bash
  sudo apt-get install build-essential pkg-config libssl-dev libgtk-3-dev librsvg2-dev \
    libayatana-appindicator3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev
  ```

- Tauri CLI 已作为开发依赖随 `pnpm install` 安装，无需全局安装

### 快速开始

```bash
# 安装依赖
pnpm install

# 启动开发服务器（热重载）
pnpm dev
```

`pnpm dev` 会先在 `http://localhost:3000` 启动 Vite，再打开 Tauri 窗口；3000 端口被占用时会直接报错，不会自动换端口。

### 常用命令

| 命令 | 说明 |
|------|------|
| `pnpm dev` | 启动开发服务器（热重载） |
| `pnpm build` | 构建生产版本并打包 |
| `pnpm build:renderer` | 只构建前端，输出到 `dist/` |
| `pnpm typecheck` | TypeScript 类型检查（strict，未使用的 import 或参数会报错） |
| `pnpm format` | 用 Prettier 格式化 `src/` 和 `tests/` |
| `pnpm format:check` | 检查 `src/` 和 `tests/` 的代码格式 |
| `pnpm test:unit` | 运行前端单元测试 |
| `pnpm test:unit:watch` | 以监听模式运行前端单元测试 |

Rust 后端命令（在 `src-tauri/` 目录下执行）：

```bash
cd src-tauri
cargo fmt                     # 格式化 Rust 代码
cargo clippy --all-targets -- -D warnings   # Clippy 检查（与 CI 一致，警告视为错误）
cargo test --features test-hooks                    # 运行后端回归套件
cargo test --features test-hooks some_test_name      # 按名称运行部分测试
```

> 刚 clone 下来、还没构建过前端时，请先在仓库根目录执行 `mkdir -p dist`（或 `pnpm build:renderer`）。否则 `src-tauri` 下的 cargo 命令会因为找不到前端产物目录而编译失败。

### 本地打包

`pnpm build` 最后会为自动更新包签名，这一步需要发布用的私钥 `TAURI_SIGNING_PRIVATE_KEY`。本地没有私钥时，可以关闭更新包生成：

```bash
pnpm tauri build -c '{"bundle":{"createUpdaterArtifacts":false}}'
```

需要调试版本时，在上面的命令后加 `--debug`。这种单引号写法适用于 macOS 和 Linux；在 Windows 上，可以把 `{"bundle":{"createUpdaterArtifacts":false}}` 存成一个 JSON 文件，再用 `-c <文件路径>` 传入。

## 测试

**前端**：使用 vitest 运行 `tests/` 和 `src/` 下的 `*.test.ts(x)`；Tauri 调用由 MSW 模拟（见 `tests/msw/`）；组件测试使用 @testing-library/react。

**后端**：单元测试写在源码旁边（`#[cfg(test)]`），集成测试是 `src-tauri/tests/integration/` 这一个测试二进制里的模块（新文件在它的 `main.rs` 里登记；`tests/` 顶层每多一个文件就要把整个应用再链接一遍）。CI 会在 Linux、macOS 和 Windows 上运行 `cargo nextest run --features test-hooks`。原生文件事务测试由辅助函数显式模拟 CPA 生命周期就绪；独立的 `cpa::native_tests` 套件使用固定版本的真实内核。

> **隔离真实配置**：部分后端测试会读写 `~/.agent-party`、`~/.codex` 等目录。本地运行时，建议把 `AGENT_PARTY_TEST_HOME` 指向一个临时目录：
>
> ```bash
> AGENT_PARTY_TEST_HOME="$(mktemp -d)" cargo test --features test-hooks
> ```
>
> 只设置这个变量即可，不要改 `HOME`：改了 `HOME` 会连带改变 Cargo 和 rustup 的默认目录，导致全量重新编译。

在 Windows 上，Codex 模型目录路径、Grok 会话遍历和 Skill 同步测试会在临时目录中创建目录符号链接。如果准备测试数据时出现 Windows 错误 1314，说明测试进程缺少建链权限。请在允许创建目录符号链接的环境中重跑受影响的用例。

## 架构

### 系统总览

```
Frontend (React + TypeScript)
  Components ── Hooks ── TanStack Query ── src/lib/api
                              │ Tauri IPC (invoke)
Backend (Tauri 2 + Rust)
  Commands ─► Services ─┬─► DAO ─► SQLite (~/.agent-party/agent-party.db)
                        ├─► Live config writers (atomic write)
                        │     ~/.claude, ~/.codex, ~/.gemini, ...
                        └─► Local gateway (proxy/) → CPA (cpa/)
                              protocol conversion, retries, usage archive
```

### 核心设计

- **SSOT**（单一事实源）：供应商、MCP、提示词、Skills、项目和用量等数据都存储在 `~/.agent-party/agent-party.db`（SQLite）
- **当前数据库格式**：Schema 版本为 31。空数据库初始化当前表结构；启动时按既有标记首次初始化默认 Skill 库源，保留已有仓库选择，已初始化后删空不会补建。已有数据库只接受当前格式。不支持的版本明确报错，不迁移、回填、删除或覆盖。
- **设备级设置**：目录覆盖、备份策略等只属于本机的设置存放在 `~/.agent-party/settings.json`，不参与云同步
- **两种写入模式**：切换式工具（如 Claude Code、Codex）在直连模式下切换时，只更新 live 配置中归供应商所有的字段，保留其他设置，不再把原 live 配置回填到原供应商；共存式工具（如 OpenCode、Hermes）的所有供应商共存于同一个 live 文件，不做回填。每个工具属于哪种，以 `src-tauri/src/app_config.rs` 里它的 `AppSpec` 的 `additive` 字段为准。这个字段不涵盖启动式卡片（不写配置文件，只带着卡片参数打开终端）：Antigravity CLI（`additive` 为 false，但不是切换式），以及 GitHub Copilot CLI 的官方登录卡（Copilot 的 `additive` 为 true，但只有自带模型卡是共存式）
- **原子写入**：所有 live 配置都通过“临时文件 + 重命名”写入，避免配置损坏
- **并发安全**：数据库连接由 Mutex 保护，避免竞态条件
- **分层架构**：Commands（参数校验与转发）→ Services（业务逻辑）→ DAO → Database，Commands 层保持精简
- **本地路由**：独立于“写 live 配置”的另一条路径，在本机接管 Claude Code、Codex、Gemini CLI、Grok Build 的请求（Claude Desktop 选“模型映射”时也经由这里转发），由 CPA 执行转发、格式转换与重试选择，Agent Party 管理原生配置事务和用量归档

### 核心组件

- **应用外壳**：`src/App.tsx` 组合页面与弹窗；`src/components/shell/` 负责页面布局，`src/hooks/useApp*.ts` 分别负责启动、导航、原生窗口行为和后端事件订阅。
- **供应商编辑器**：`ProviderForm.tsx` 协调草稿与保存流程；相邻的 Agent 编辑 Hook、字段组件和 `helpers/providerForm*.ts` 分别负责编辑、校验与保存数据构建。
- 供应商列表在 `components/providers/presentation.ts` 定义卡片展示类型和启动器操作。`presentation/switchSections.ts` 管理直连、路由和聚合视图，`additiveSections.ts` 管理共存式应用的分组和操作。
- 供应商卡片和 DSH 账号卡通过 `CardChipBadge.tsx` 共用徽标。账号查询和展开状态由供应商卡片管理。
- `mode/stack/models.rs` 生成各客户端可选的聚合模型，`mode/stack.rs` 管理成员并解析请求中的模型 ID。
- 隐私过滤器在 `privacy_filter/secrets/keyword_gate.rs` 预筛需要检测的规则。Grok 订阅服务在 `subscription_grok/billing_response.rs` 解码账单响应帧。
- **Pi / OMP 编辑器**：`forms/PiProviderForm.tsx` 组合表单；`forms/pi/` 分别负责配置草稿、模型编辑、原生 JSON/YAML 同步与提交校验。
- **ProviderService**：供应商增删改查、切换、写入 live 配置、排序
- Rust 供应商的共享字段在 `provider.rs`，跨应用配置及其投影在 `provider/universal.rs`，OpenCode 原生配置类型在 `provider/opencode.rs`。
- 官方预设的定义、首次初始化和手动添加集中在 `database/dao/providers_seed.rs`。新库建表时登记待初始化，首次启动在导入原生配置后追加预设。已有库缺少该标记时跳过，用户删除过的卡片可从预设手动添加。
- **McpService**：MCP 服务器管理、从各工具导入、同步到 live 文件
- **SkillService / PromptService**：Skills 的安装与同步、各工具的提示词文件
- **ProfileService**：项目快照的保存与切换
- **方案操作**由 `services/profile/` 分别管理载荷、模型配置、快照、编辑与应用。用户在各自的 Agent 应用页操作方案。共享变更锁协调方案变更与连接编辑。
- **项目方案部署**：`services/project_profile/` 按模型选择、指令、MCP、Skills、文件安全和部署计划组织；`deploy.rs` 集中维护应用顺序与回滚流程。测试放在对应功能的 `tests/` 目录中。
- **工具运行时**：`tool_runtime/` 负责 CLI 发现、本地版本探测、进程执行、Shell 与环境处理、输出解码；命令层保留面向应用的工具管理和安装策略。
- **ProxyService**：本地路由服务的启停，以及各工具本地路由的开关
- **session_manager 模块**：各工具会话历史的扫描、浏览与恢复
- **Codex 会话**：`session_manager/providers/codex/` 将扫描、标题读取与 rollout 解析分开；解析器集中持有状态，消息和工具处理分别放在对应模块；`codex_items/` 分离借用式内容解码和命令、输出解析。
- **Codex live 写入**：`services/provider/codex_direct.rs` 管理认证准备和文件事务；`codex_direct/plan.rs` 计算内存投影与契约，`catalog.rs` 处理聚合模型目录和子代理选项。
- **深链接确认**：`DeepLinkImportDialog.tsx` 管理请求队列和导入生命周期；`components/deeplink/` 放各资源的确认界面及供应商的脱敏配置预览。
- **用量统计**：`services/usage_stats/` 分别负责汇总、趋势、分组、请求日志、筛选、去重与定价；请求计数继续使用连接级缓存，相关查询共用 SQL 筛选条件。
- **托盘面板**：`tray_panel.rs` 统一管理窗口状态与 IPC，`tray_panel/` 放平台实现与文案；前端 `TrayPanel.tsx` 保留交互及布局状态，展示控件和额度拆在相邻组件中。
- **账号认证**：`services/workbuddy_account/` 将账号编排、原生凭据及重新登录拆开；`quota/` 分离认证 IPC 与响应解析，额度锁和缓存在 `quota.rs` 中管理。`services/kimi_oauth/` 保持完整登录状态机，将原生账号操作与 HTTP 请求、响应解析分开。
- **SpeedtestService**：端点延迟测速
- **database/backup.rs**：数据库导入导出与备份轮换

### 技术栈

**前端**：React 18 · TypeScript · Vite 7 · TailwindCSS 3.4 · shadcn/ui（Radix）· TanStack Query v5 · react-hook-form + zod · react-i18next · @dnd-kit · CodeMirror 6 · Recharts

**后端**：Tauri 2 · Rust · tokio · serde · rusqlite（内置 SQLite）· axum / hyper / reqwest（本地路由）· rquickjs（用量脚本）· Tauri 插件 updater / process / dialog / store / log / deep-link / single-instance / window-state / opener

**测试**：vitest · MSW · @testing-library/react · cargo test（serial_test、tempfile）

### 项目结构

```
├── src/                      # 前端（React + TypeScript）
│   ├── components/           # 按功能分目录：providers、mcp、prompts、skills、sessions、
│   │                         #   proxy、usage、profiles、hermes、openclaw、workspace、settings、ui 等
│   ├── config/               # 各工具的供应商预设（*ProviderPresets.ts）、MCP 预设
│   ├── hooks/                # 自定义 hooks（业务逻辑）
│   ├── lib/api/              # Tauri invoke 封装（lib/query/ 为 TanStack Query 配置）
│   ├── i18n/locales/         # 界面文案（zh / zh-TW / en / de / ja / ko / tr / ru）
│   ├── icons/                # 供应商图标（索引需手工维护）
│   ├── types.ts              # 领域类型的公共聚合出口
│   └── types/ utils/ contexts/
├── src-tauri/                # 后端（Rust）
│   ├── src/
│   │   ├── lib.rs            # 插件、托盘、命令注册
│   │   ├── commands/         # Tauri 命令层（按领域一个文件）
│   │   ├── services/         # 业务逻辑层
│   │   ├── database/         # 建表与迁移（schema.rs）、备份（backup.rs）、DAO（dao/）
│   │   ├── proxy/            # 本地 HTTP 入口、原生模型目录与请求保护
│   │   ├── mcp/              # 各工具的 MCP 同步
│   │   ├── session_manager/  # 会话扫描与终端恢复
│   │   ├── deeplink/         # agentparty:// 协议
│   │   └── *_config.rs、pi_config/  # 各工具 live 配置的读写
│   └── tests/                # 后端集成测试
├── tests/                    # 前端测试（vitest）
├── docs/                     # 文档导航、手册、指南、接入说明、设计与归档
├── flatpak/                  # Flatpak 打包清单与构建说明
└── assets/                   # 截图与合作伙伴素材
```

## 代码规范

- **前端**：Prettier 格式化（仅 `src/`，使用默认配置）、严格 TypeScript（`pnpm typecheck`）；项目没有使用 ESLint
- **后端**：`cargo fmt` 格式化，`cargo clippy --all-targets -- -D warnings` 检查
- **Tauri 2 命令**：命令名就是 Rust 函数名，保持 snake_case；前端 `invoke` 传参时，参数名要写成 camelCase（例如 Rust 的 `provider_id` 在前端写成 `providerId`）。新命令需要在 `src-tauri/src/lib.rs` 的 `generate_handler!` 中注册，前端封装放在 `src/lib/api/`
- **前端照抄后端的规则**（常量、URL 识别、应用能力、语言列表）：不要只靠“改一边要改另一边”的注释。由 Rust 测试把后端的值写进 `tests/config/` 下的 JSON fixture，再由 vitest 测试把前端那份和它比对，只改一边测试就会失败。参考 `src-tauri/src/frontend_parity_tests.rs` 和 `tests/config/backendConstants.test.ts`；后端有意改动后，用 `AGENT_PARTY_UPDATE_GOLDEN=1 cargo test <测试名>` 重新生成，再审 fixture 的 diff

提交前运行与 CI 相同的检查：

```bash
pnpm typecheck && pnpm format:check && pnpm test:unit && pnpm build:renderer
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --features test-hooks
```

### 文件职责与规模

- 每个生产代码文件应有明确职责，例如页面组合、领域操作、状态与缓存协调或外部接口边界。Agent 专属行为就近维护，新增抽象前先复用已有共享函数。
- 保持 Commands → Services 的依赖方向。共享操作锁归所属服务管理，进程发现与执行归运行时模块管理；生产服务不得通过导入命令处理函数或命令模块来取得这些能力。
- 常规生产代码文件优先控制在约 300–600 行，更小的文件也可以；超过 800 行时评估是否存在合理拆分点。这是审阅信号，不是硬性限制，也不是拆散完整函数的理由。
- 沿行为和依赖边界拆分，使提取后的模块能够独立理解和验证。禁止为了行数机械分成编号文件、传递庞大上下文对象或增加纯转发层。
- 预设目录、翻译、fixture、生成代码等声明式数据可以例外；明确其格式和生成来源，不机械切碎数据。
- 测试按行为或场景分组，只共享确实复用的准备逻辑，保留有效回归覆盖；Rust 集成测试继续登记在现有测试二进制中。
- 文档归类见 [文档导航](docs/README.md)。根 README、贡献说明、治理与许可文件、变更日志和上游记录保留在根目录；组件与 fixture README 留在代码旁。构建产物放在 `dist/`、`release/` 等已忽略的输出目录。临时构建/测试日志统一放在 `release/logs/`，本地任务笔记放在 `docs/local/`（两者均不入库）；任务完成后清理无需保留的日志。

## Pull Request 指南

1. **先开 Issue 讨论** — 新功能请先开 Issue，不适合项目方向的 PR 可能会被关闭。
2. **Fork 并创建分支** — 从 `main` 创建功能分支（如 `feat/my-feature` 或 `fix/issue-123`）。
3. **保持 PR 专注** — 每个 PR 只做一件事，避免无关改动。
4. **遵循 PR 模板** — 填写概述、关联 Issue 和检查清单。
5. **数据结构改动先与本项目维护者讨论** — 同步维护当前格式的初始化、读写和校验，不新增旧数据迁移或回退格式。

### PR 检查清单

- [ ] `pnpm typecheck` 通过
- [ ] `pnpm format:check` 通过
- [ ] `pnpm test:unit` 通过
- [ ] 如修改了 Rust 代码：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test --features test-hooks` 通过
- [ ] 如修改了用户可见文本，已同步更新八个语言文件

### 提交信息规范

我们使用 [Conventional Commits](https://www.conventionalcommits.org/)：

```
feat(provider): add support for new provider
fix(tray): resolve menu not updating after switch
docs(readme): update installation instructions
ci: add format check workflow
chore(deps): update dependencies
```

## AI 辅助贡献

我们欢迎 AI 辅助的贡献，但**责任始终在你身上**。AI 工具降低了写代码的成本，但并没有降低 review 的成本。维护者没有义务替你清理 AI 的产出。

提交 PR 即表示你同意以下规则：

1. **你已阅读并理解了你的代码。** 你必须能解释 PR 中的每一行。如果做不到，说明还没准备好提交 review。
2. **你已亲自测试过。** 每个改动都必须在本地验证——而不是"看起来对"。不要提交你自己无法测试的平台或功能的代码。
3. **PR 必须小而聚焦。** 一个 Issue 对应一个 PR。大而散、跨多个主题的 PR 会被直接关闭。
4. **先开 Issue 讨论。** 没有事先讨论的"路过式 PR"——尤其是 AI 生成的——可能会被直接关闭。
5. **维护者可以直接关闭。** 看起来是未经审阅的 AI 产出的 PR——虚构的修复、不必要的重构、缺乏上下文的批量改动——维护者可自行决定关闭。
6. **本人说明须亲自写。** PR 模板里的「Human Note / 本人说明」必须用你自己的话说清楚你想做什么，不允许 AI 生成。留空或明显由 AI 代写的 PR，可能会被直接关闭。

**一句话总结**：AI 是工具，不是理解力的替代品。用它来帮助你更好地贡献，而不是把工作转移给维护者。

## 供应商预设

中转站和聚合平台数量非常多，为了让预设列表保持在用户翻得过来的长度，我们限制可以内置预设的服务范围：

- **可以收录**：模型原厂（如 DeepSeek、月之暗面、智谱）和以自有品牌提供模型服务的云平台（如阿里云百炼、火山引擎）。
- **不收录**：第三方中转站和聚合平台。
- **其余服务**照样可以通过「**自定义供应商**」接入——没有预设也不影响在 Agent Party 里使用。

拿不准某个服务是否符合条件时，请先开 Issue 再写 PR。

## 国际化（i18n）

Agent Party 的界面支持简体中文、繁体中文、英文、德文、日文、韩语、土耳其语和俄语。修改用户可见文本时：

1. **八个**语言文件都要改，都在 `src/i18n/locales/`：`zh.json`、`zh-TW.json`、`en.json`、`de.json`、`ja.json`、`ko.json`、`tr.json`、`ru.json`。任何一个缺 key，CI 都会失败（`tests/config/localeParity.test.ts`）。不会写的语言可以用认真校对过的机器翻译，在 PR 说明里注明即可。
2. 每种语言都要原样保留 `{{变量}}`、`<1>` 标签、文件名、命令等技术字面量。
3. 所有界面文本使用 i18next 的 `t()` 函数。
4. 不要硬编码用户可见文本。

托盘文案不在 JSON 里：原生托盘菜单（`src-tauri/src/tray/text.rs`）和托盘快捷面板（`src-tauri/src/tray_panel/texts.rs`）每种语言一整块，每块都要写全所有字段。

> 运行时缺少的文案会回退显示英文，英文文件也缺时，界面上会直接显示 key 的字面量，所以由上面的一致性测试在 CI 里拦下。

## 有疑问？

- [提问](https://github.com/ultraplan-bit/Agent-Party/issues/new?template=question.yml)
- [GitHub 讨论区](https://github.com/ultraplan-bit/Agent-Party/discussions)
