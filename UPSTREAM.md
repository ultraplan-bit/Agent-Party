# 上游审阅记录

当前产品名为 Agent Party，独立维护者为 ultraplan-bit，项目仓库位于 https://github.com/ultraplan-bit/Agent-Party。下文保留真实来源链接与提交位置。本文中的产品标识符已统一为当前名称，历史原文以对应提交为准。

## 2026-12-23：安全依赖、MCP/Skills、Model Fetch、会话与跨平台修复已吸收

- 用户授权：按本轮审阅建议直接吸收适合 Agent Party 架构的上游改进；实施分支 `feature/upstream-sync-20261223`，基于本项目 `main` 的 `53607f71566aa506ee645cd61260fe7880abd51b`。
- 审阅范围：`3cd481c0b..04d62a086`（共 543 个上游提交，覆盖 `v4.0.44`–`v4.0.60` 及之后 13 个提交）。
- 架构取舍：未新增额外第三方 crate（如 `dunce`/`plist`/`ring`）；未引入上游内置代理转发协议转换、CodeBuddy/ZCode/Qoder 新 Agent、上游 Auth Center、商业赞助预设或旧版本数据库迁移逻辑；继续保留本项目 CPA 内核路由、Cargo Workspace（`agent-party-core` / `agent-party-cli` / `src-tauri`）与 schema v32 统一供应商库。

| 来源提交 | 已移植内容 | 本项目适配 |
| --- | --- | --- |
| `021eaa54a` | 升级 `rustls`（0.23.49）、`rustls-webpki`（0.103.17）、`webpki-roots`（1.0.12，吊销 eMudhra emSign CA，CVE-2026-111943）与 `quinn`/`quinn-proto`（DoS 修复）；`.node-version` 升至 `22.23.4` | 通过 `cargo update` 精准升级 `Cargo.lock`，并为 `rustls::crypto::ring::default_provider` 补 `#[allow(deprecated)]`。 |
| `32607bfbb` | Unix 下收紧默认应用配置目录权限为 `0700`（不穿透符号链接、不改他人目录） | 适配 `~/.agent-party` 及 `DeviceStore` / `env_manager` / `settings`。 |
| `96105c6c9` | `tauri.conf.json` 的 CSP `img-src` 允许 `blob:` 修复打包版会话图片显示 | 新增 `tests/config/tauriCsp.test.ts` 回归。 |
| `6c5f88a71` + `073096878` | 全局与测试 HTTP 客户端统一将 `socks5://` 转为 `socks5h://` 远程 DNS 解析、隐藏不可解析 URL 凭据、导入/恢复后热重载全局代理并透传前端测试错误 | 保留保存的原代理 URL 及 CPA 常驻代理同步。 |
| `1364f7c5e` | macOS `Info.plist` 声明 `CFBundleLocalizations` 支持 WKWebView 右键菜单多语言 | 补齐 `tests/config/languages.test.ts` 校验。 |
| `8a4fb544a` + `2a21d899a` + `e5d83c16f` + `b5d9c48b7` | Windows 最小高度 640→560、隐藏到托盘前先存窗口几何且忽略隐藏态 1×1、关闭退出前先隐藏防白闪、仅 Windows 退出前隐藏托盘防 Linux Mint 崩溃 | 适配 `src-tauri/src/shutdown.rs`、`tray/actions.rs` 与 `window_fit.rs`。 |
| `889e3f94b` + `7b1c88c22` + `253a49e7e` + `7f8215ee7` + `cdca31153` + `20e027f00` | Windows 生命周期脚本 `/S` 环境变量防空格括号断裂、PowerShell 路径单引号转义、Claude 临时设置文件名强制 ASCII、POSIX 路径安全字符白名单引用、Bash 退出恢复前台作业控制、Ghostty `--input=raw:` 恢复 | 落位于 `misc.rs`、`terminal_launch/`、`tool_lifecycle_command/layout.rs` 与 `session_manager/terminal/mod.rs`。 |
| `029e6f0e3` + `c22aea215` + `c85273670` + `f22d739bc` + `07b166d95` | JSONC 删除成员不留空白行、DSH 读取剥离 UTF-8 BOM、OMP 支持 `providers: {}` 初始配置、Claude 墓碑清理退避重试、WebDAV PUT 半截断连接自动重试一次 | 落位于 `agent-party-core` 对应模块并保留现有单测。 |
| `7f64fc268` + `d2d5744a7` + `348e90d86` | Codex 顶层整数编辑跳过多行字符串示例并支持下划线/进制字面量；`normalizeTomlText` 保留紧邻弯引号的合法 TOML 字符串 | 适配本项目 `src/utils/codex/modelConfig.ts` 与 `textNormalization.ts`。 |
| `e752202c9` + `dfb84fd59` + `ee48eff08` + `a02c3a169` + `dc5145dab` | MCP `toolCallTimeoutMs` 换算为 Codex `tool_timeout_sec`、保留 Codex 自管 `node_repl`/`computer-use`、OpenCode v2 `mcp.servers` 读写兼容、Hermes/OpenCode 远程 MCP 导入为 `http`、保留空参数占位 | 落位于 `mcp/{codex,hermes,opencode}.rs`、`opencode_config.rs`、`codex_config/live_files.rs` 与 `mcpDraft.ts`。 |
| `27b0a3875` + `b82ef6082` + `31ef8c3a0` + `f52aeb1b0` + `52ef598b5` + `5a6a69eab` + `3332f2938` | Skills Windows 无权限时回退 NTFS Junction、Antigravity 全平台真实复制+启动修复、`skills.sh` 查找隐藏客户端目录、跳过 Pi/OMP 未托管条目、失败只回滚单格、同仓库同名显示相对路径、缺失主副本记录检测与安全清理 | 适配本项目 `SkillStorageLocation::AgentParty`、Profile 失效标记与拆分后的 `skills/panel/` 前端组件。 |
| `1b6355fa8` + `0db20b467` + `e10cda45e` + `9f6bd5770` | Model Fetch 支持 Anthropic `has_more`/`last_id` 翻页、`ANTHROPIC_API_KEY` 发 `x-api-key` + `anthropic-version`、Gemini 协议兼容 New API 裸 `name`、过滤图片/视频/向量/重排非对话模型 | 适配 `model_fetch.rs` 与 `useClaudeModelFetch.ts` / `useDesktopProviderActions.ts`。 |
| `411687cdb` + `ac78878b1` + `8fb0f4bca` + `9bdb7973b` + `deb12b5c6` + `2f4ed00fa` + `4fb27701f` + `fb2a55a39` | OpenClaw 读取每 Agent SQLite 活跃会话与 zstd 事件、隐藏 DSH subagent 子会话、探测 `~/.codex/sqlite/state_5.sqlite`、恢复分叉 Claude 会话目录与标题、大纲“只看章节”开关、Markdown 复制/导出跟随当前视图并含终答图片标签、Win/Linux reveal 目录直接进入 | 保留本项目会话 handoff/fork 能力，无新增 `dunce` 依赖（手写去除 `\\?\` 前缀）。 |
| `7946f7e8d` | 定期维护与轻量模式释放 SQLite（含只读连接）冷页、关闭空闲 FTS5 连接、清理并限流 Codex replay cache | 适配本项目双连接 `Database::shrink_memory` 与 `session_usage_codex/cache.rs`。 |
| `80b6a0030` + `ae7cc91ee` + `874110d9f` + `12f4b6aa5` + `997108791` + `5c494729b` + `a27869569` + `310b1c6ce` + `0b7e5cba5` + `60eb38811` + `2a95eae4e` + `3cb4f67e4` + `f19c65c9f` | Pi 大体积会话按行限流导入并读取 `durationMs`、DSH 统计 `compaction/summary`、用量脚本失败脱敏日志、定价表大小写无关排序、点号 Claude / Fireworks `p` / MiniMax 简写 / Gemini Helium 匹配及最新内置模型定价更新 | 按本项目模块化 `database/model_pricing/` 更新种子价，不引入旧库迁移修补。 |
| `84dd06389` + `c91b52a74` + `a66f88621` + `ea7bd2f57` + `c0ec2d700` + `c30eb4080` + `74b260e0e` + `2cc9b262f` | OpenClaw 编辑同步新增模型到 `/model` 目录、OpenCode 空白显示名回退模型 ID、长 DropdownMenu 滚动、Toast 保留换行、会话删除弹窗列表滚动、全屏面板屏蔽列表 `Cmd/Ctrl+F`、取消 SQL 导出静默返回、移除 `tsconfig.json` `baseUrl` | 对齐本项目现有结构与测试夹具。 |

### 本轮暂缓（留待后续专项）

- **WebDAV / S3 端到端加密（`103ed399a`）**、**`modelinfo.dev` 定价源切换（`8ffd326c0`）**、**MCP 未纳管发现与勾选导入（`75272b3ff`）**、**一键重启桌面端应用（`d510f7652`）**、**OpenCode Desktop 探测与保护（`04d62a086`/`c8388dd25`）**、**热力图区间选择与行内抽屉（`b00a3efb3`）**：涉及较大 UI/协议面或新增依赖，后续按产品需求单独立项。

## 2026-11-28：安全、数据保护与兼容性修复已吸收

- 用户授权：选择性吸收上一轮审阅中适合本项目的修复；完成验证后，用户于 2026-11-28 明确授权合并，按项目约定提交、合入 `main` 并推送 `origin/main`。
- 实施分支：`feature/upstream-fixes-20261128`，基于本项目 `main` 的 `94b68ae9b14eec13f37f4986ddb92c233e1a691e`。
- 来源范围仍为 `92f61db1..3cd481c0`，本轮不扩大至新的上游提交。下列 21 个来源提交已选择性吸收并通过本机验证。11 月 27 日的记录为当时审阅快照，当前采用状态以本节为准。
- 没有更新依赖、项目版本或数据库版本；本项目 schema v28、Profile/项目部署接口和已移除的赞助内容继续保留。

| 来源提交 | 已移植内容 | 本项目适配 |
| --- | --- | --- |
| `31575905` | SQL 导入禁止触发器/视图、限制 512 MiB 输入及 30 秒执行 | 不引入 WAL；增加本项目项目 Profile、作用域与状态的 SQL 往返回归。 |
| `e7915ecf` → `dce5608b` | QuickJS 后台单次执行；禁止重定向与请求自身代理；2 MiB 响应限制；模板转义和深链地址检查 | 保留现有 Profile 缓存失效；补强明确错误类型、释放监听后访问、特殊字符测试。 |
| `9f1c1bb5` | 通配监听下根据连接来源检查 Host | 补同一 TCP keep-alive 连接连续请求及监听注册/释放验证。 |
| `d2bb4c8d` | 数据库/SQL Unix 权限、备份文件名、CONNECT 边界、深链危险参数提示 | CONNECT 适配当前无连接池实现；只接受 HTTP/1.0、HTTP/1.1，补伪状态行回归。 |
| `536eb802` | Claude/WorkBuddy/Antigravity 不可读账号文件先改名保存 | 不引入 CodeBuddy；补强保留失败时禁止持久化空表，覆盖 Windows 文件占用路径。 |
| `d187cc0e` | OpenClaw 写配置保留完整 JSONC 块注释 | 复用本项目已有 JSONC 解析器；保留非 ASCII 文件尾注释测试。 |
| `01441512` → `078ea4a8` | shell 环境变量只删除选中行，保留原换行及其他同名行 | 沿用上游按行号校验和自下而上删除；核心行为为 Unix 平台。 |
| `1a3d75f1` | Hermes 测试目录遵循 `AGENT_PARTY_TEST_HOME` | 在本轮后端测试前实施；保留运行时显式目录覆盖。 |
| `60bb09b6` | 清除第三方 Key 残留时保留 Codex 暂存 OAuth | 保留真正登出及官方/第三方往返原有回归。 |
| `84e4612c` → `8b045ff7` | SSE 按单事件限量；转换器 64 MiB 上限并明确失败 | 各协议转换器、历史旁路读取与 JSON fallback 一起适配。 |
| `1fba4e16` | 原生第三方 Responses 并行工具结果重排 | 保持官方透传、用户轮次及 reasoning 顺序。 |
| `148c1005` | Chat 转 Responses 推理 ID 增加序号 | 只适配本项目测试位置，不带入邻接 Mistral 修改；不改写已保存的旧会话。 |
| `4c9e5c3b` | OpenCode 2.4 `session_part` 读取、全文、搜索修订及删除 | 不改本项目主库；保持旧格式及会话隔离。 |
| `bb1b58a5` | Gemini `.env` 简单引号/行尾注释读取 | 额外修复本项目定向清理：兼容旧原始值和新解析值，保留未匹配行及布局。 |
| `d010759e` | Skills ZIP 保留 Unix 可执行位、剥离特殊权限并遵循 umask | 保留现有 SSOT 替换/回滚和项目部署路径。 |
| `119534e7` | Windows agy 版本检测使用后台命令 | 复用已有 helper，不改安装检测接口。 |
| `1963028e` | Gemini Chat 网关工具 schema 兼容 | 只针对 Responses→Chat 的 Gemini 模型放宽非字符串 enum，允许值写入 description；保留同名参数和 default/examples 数据。 |
| `8162adb3` | Gemini 长工具历史签名保留 | 严格按 provider/session/call ID 匹配，保留有界缓存。 |

### 验证记录

- TypeScript、Prettier、Knip 与前端生产构建已通过；构建仍有现有大 chunk 提示。
- 前端完整 Vitest：347 个文件、4,477 项测试全部通过（`corepack pnpm test:unit --maxWorkers=2 --minWorkers=1`）。
- Rust `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 全部通过。完整 `cargo test -- --test-threads=4`：5,164 项单元测试 + 218 项集成测试通过，共 5,382 项通过，11 项原有忽略，零失败；测试使用独立 `AGENT_PARTY_TEST_HOME`。
- 新增账号保留失败、项目 Profile SQL 往返、同连接 Host 检查、CONNECT 状态解析和 Gemini 定向清理回归均通过；`git diff --check` 通过。
- 当前验证主机为 Windows；Linux/macOS 的文件权限、umask、shell 删除分支以及真实 GUI 下 agy 控制台闪烁尚不能由本机自动测试确认。

### 本轮暂缓

下文“值得后续单独适配”和“暂缓或不采用”的候选仍维持原决定：安装检测/升级、故障转移与全局代理并发、WAL/连接池、搜索性能、统计与自动额度开关独立处理；CodeBuddy/ZCode、Fusion、新绑定流程不纳入本轮。没有恢复赞助预设或照搬上游版本/发布改动。

## 2026-11-27：首次记录，尚未吸收

- 本项目：`origin`，[本项目仓库](https://github.com/ultraplan-bit/cc-switch)；基于本项目 `main` 的 `94b68ae9b14eec13f37f4986ddb92c233e1a691e`。
- 上游：`upstream`，[原始上游仓库](https://github.com/farion1231/cc-switch)，主分支 `main`；本次新增该 remote，仅用于读取。
- 共同祖先：`92f61db17543fe2e2d0490fe5b4515eed92a1b2d`。此前未发现单独的上游审阅记录。
- 本轮审阅截至：`3cd481c0ba447cca53d3053d2d2c179e1bd18e7e`，提交时间为北京时间 2026-11-27 22:59:15。
- 范围：共同祖先之后的 111 个上游提交。本项目另有 8 个独有提交。
- 获取时最新正式版：`v4.0.43`，发布于北京时间 2026-11-26 23:29:48；标签指向 `754fed72d428c66c1e6ed45f38601ac25ded90c6`。本轮范围中 84 个提交已包含于该标签，另外 27 个在标签之后。
- 方法：筛查 111 个提交的主题、文件范围及 v4.0.40–v4.0.43 发布说明，深入检查下列候选的补丁、相关调用和测试。发布说明中有些内容早于共同祖先，未重复列为新增候选。
- 状态：**所有候选均未吸收**。仅获取远程记录、进行只读审阅和记录取舍，没有修改业务代码、提交、合并或推送。本轮没有运行候选代码的编译或测试。

下次审阅新增提交可从本轮截止提交继续，但下列待处理候选仍需保留。可以用 `git log --reverse --oneline 92f61db1..3cd481c0` 重现本轮完整提交清单。

## 整合边界

1. **数据库版本已经分叉。** 本项目 v28 增加 `profiles.project_path`；上游 v28 增加 CodeBuddy 的 MCP/Skills 开关，v29 增加 ZCode 开关。不能覆盖本项目 `27 → 28` 迁移或直接套上游版本号。安全修复本身不需要这些新 Agent 的迁移。
2. **安装检测接口已经分叉。** 本项目 `ProjectEnvironmentPanel` 使用 `installReports` 中的 `runnable/error` 判断项目部署是否可执行；上游安装概览移除了这些字段。必须保留本项目 `localOnly`、环境变更代次和晚到响应隔离，分离展示概览与实际部署预检。
3. **配置应用状态必须保留。** 本项目增加了全局/项目 Profile 和资源部署。路由、供应商切换、缓存失效、MCP/Skills 修改均要验证这些路径；例如过期故障转移结果不能清除当前 Profile 状态。
4. **继续保留本项目的产品取舍。** 不恢复赞助广告、第三方预设入口或旧 Profile 界面；不照搬上游版本号、发布配置、官方身份文案。
5. 相对共同祖先，本项目修改 236 个文件，上游修改 511 个文件，其中 81 个文件重叠。文件重叠只是适配线索，并不等于逐个存在文本冲突。
6. 本轮范围内 `LICENSE`、Rust 工具链与 pnpm 锁文件未改变；`package.json`、Cargo 清单及 Cargo 锁文件的差异仅为项目版本号。下列移植不应顺带新增依赖。保留上游版权及采用代码的来源说明。

## 建议第一批：安全与数据保护

| 来源提交 | 价值与采用方式 | 依赖、限制和验证重点 |
| --- | --- | --- |
| `31575905` | 加固 SQL 导入：禁止 trigger/view，输入上限 512 MiB，执行期限 30 秒。建议优先独立移植。 | 不依赖上游 WAL，不改 schema。验证 trigger/temp-trigger/view、递归 SQL 中断、大小边界、合法备份往返及本项目 Profile 数据保留。输入/时间限制不等于绝对内存隔离。 |
| `dce5608b`，建议配套 `e7915ecf` | 用量脚本禁止重定向和请求自身代理端口，响应限制 2 MiB，正确转义模板变量；配套改为后台线程单次执行 QuickJS。 | 按现有客户端结构移植，保留深链导入后的 Profile 缓存失效。验证重定向目标没有收到请求、有/无 Content-Length 超限、引号和模板插值保真、普通/custom 模板、无限循环及慢网络。依赖重定向或大响应的自定义脚本将明确失败。 |
| `9f1c1bb5` | 监听 `0.0.0.0` / `::` 时，同机连接仍检查 Host，补齐 DNS 重绑定防护。 | 与脚本修复同改 server，需顺序整合。验证通配监听、keep-alive 后续请求、IPv4 映射 IPv6、LAN 访问及已配置的自定义主机名；同机自定义域名须遵循现有客户端主机设置。 |
| `d2bb4c8d` | 按模块移植数据库/SQL 文件权限、备份文件名校验、CONNECT 响应边界、深链危险参数识别。 | Unix 权限修复不代表新增 Windows ACL 保护。CONNECT 部分基于上游连接池，但可适配当前 `connect_via_proxy`，不必引入连接池。验证 0600、Windows 冒号/路径穿越、16 KiB/64 行限制、截断/伪状态、编码凭据及深链正常参数不误报。 |
| `536eb802`（正式版之后） | 账号文件无法解析时先保留原文件，避免随后空表保存覆盖 Claude、WorkBuddy、Antigravity 账号。建议补强后移植。 | 本项目没有 CodeBuddy，不能照搬全部文件。上游改名失败后仍返回空表，保护并不完整；应使保留失败阻止后续覆盖，并补充该失败路径测试。已有损坏文件保留测试可移植。 |
| `d187cc0e` | OpenClaw 写配置时保留完整块注释，避免丢失 `*/` 结尾而破坏 JSONC。 | 边界清晰，无新增依赖，与本项目修改无直接文件重叠。验证配置可重新解析、非 ASCII 注释和文件末尾注释。 |
| `01441512` + `078ea4a8`（后者在正式版之后） | 删除 shell 环境变量时保留原行尾，并只删除用户选择的那一行。 | 必须组合采用；验证重复变量、同文件多行、自下而上删除、失效行号、CRLF/LF/无末尾换行。不是完整的并发编辑保护；主要行为需 Unix 验证。 |
| `1a3d75f1`（正式版之后） | 测试中的 Hermes 目录遵循 `AGENT_PARTY_TEST_HOME`，避免环境变量把测试引向真实目录。 | 建议在下一轮大规模后端测试之前采用。验证 HERMES_HOME/LOCALAPPDATA 已设置时仍落在隔离目录；保持正常运行时的目录优先级。 |

## 建议第二批：兼容性和明确的功能修复

| 来源提交 | 价值与采用方式 | 验证与适配重点 |
| --- | --- | --- |
| `60bb09b6`（正式版之后） | Codex 切换时不把第三方 Key 残留误判为主动登出，保留暂存 OAuth。范围小，优先。 | 官方→第三方→官方往返、残留清理、真正登出。补丁文本适用检查通过。 |
| `84e4612c` → `8b045ff7`（后者在正式版之后） | SSE 限制按事件而不是网络 chunk 计数；转换器增加 64 MiB 单事件上限。建议成组移植。 | 多事件同 chunk、任意 UTF-8/CRLF 切块、超限前后事件、JSON fallback；转换超限要明确失败并停止读取，不能静默丢弃工具调用。 |
| `1fba4e16` | 修复原生 Responses 并行工具结果被提示消息打断后遭网关拒绝的问题。 | 串行/并行、缺失输出、同名工具、用户轮次和 reasoning 顺序；官方透传不变。补丁文本适用检查通过。 |
| `148c1005` | Chat 转 Responses 的推理 ID 加序号，避免切回官方时被当作官方历史条目回查。 | 验证 32 位十六进制 ID、流式 added/done/completed 及非流式一致性。测试上下文需适配，无需为了文本冲突捆绑其他功能。不会修复既存旧会话中的 ID。 |
| `4c9e5c3b` | 读取 OpenCode 2.4 的 `session_part`，恢复助手消息、全文和搜索/删除一致性。 | 兼容旧库、ordinal 顺序、混合内联/分表内容、跨会话引用拒绝、删除关联行；不涉及本项目主库迁移。文本适用检查通过。 |
| `bb1b58a5` | Gemini `.env` 正确处理简单引号与行尾注释，避免 Key/URL 带引号。 | 验证真实导入、复杂值保留必要引号及回写；不是完整 dotenv 解析器。 |
| `d010759e` | Skills 跨机 ZIP 同步保留可执行位，同时清理特殊权限并遵守 umask。 | 与项目部署回归联测；可执行/普通文件往返、特殊权限、符号链接和重复条目。核心权限行为需 Linux/macOS 验证。 |
| `119534e7`（正式版之后） | Windows 上 agy 版本探测使用后台命令，避免弹控制台。 | 独立小改动，已有 helper 可复用；需在实际 Windows GUI 中触发探测确认。 |
| `1963028e`（正式版之后） | Codex 工具 schema 适配 Gemini Chat 网关。 | 限定 Gemini，验证名为 encrypted/enum 的真实参数及 default/examples 不被误改，其他模型不变。会放宽部分 enum 约束，应单独验收。 |
| `8162adb3` | Gemini 长工具历史保留被完整轮次缓存淘汰的签名。 | 验证长历史、部分并行调用、调用 ID 严格匹配、跨 provider/session 隔离及缓存上限。 |

## 值得后续单独适配

| 候选 | 价值 | 暂不与第一批混合的原因 |
| --- | --- | --- |
| `3c49b5cd` OpenCode 1/2 版本线；`d07f86ef` Pi 自更新 | 避免升级时装错 npm 包或重复安装。 | OpenCode 查询部分依赖 `5adff00c` 的结构，需移植选包行为并保留本项目 localOnly。验证 npm/pnpm/bun/brew、Windows shim、WSL、严格别名识别；Volta 版本线仍有识别限制。Pi 需校验 managed-install kind 和 launcher。 |
| `5adff00c` + `2ccbfe2b` 安装检测并发与概览 | 更早展示安装状态、减少串行探测等待。 | 上述 runnable/error 接口分叉会影响本项目部署预检。需保留项目环境相关测试及环境变更代次，独立设计概览与预检。 |
| `e8eb86d3` 故障转移版本检查 | 旧请求的失败结果不再覆盖用户刚选择的路由。 | 上游基于 `4e10bd85` 的新 Database/read_cache。可只移植版本/锁逻辑；过期结果既不能改路由，也不能清除本项目当前 Profile。 |
| `bf4cc69f` 全局代理配置原子发布 | 防止代理 URL、HTTP client 和保存顺序不一致。 | 补丁依赖 `aaf6ee96` 懒初始化及脚本安全改动上下文。需按本项目现有状态适配，验证并发 HTTP/SOCKS/直连切换和 localhost 绕过。 |
| `4e10bd85` 数据库 WAL/读缓存；`83a3161f` 连接池 | 减少数据库热路径等待和重复建连。 | 涉及缓存失效、回滚、备份替换、退出 checkpoint、持久化和连接生命周期；不能只摘 WAL 开关。需包含本项目 Profile/项目部署整套回归。 |
| `3da2c3ca` → `2372b113` 会话短词索引与取消搜索 | 中文一两字搜索更快，旧搜索跨 IPC 及时取消。 | 会重建独立会话索引，需验证结果一致性、读取并发、取消和索引文件关闭删除；独立索引不等于主库 WAL 改造。 |
| `d4290287` TPS/首字统计；`9967927c` Claude 实际请求耗时 | 排除失败请求、元数据和异常突发对速度的误导。 | 前后端统计口径须一致；SQL 补丁有前置 median 重构上下文。验证空帧、失败响应、隐藏思考、10,000 tok/s 上限和旧日志兼容。 |
| `9d464634` 官方额度自动查询开关 | 用户可仅手动查询，启动读取设置前也不发额度请求。 | 横跨 hooks、授权中心和托盘，需去掉本项目没有的 CodeBuddy 部分。覆盖挂载/定时/聚焦/重连/托盘及手动全部刷新；DeepSeek 登录状态中的余额不在该开关范围内。 |
| `3b7a7ed9` 按需语言包与隐藏托盘暂停刷新 | 降低启动加载量和后台唤醒。 | 与本项目启动阶段的 Agent 可用性、Profile 初始化及查询导入重叠；需验证首次语言、语言切换、初始化错误和托盘重新显示。 |

## 暂缓或不采用

- **CodeBuddy / ZCode 新 Agent**：`e6fd4acc`、`d26be6ec` 及各自后续修复暂缓。这是产品扩展，涉及数据库迁移、账号、MCP/Skills、表单和会话/用量；先确定是否纳入本项目，再重排迁移，不能按上游版本号直接合入。
- **Copilot Fusion Auto**：`6da092fa`、`c18f4b0a` 暂缓。涉及会话路由、授权和多协议转换的大改，应有使用需求后独立验收。
- **Antigravity 官方卡绑定和云快照锁**：`358da7a3`、`ba108cf1` 作为一组候选保留。本项目尚无新的绑定入口，单独搬快照补丁没有对应触发路径；未来引入时保留锁顺序及失败回滚测试。
- **新增/升级赞助预设**：`f81715e5` StringAI、`c446b982` SudoCode 不采用，符合本项目已移除赞助内容的取舍。
- **模型/供应商预设更新**：例如 `1da9baf5` TeleAI，仅在实际需求明确时单独评估，不借更新恢复第三方预设入口。
- **上游版本号、发布文档和纯重构/测试删减**：不为追齐版本而照搬。已有有效测试继续保留；不批量移植 `148ca40a`、`b4c35faa` 这类整理提交。

## 后续执行与验证

1. 从本项目 `main` 建候选分支；先做安全和数据保护，再做协议兼容，最后考虑性能和新产品能力。
2. 每组保留来源提交和适配说明。只有提交边界及前置依赖完整时才 cherry-pick；文本适用检查通过不代表编译或行为通过。
3. 沿用仓库的 TypeScript、Prettier、Knip、Vitest、前端构建、Rust fmt/Clippy/测试检查。后端测试必须使用隔离配置目录；优先落实 Hermes 测试目录修复。
4. SQL/备份、Profile 数据迁移、供应商切换、项目部署和安装检测是本项目额外回归重点；Unix 权限/shell 与 macOS 行为需在对应平台验证，不能由 Windows 测试代替。
5. 实施后等待用户验收；本次“看看上游”不代表授权提交、合入主线或推送新的候选改动。
