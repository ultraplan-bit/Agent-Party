# 全项目可维护性重构

> 重构批次记录：本文保留已合入主线的批次及后续待验收改动、阶段验证和剩余审阅范围，不代表全项目可维护性审阅已完成。持续维护的架构与代码约定见 [贡献指南](../../CONTRIBUTING.md)。

目标是在保持现有功能的前提下改善整个项目的维护成本。完成条件是所有领域完成职责、依赖和验证覆盖检查；批次数和文件行数不是完成条件。

## 行为基线

- 本任务从本项目 `main` 的 `aced473b` 开始，现有未提交的职责拆分全部保留。
- 保持当前数据库格式 31、配置格式、默认值、命令/API、错误处理、界面交互、异步取消与锁顺序。第一次四批中混入的格式 32 与初始化时点调整已经撤回；不提供任何数据库格式转换，也不操作真实用户数据。
- 保留各 Agent 当前支持的配置导入、协议适配、备份和存储位置切换。
- 不引入新依赖，不在重构中修复既有产品行为问题。仅为旧版本服务的逻辑仍按根目录开发约定处理，不能以重构为由增加迁移或猜测用户数据。

## 盘点与判断

运行 `node scripts/check-maintainability.mjs` 查看生产文件的大小审阅清单，`--json` 返回包括测试和声明式目录的数据。脚本覆盖前后端、测试、脚本和 CI 代码，排除输出目录；它是审阅工具，不代表所有小文件都已人工审阅。

常规文件优先约 300–600 行，超过 800 行检查职责是否混杂。按操作、外部系统边界、状态生命周期和依赖拆分；状态与锁保持单一所有者。翻译、预设、图标元数据等声明式数据可以保留完整目录。测试按行为分组并保持原入口注册；不能为了通过检查删测试。

## 领域覆盖记录

| 领域 | 当前进度 | 剩余检查 |
| --- | --- | --- |
| 应用外壳、供应商基础表单、Codex/Pi 表单 | 已拆分并回归 | 随全项目变更再做最终回归 |
| Provider、Profile、项目配置部署 | 已拆分并回归 | Agent 原生读写子模块与命令层 |
| 数据库、备份、类型 | 已拆分；已恢复主线数据格式与初始化规则 | 纠偏后再次验证当前库首次创建、读取、备份往返 |
| 工具运行时 | 终端启动、安装与卸载职责已拆分 | 子进程测试入口跟随新模块路径修正后复跑 |
| 托盘 | 菜单、状态、额度、事件、刷新已拆分；本轮单元回归通过 | 最终构建与未在本机执行的平台检查 |
| Codex 原生配置 | 目录、认证、模型、读写已拆分；本轮单元回归通过 | 最终全套回归 |
| Skills 页面与同步设置 | 已拆分 | UI 与异步操作回归 |
| 用量脚本编辑器 | 已拆分 | 模板、保存、测试与确认流程回归 |
| 会话扫描与阅读 | Codex/Agy 解析、Codex 用量同步与会话页已拆分 | 其它 Agent 解析、内容引用、搜索与阅读界面 |
| 套餐额度与订阅 | 按供应商、凭据、查询、账户拆分；原函数正文一致；本轮单元回归通过 | 最终全套回归 |
| MCP、插件、提示词、应用管理 | 应用页、工具状态、MCP 页与编辑器已拆分 | 前端回归、插件与提示词领域 |
| 设置与应用生命周期 | 设置模型/存储/同步校验、启动/退出/IPC 已拆分；启动顺序与命令注册一致 | 最终构建与跨平台验证 |
| Agent 表单与原生配置 | Claude/Desktop/OpenCode/OMO 表单与 DSH/Desktop/Hermes 配置已拆分 | 剩余表单与原生配置、UI 回归 |
| 模式控制与认证 | 模式投影、进退、路由、聚合、启动分离；Codex/Copilot/xAI 认证已拆分 | 新拆分模块的编译与状态切换回归 |
| 测试与开发工具 | 大型 Rust 测试归位；模式控制验收按场景分组；多行样例原始内容核对恢复 | 自调用测试路径、fixture、CI 触发路径、未使用代码 |
| 文档与构建产物 | 入口和分类已整理；release 已忽略 | 维护期间持续校验链接和引用 |

## 验证与完成标准

阶段检查记录：扩展范围第一次全目标 `cargo check` 与 `clippy -D warnings` 通过；随后 Rust 单元回归 3,400 通过、1 失败、15 忽略。失败是卸载测试拆分后硬编码旧测试路径，导致其子进程没有执行目标测试；已定位并修正入口，仍需重建复跑。该轮未继续到集成测试，不能记作全套通过。之后的新拆分需要另外验证。此前四批的通过记录不能替代本轮最终验证。

源代码对照已确认：套餐、订阅、设置共 170 个原有函数正文一致；模式控制 78 个函数及其验收测试/fixture 194 个函数正文一致。启动编排展开后除格式化与借用传参外保持原顺序，退出回调与 IPC 命令列表一致。非 Windows 条件编译已做源码检查，尚未在 macOS/Linux 上实际编译执行。

1. 每个领域核对调用路径、公开出口、生命周期、条件编译和测试注册。纯迁移检查原函数正文、常量与序列化结构；存在差异时说明原因并验证。
2. 每组稳定后运行相应测试和编译，避免边修改边重跑大套件。后端测试使用隔离的 `AGENT_PARTY_TEST_HOME`。
3. 全部领域处理完后，再运行完整前端/后端测试、类型、格式、Knip、Clippy、构建与文档链接检查。没有验证的平台明确标注。
4. 剩余大文件逐项注明保留理由，不能仅以“之前批次通过测试”认定整个项目已完成。
5. 在用户明确验收并授权收尾前不提交、合并或推送。

## 2026-11-30 合并验证

用户已授权将现有任务分支合入本项目 `main` 并清理分支。本轮保留已完成的职责拆分，补齐 Hermes 兄弟模块与测试所需的可见性，清理无用转导出，并同步 OMP 契约测试及 CI 对拆分后源码的引用。数据库仍为格式 31，347 个 IPC 注册名称和顺序保持一致。

- 前端类型、格式、Knip、生产构建通过。4,518 项测试首轮 4,513 项通过；4 项界面时序失败按原超时、单 worker 复测通过，另 1 项契约测试修正源码路径后通过。
- Rust 格式、默认功能 Clippy 与 Windows 调试构建通过。3,401 项非忽略单元测试均取得通过记录；209 项集成测试、39 项 CPA 专项通过，真实内核使用固定版本与模拟上游。
- Windows 沙箱内的符号链接权限和 PATH 夹具可见性失败，在获准的隔离环境复跑通过。MCP 冷启动测试单独执行时在当前与原主线测试二进制均会超时，整个 MCP 领域 11 项复测通过；未放宽超时或修改断言。上述单元结果来自全量及定向复测，并非一次全量零失败。
- 本轮移动的文档及其相对链接已核对。macOS/Linux 未实际构建，真实 Agent/API 的人工验收仍独立保留。

本次合并交付现有批次，不代表后续可维护性审阅全部完成：盘点仍有 27 个超过 800 行的生产文件，需要按职责与依赖逐项判断是否继续拆分。

## 2026-12-01 剩余大文件：第一批（会话用量、供应商命令、深链接、Profile 编辑器）

在 `main`（`3f2fab28`）的基础上新开 `refactor/session-usage-claude` 任务分支，按审阅清单“先职责混杂、先例明确”的顺序处理四项，未提交、合并或推送，等待验收。

- **会话用量（Claude 路径）**：`services/session_usage.rs` 2,530 → 122 行门面，拆为 `common.rs`（同步结果、游标读写、计时校验、成本列、解析器共用）、`timing.rs`（对话链与耗时估算）、`claude.rs`（Claude 解析/文件扫描/增量同步）、`claude/persistence.rs`（字节游标、去重/补全、定价列），测试迁到 `tests.rs` 并保持入口注册。沿用既有 `session_usage_codex` 目录范式。
- **供应商命令层**：`commands/provider.rs` 1,409 → 1,019 行，用量查询编排（Copilot / Coding Plan / 余额 / 官方订阅 / JS 脚本）下沉到 `services/provider/usage_query.rs`，命令层只保留 Tauri 适配（emit / 缓存 / 托盘）；凭据解析测试随逻辑迁入服务模块。
- **深链接导入**：`deeplink/provider.rs` 1,732 → 502 行，拆为 `provider/build.rs`（各应用 settings 构造）、`provider/merge.rs`（外部配置合并/解析）、`provider/meta.rs`（用量脚本 meta）；`ApiFormat`、值与输入校验留在门面。106 项 deeplink 测试未作改动即通过。
- **Profile 编辑器**：`ProfileEditPanel.tsx` 961 → 562 行，四个页签拆为 `profiles/sections/Profile{Models,Behavior,Resources,Instructions}Section.tsx`。保持页签始终挂载（用 `hidden` 而非条件渲染），以兼容依赖隐藏节点查询的既有测试。
- **抽取重复**：`claude_mcp.rs` 与 `gemini_mcp.rs` 逐字相同的 `read_json_value`/`write_json_value` 收敛为 `src/json_config.rs` 的 `read_json_or_empty`/`write_json_pretty`。

验证：Rust `cargo check`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；相关领域定向测试 680 项通过（会话用量、供应商、deeplink、MCP、JSON 配置、Profile）。唯一失败为 `session_usage_grokbuild` 的符号链接夹具（Windows 无建链特权，`os error 1314`），在原代码同样失败，属环境限制。前端因顶层 `node_modules` 软链接缺失无法运行 `tsc`/`Vitest`：已核对四个 section 与主文件无未使用导入/局部变量，`Prettier --check` 与 `git diff --check` 通过，DOM 结构与 `hidden`/`data-unsaved-ignore` 位置与原实现一致；前端类型与组件测试需在依赖完整的环境复跑。盘点从 27 个超 800 行文件降到 24 个。

## 2026-12-01 剩余大文件：第二批（供应商 live 同步、Pi 会话导入）

同一任务分支继续处理两个职责混杂的大文件，未提交、合并或推送。

- **供应商 live 同步**：`services/provider/live.rs` 1,399 → 789 行。拆出 `live/imports.rs`（首次/手动导入默认配置，及启动判定）、`live/additive.rs`（OpenCode/OpenClaw/Hermes 批量导入与删除 live 条目）、`live/codex_auth.rs`（托管 Codex `auth.json` 构造）；门面保留 live 写分发、快照、DSH 初始化与 `sync_current_to_live`，并重导出对外函数。
- **Pi 会话导入**：`services/session_usage_pi.rs` 1,300 → 174 行门面。拆出 `types.rs`（解析结果、同步状态、请求身份、子会话作用域与 revision 编解码）、`parser.rs`（JSONL 解析、用量记录、`request_id` 合成）、`sync.rs`（目录遍历、增量、游标与去重落库）。沿用 `session_usage_codex` 的目录范式。

验证：`cargo check`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；跨会话用量、供应商、Profile、MCP、deeplink、供应商命令的定向测试 666 项通过。唯一失败仍是 `session_usage_grokbuild` 的符号链接夹具（Windows 无建链特权，原代码同样失败）。盘点从 24 个超 800 行文件降到 22 个。前端本轮未改动，沿用上一批的限制说明。

## 2026-12-01 剩余大文件：第三批（托盘面板、WorkBuddy 账号、Kimi OAuth）

续接时已核对本机仓库：前两批共 33 个文件的改动已经随 `30149452` 进入 `origin/main`。本批从该提交创建 `feature/maintainability-tray-auth`，未暂存、提交、合并或推送。前文的分支与未提交说明是对应批次当时的状态。

- **后端托盘面板**：`tray_panel.rs` 生产代码 1,271 → 597 行（含原入口测试共 712 行），移出 `texts.rs` 和 `macos.rs` / `windows.rs` / `fallback.rs` 平台实现。按原条件编译为同名 `platform` 模块，保持测试路径与 `super::reveal`；窗口生命周期、显示序号、锁、主题和窗口位置缓存仍由门面统一管理。
- **前端托盘面板**：`TrayPanel.tsx` 1,222 → 739 行，移出 `PanelControls.tsx`（应用行、供应商列表、底栏）及 `QuotaBlock.tsx`（额度与重置时间）。主组件保留状态、副作用、鼠标/键盘、DPR、布局回报和清理顺序；`formatResetIn` 继续从原路径重导出，DOM 结构和展示条件保持不变。
- **WorkBuddy 账号**：`services/workbuddy_account/mod.rs` 生产代码 1,173 → 620 行，移出 `live.rs`（路径、凭据读写与校验、身份和进程检测）及 `reauth.rs`（重新登录流程）。账号表和锁仍归原管理器持有，公开路径通过重导出保留。
- **Kimi OAuth**：`services/kimi_oauth/mod.rs` 1,128 → 550 行，移出 `native.rs`（原生账号槽、配置、模型与移除）及 `protocol.rs`（设备标识、HTTP、响应解析）。登录状态机、取消和提交前复核保持在同一个管理器中。
- **补齐上一批前端验证**：类型检查发现两处既有类型不匹配，修正 `ProfileModelsSection` 的 React 18 ref 类型和 `ProfileInstructionsSection` 的可空提示词 ID 类型；只调整类型声明，四个 Profile 页签仍始终挂载。

源码核对：托盘四个子文件重新内联并格式化后与原文件全文一致；WorkBuddy、Kimi 各 46 个函数正文不变；前端 8 个迁移函数正文不变，主组件仅将底栏 JSX 换成组件调用。测试只补所需导入，原断言与入口保留。盘点从 22 个超 800 行生产文件降到 18 个；本批未改动 `provider.rs`、`presentation.ts` 等其余候选。

验证：

- 前端 `pnpm typecheck`、`pnpm test:unit --maxWorkers=2 --minWorkers=1`（353 个文件、4,518 项测试一次全量通过）、`pnpm format:check`、`pnpm knip`、`pnpm build:renderer` 通过，覆盖本批托盘组件和前两批 Profile 编辑器。构建仍提示部分 chunk 超过 500 kB，未为本次拆分调整打包策略。
- Rust `cargo check --all-targets --features test-hooks`、`cargo fmt --check`、默认功能 `cargo clippy --all-targets -- -D warnings` 通过。完整 `cargo test --features test-hooks` 一次通过：3,394 项单元测试、209 项集成测试，15 项按原设置忽略。
- 后端测试使用隔离的 `AGENT_PARTY_TEST_HOME`；在获准环境执行后，先前失败的 `session_usage_grokbuild::tests::symlink_cycle_does_not_cause_stack_overflow` 也通过。前端使用现有依赖，临时设置 `pnpm_config_verify_deps_before_run=false` 避免本机启动器自动重装；esbuild 所需目录访问在获准环境中完成，未修改依赖或仓库配置。
- macOS/Linux 未实际构建；原生托盘、多显示器及真实账号交互未做人工验收。以上结果确认本批回归，不代表剩余 18 个候选或全项目可维护性审阅已完成。

## 2026-12-01 剩余大文件：第四批（Codex 写入与会话、深链接确认、WorkBuddy 额度）

沿用 `feature/maintainability-tray-auth`，保留第三批全部未提交改动。本批继续处理四个职责边界明确的候选，未暂存、提交、合并或推送。

- **Codex live 写入**：`services/provider/codex_direct.rs` 生产代码 1,351 → 722 行，新增 `codex_direct/plan.rs`（内存投影、写入计划及代理契约）和 `catalog.rs`（聚合模型目录、路由目录约束、子代理选项）。准备认证、客户端文件读写及原子事务仍由门面编排，锁与提交顺序保持不变，公开入口继续重导出。
- **Codex 会话条目**：`session_manager/providers/codex_items.rs` 1,076 → 645 行，新增 `content.rs`（借用式反序列化、JSON Pointer、图片引用）和 `commands.rs`（shell/exec 命令解码及输出头）。结构化项归一化、diff 与会话块构造保留在门面；保留生命周期、零拷贝和原测试入口。
- **深链接导入确认**：`DeepLinkImportDialog.tsx` 1,022 → 408 行，沿已有资源确认组件的方式拆出 `deeplink/ProviderConfirmation.tsx` 和 `ProviderConfigPreview.tsx`。事件队列、ack、图标等待、新请求覆盖、导入/取消仍由原组件管理；预览脱敏、风险标记、字段与启用开关保持原行为。
- **WorkBuddy 额度**：`services/workbuddy_account/quota.rs` 872 → 209 行，新增 `quota/ipc.rs`（发现文件、连接、双向 MAC 握手及只读请求）和 `parse.rs`（资源汇总、企业额度及到期时间）。门面保留账号额度锁、缓存判断和查询后账号复核；ticket 边界、超时及错误保持原样。

源码核对：Codex direct 纯搬移阶段 47 个函数正文一致；Codex items 的 53 个函数及类型、常量重组后与原实现一致；WorkBuddy 额度 23 个函数、常量和数据结构保持一致。深链接异步流程逐字保留，展开确认组件后的 JSX 经格式化与原实现一致。盘点从 18 个超 800 行生产文件降到 14 个，未为了行数拆散其余内聚文件。

**按当前数据规则清理旧暂存逻辑**：本轮在 Codex 写入调用链发现 `LoginStash::seeded_from_rows` 与 `upgraded`，分别从供应商历史 OAuth 快照补建暂存和升级旧身份键。按根目录约定删除这两条路径及对应的旧兼容测试；已有暂存只接受显式 `version: 1` 与必需的 `logins`，不支持的版本、缺字段、不可读或损坏文件明确报错。文件不存在时按当前空格式参与计划，成功操作时首次写入，只保存当前操作需要保全的原生登录。当前 Agent 配置导入、官方账号身份选择、第三方 API Key 归属判断和 live 登录暂存/恢复保留；这些有当前调用路径，不能作为旧兼容删除。

新增/调整回归覆盖当前格式保存读取、多 workspace、账号切换，以及无 pending 时旧版本、缺少必需字段、未来版本在预测、执行与服务入口拒绝本次写入且保留 auth/config/stash 和当前供应商指针。托管 token 刷新可能写 live auth，因此统一 `prepare` 入口也先只读校验暂存，再访问/刷新账号；回归验证暂存错误先于账号访问错误，原文件与账号文件保持不变。事务内仍复查暂存，已有 `AppWrite::begin` 的未完成事务恢复顺序保持不变，不能把本次格式错误扩大解释为阻止先前事务的恢复。同步更新中、英、日配置文档和贡献指南。

验证：

- 前端 `pnpm typecheck`、`pnpm test:unit --maxWorkers=2 --minWorkers=1`（353 个文件、4,518 项测试）、`pnpm format:check`、`pnpm knip`、`pnpm build:renderer` 通过。生产构建仍有部分 chunk 超过 500 kB 的提示，未调整打包策略。
- Rust `cargo check --all-targets --features test-hooks`、`cargo fmt --check`、最终 `cargo clippy --all-targets -- -D warnings` 通过。全量单元回归 3,396 项通过、15 项按原设置忽略；完整集成回归 209 项通过。
- 后端全部在隔离测试目录中运行。首轮单元唯一失败是 `codex_direct_account_switch_reports_the_cached_login` 的夹具依赖历史回填；修正为真实当前暂存流程后，全量单元通过。随后集成的 `provider_service_switch_codex_official_accounts_write_auth_json` 暴露同样的夹具依赖，并因共享测试锁中毒连带 6 项 WorkBuddy 测试失败；仅修正该夹具后，完整 209 项集成通过，业务断言均保留。单元与集成的最终通过记录来自分别完整运行，不记成首次全套零失败。
- macOS/Linux、真实 Agent/API 与人工界面交互未实际验证。改动仍保留在当前任务分支，未暂存、提交、合并或推送；剩余 14 个候选仍需逐项审阅。

## 2026-12-01 剩余大文件：第五批（Pi 会话、官方模型来源、预设选择、用量筛选）

沿用 `feature/maintainability-tray-auth`，保留第三、四批全部改动。本批只做职责拆分，未调整数据格式、产品行为或依赖，未暂存、提交、合并或推送。

- **Pi / OMP 会话**：`session_manager/providers/pi.rs` 938 → 213 行；新增 `pi/discovery.rs`（356 行，根解析、枚举、布局/来源与文件大小校验）和 `pi/tree.rs`（401 行，会话树、摘要和活动分支转录）。方言定义及扫描、读取、删除编排保留在门面；OMP 与用量导入继续使用原入口，原生 Agent 会话协议适配保持不变。
- **Codex 官方模型**：`services/provider/codex_official_models.rs` 929 → 578 行；新增 `sources.rs`（251 行，实际环境、本机版本探测与 HTTP 获取），原内联测试注入移到 `testing.rs`（110 行，原路径与测试门控不变）。缓存锁、注入环境槽、来源记录、客户端刷新标记和后台任务仍由门面统一管理；超时、错误处理、缓存容错和原生来源读取保持不变。
- **预设选择**：`ProviderPresetSelector.tsx` 935 → 233 行；新增 `PresetPicker.tsx`（474 行，搜索、分类与预设列表）、`PresetVersionSwitch.tsx`（206 行，套餐/地区切换及表单修改确认）、`PresetIdentity.tsx`（58 行，共用图标与路由标记）。步骤注册、Portal 和预设条保留在原组件；公开类型和辅助函数仍可从原路径导入，表单事件侦听与清理、确认状态及 DOM 保持不变。
- **用量仪表盘**：`UsageDashboard.tsx` 1,016 → 770 行；新增 `UsageFilterMenus.tsx`（313 行，供应商/模型级联菜单与日志工具栏）。仪表盘仍拥有筛选状态、刷新/同步、分页及布局；模型查询仍随子菜单展开挂载，没有新增 DOM 包裹。

源码核对：Pi 的 43 个函数、全部迁移类型/常量与原实现一致；Codex 官方模型的 48 个模块/测试辅助函数保持一致；15 个预设函数正文经独立 AST 对照一致；展开用量菜单并还原纯计算字段后，主函数与原实现经格式化一致。后端原测试只补导入，前端测试未修改。同步更新贡献指南中的模块职责。盘点从 14 个超 800 行文件降到 10 个。

验证：

- Rust `cargo check --all-targets --features test-hooks`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；隔离测试目录中完整 `cargo test --features test-hooks` 一次通过：3,396 项单元测试、209 项集成测试，15 项按原设置忽略。
- 前端 `pnpm typecheck`、`pnpm format:check`、`pnpm knip`、`pnpm build:renderer` 通过。首次 Knip 指出无调用的 `VisiblePresetRow` 类型重导出；将该类型定义留回原入口，并由子模块使用 `import type`，复查通过。运行时代码未受影响。构建仍提示部分 chunk 超过 500 kB，未调整打包策略。
- 前端完整 `pnpm test:unit --maxWorkers=2 --minWorkers=1` 一次通过：353 个文件、4,518 项测试，覆盖预设选择、版本切换确认、用量筛选与跨页面调用。
- macOS/Linux、真实 Agent/API 和人工界面交互未实际验证。临时搬移脚本均已删除，验证日志保留在忽略的 `release/logs/`。

剩余候选的只读评估：下一批优先考虑 `commands/provider.rs` 的 Claude → Desktop 导入业务下沉、`session_manager/search.rs` 的索引存储与文本处理分离，以及 `ProviderCard.tsx` 的账号状态展示。`presentation.ts` 当前是内聚的纯展示规则，`database/dao/providers.rs` 的行解码和保存事务也不宜机械拆开。盘点脚本只扣除末尾名为 `tests` 的内联测试模块，其他命名的测试模块仍计入行数，因此候选数与行数只作审阅提示。

## 2026-12-01 剩余大文件：第六批（导入服务、会话搜索、Codex 投影、账号展示）

沿用 `feature/maintainability-tray-auth`，保留第三至第五批改动。本批完成后用户明确授权提交、合入本项目 `main` 并推送 `origin`；合并前执行最终验证并核对远程主线。

- **Claude → Desktop 导入**：`commands/provider.rs` 1,019 → 632 行；转换、模型安全检查和路由映射下沉至 `services/provider/claude_desktop_import.rs`（生产代码 177 行，含测试 461 行），命令只保留 `run_db_task` 适配，原 10 项路由测试随业务迁移。
- **会话搜索**：`session_manager/search.rs` 861 → 410 行；新增 `search/index.rs`（334 行，SQL/FTS 与完整事务）和 `text.rs`（139 行，正文收录与 Unicode 高亮）。全局索引/进度状态、锁内开关复核和后台同步仍在门面。独立派生缓存的重建与损坏修复保持原行为，不涉及用户原始会话或主库格式迁移。
- **Codex 配置投影**：`live/project/codex.rs` 895 → 254 行；新增 `codex/routes.rs`（263 行，路由与凭据解析）和 `patch.rs`（411 行，TOML 补丁）。原公开入口继续重导出，凭据回退拒绝、补丁应用顺序、原位格式保留和最终有效路由校验保持不变。
- **供应商账号展示**：`ProviderCard.tsx` 894 → 804 行；新增 `ProviderCardAccountLines.tsx`（171 行，Codex/Copilot/xAI 账号行）。查询、启用与刷新条件、账号解析、套餐缓存键、展开状态和分支优先级保留在父组件；只移动展示和三个显示用派生值，未为跨过 800 行阈值继续拆散状态。

源码核对：搜索的 35 个函数及类型/常量保持一致，31 项原测试正文未变；Codex 投影的 38 个函数及类型/常量保持一致，原测试文件未变；展开账号展示组件后，整个父函数与原实现经格式化一致。盘点从 10 个超 800 行候选降到 7 个。

**按当前数据规则删除自动补建**：删除 Grok 导入前的 Safety net、Grok 第三方配置导入后的历史补种，以及 Claude → Desktop 导入末尾自动补官方卡。用户显式新增官方预设的两条命令、DAO 创建方法与有效 Grok 原生官方配置的手动导入保持。新增回归验证删除官方卡后零项/正常/重复 Claude 导入都不恢复该卡；Grok 仅导入当前第三方配置，文件缺失、损坏 TOML、残缺自定义配置报错且不新增卡片、不改当前项、不覆盖原文件。更新列表注释与中、英、日相关使用文档。

最终验证：前端 `pnpm typecheck`、`pnpm format:check`、`pnpm knip`、`pnpm build:renderer` 通过；完整前端回归 353 个文件、4,518 项测试通过。Rust `cargo check --all-targets --features test-hooks`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；隔离 `AGENT_PARTY_TEST_HOME` 中完整回归一次通过，3,397 项单元测试、209 项集成测试，15 项按原设置忽略。生产构建仍有原有的大 chunk 提示。macOS/Linux、真实 Agent/API 和人工界面交互未实际验证。

### 2026-12-02 Windows 复核

本项目 `origin/main` 的 `ed8f7298` 已包含第三至第六批改动。对照其父提交 `30149452` 复核了第六批四处拆分。中、英、日 Claude Desktop 手册均已说明官方卡可从预设主动添加。再次运行职责盘点，仍有 7 个生产文件超过 800 行。

全目标 Cargo 检查、格式和 Clippy 通过。隔离测试目录中的首次单元回归有 3,395 项通过、15 项忽略，另有两项在创建目录符号链接时遇到 Windows 错误 1314。集成回归首次有 202 项通过，Skill 同步用例也遇到 1314，随后六项 WorkBuddy 用例遇到共享锁中毒。三个需要建链的用例在有权限的进程中逐项复验通过，六项 WorkBuddy 用例在普通权限的新进程中通过。合计 3,397 项单元测试和 209 项集成测试取得通过结果。

本机用项目指定的 pnpm 10.12.3 按冻结锁文件恢复缺失依赖。前端首轮在 Node 26 下有 4 个文件共 9 项失败。App 集成测试改为在收集用例时加载应用，避免首次编译计入单个用例的 5 秒时限。jsdom 测试统一使用该窗口的 `localStorage`，让缓存清理可以枚举已写入的键，存储不可用用例也能通过 `Storage.prototype` 模拟读写失败。保留原断言和超时设置后，Node 26 下这 4 个文件的 110 项用例全部复验通过。

在仓库指定的 Node 22.12.0 下运行 `pnpm test:unit --maxWorkers=2 --minWorkers=1`，353 个文件、4,518 项测试全部通过。类型检查、格式检查、Knip 和前端生产构建通过。构建仍提示部分 chunk 超过 500 kB。本次复核在 Windows 上完成。

## 2026-12-02 第七批（供应商列表、配置类型和官方预设）

- `components/providers/presentation.ts` 从 1,135 行降到 136 行，保留共享卡片类型和启动器操作。直连、路由和聚合视图移入 `presentation/switchSections.ts`，共存式应用的分组和操作移入 `additiveSections.ts`。列表和卡片继续通过原入口使用这些规则。
- `src-tauri/src/provider.rs` 从 1,127 行降到 740 行。跨应用供应商配置和三种 Agent 投影移入 `provider/universal.rs`，OpenCode 原生配置类型移入 `provider/opencode.rs`。迁出的展示函数、配置投影和序列化声明均与拆分前逐段比对。
- `database/dao/providers.rs` 从 1,014 行降到 755 行。官方预设的查询、首次初始化和用户手动添加与预设定义一起放在已有的 `providers_seed.rs` 中。

原先启动时缺少初始化标记或读取标记失败，都会尝试添加官方卡。现在只有建表时明确标为待初始化的新库会在导入原生配置后添加预设，写入预设与更新标记使用同一事务。已有库缺标记时跳过，读取失败或标记值非法时报错。手动添加保留已有同 ID 的配置。新增回归覆盖删除后再次启动、缺失和非法标记，以及首次写入中断后的回滚与重试。

盘点从 7 个超 800 行的生产文件降到 4 个。本批聚焦供应商展示和数据层，剩余候选为 `mode/stack.rs`（871）、`privacy_filter/secrets.rs`（821）、`ProviderCard.tsx`（804）和 `subscription_grok.rs`（803）。

Windows 验证使用现有依赖和 Node 22.12.0。前端 353 个文件、4,518 项测试一次通过，类型、格式、Knip、生产构建通过。构建仍提示部分分块大于 500 kB。

Rust 全目标检查、格式和 Clippy 通过。完整回归中，3,397 项单元测试通过（含两项新回归），15 项原有忽略。集成测试首轮 202 项通过，六项 WorkBuddy 用例受共享锁中毒影响，在普通权限的新进程中全部通过，累计 208 项集成测试通过。另有两项单元测试（Codex 模型目录越界链接、Grok 会话目录循环）和一项 Skill 同步集成测试在创建符号链接时遇到 Windows 错误 1314，本批未取得这三项的通过结果。

## 2026-12-02 第八批（聚合模型、关键词预筛、Grok 账单和共享徽标）

| 原文件 | 行数 | 拆出的职责 |
|---|---:|---|
| `mode/stack.rs` | 871 → 560 | `stack/models.rs` 根据供应商配置生成可发布模型、选择器说明和默认选项。成员读取、ID 编解码和请求解析继续通过 `stack` 入口。 |
| `proxy/privacy_filter/secrets.rs` | 821 → 706 | `secrets/keyword_gate.rs` 编译关键词、选择候选规则，管理 Unicode 小写匹配和自动机不可用时的匹配路径。 |
| `services/subscription_grok.rs` | 803 → 535 | `subscription_grok/billing_response.rs` 解码 gRPC-web 帧、状态消息和 protobuf 账单数据。请求、凭据状态和额度展示仍由订阅服务处理。 |
| `components/providers/ProviderCard.tsx` | 804 → 763 | `CardChipBadge.tsx` 提供通用徽标和健康徽标。DSH 账号卡直接引用徽标组件。 |

对照拆分前源码核对了迁出的模型投影、关键词预筛、账单解码和徽标渲染，以及原卡片的查询和状态逻辑。盘点脚本共扫描 2,072 个源码和测试文件，其统计范围内超过 800 行的生产文件由 4 个降为 0 个。

前端首轮运行中，两个页面测试文件有三项失败。项目环境测试将页面和懒加载面板的模块加载移到每项用例的准备阶段，保留原断言、超时和模块隔离。两个文件的 44 项定向复验通过，随后按指定并发完整重跑，353 个文件、4,518 项全部通过。类型、格式、Knip 和生产构建通过。生产构建仍提示部分分块大于 500 kB。

Rust 全目标检查、格式、Clippy 通过。隔离回归中 3,397 项单元测试、208 项集成测试通过，15 项按原设置忽略。最终核对 `stack::codex_model_ids` 的公开路径后，三个改动模块的 52 项测试再次通过。另三项用例单独在普通 Windows 进程中运行，均在准备符号链接时遇到错误 1314，涉及 Codex 模型目录、Grok 会话目录和 Skill 同步。
