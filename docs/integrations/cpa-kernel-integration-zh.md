# CPA 路由与聚合内核

当前开发版本已将桌面的路由、聚合请求入口接到 CLIProxyAPI（CPA）8.1.3。CPA 执行上游请求、协议转换和故障重试；Agent Party 管理供应商、配置方案、项目资源、客户端配置、用量及界面。原 Rust 请求转发与协议转换内核已删除，不会在 CPA 失败时静默回退。

这次接入已超出独立 POC，但仍未完成全部旧功能覆盖和真实 Agent 验收。支持范围与限制如下。

## 安装与使用

1. 打开 **设置 → 本地代理 → CPA 内核**（或在 Agent 页切换本地代理模式时通过就地引导入口），点击“安装内核”。当前安装入口支持 6 个固定平台目标：**Windows x64 / arm64**、**macOS arm64 / x64** 与 **Linux x64 / arm64**，并支持卸载与重装。
2. 应用从官方固定版本地址下载对应 `.zip` 或 `.tar.gz` 资产，校验压缩包、可执行文件、清单与许可证后，显示已安装版本及路径。下载使用应用的网络代理设置；设置页安装不自动开启代理。
3. 在 Agent 的供应商页保存受支持的 API Key 或托管 OAuth 连接，在配置方案中设置模型，再开启本地代理或聚合模式。仅保存连接也可先开启本地代理；模型随客户端请求明确选择。未安装内核、凭据不完整或连接能力尚未支持时，会明确报错。
4. 路由队列、策略（顺位 / 轮询）、重试冷却与凭据健康状态仍在对应 Agent 的代理设置与队列面板维护。超时、重试、监听地址、客户端地址、请求用量开关与 Universal Local API Gateway（`/gateway/v1/...`）位于本地代理设置；原 Rust 专属的整流与熔断阈值界面已撤下。
5. 使用“全部回到直连”恢复客户端连接。退出应用沿用原客户端配置恢复流程，恢复时保留不属于 Agent Party 管理的内容。

安装目录为当前应用数据目录下的 `cpa/bin/8.1.3/`，默认是 `~/.agent-party/cpa/bin/8.1.3/`，包含可执行文件（Windows 为 `cli-proxy-api.exe`，macOS/Linux 为 `cli-proxy-api`）、`.cpa-manifest.json` 和原始 `LICENSE`。没有后台自动下载或自动升级；校验失败、目录链接或既有异内容会报错并保留现有文件，不自动删除修复。

## 支持范围

| Agent | 当前代码接入 | 验证边界 |
| --- | --- | --- |
| Claude Code | API Key/Token 与 Claude Official 托管 OAuth（含刷新回写）供应商、路由、故障队列、聚合模型、原生模型目录和 Profile 有效配置 | 已有真实 CPA 配合本地模拟上游的定向检查；真实 Claude CLI 和真实模型服务仍待验收 |
| Codex | 当前 TOML 连接、API Key / 环境凭据与 Codex 托管 OAuth（含刷新回写）、路由、故障队列、聚合模型与原生目录 | 已有真实 CPA 配合本地模拟上游的定向检查；真实 Codex CLI 和真实模型服务仍待验收 |
| Gemini CLI | Gemini API Key、原生 Gemini 请求、路由与故障队列 | 真实 CPA 原生协议及用量检查通过；真实 Gemini CLI 尚待验收 |
| Grok Build | 当前模型表中的 API Key/环境凭据、路由与故障队列 | 真实 CPA 原生协议及用量检查通过；真实 Grok CLI 尚待验收 |
| Claude Desktop | 映射供应商的 API Key 连接、独立网关令牌、路由与聚合目录 | 真实 CPA 原生协议及用量检查通过；真实 Desktop 客户端尚待验收 |
| Universal Gateway | 经 API Key 保护的本地 `/gateway/v1/...` 聚合入口，复用现有 API Key 与托管 OAuth 供应商并按来源应用归属用量 | 已有后端与组件测试覆盖；真实外部客户端端到端仍待验收 |

上游协议按供应商声明映射到 CPA 的 Anthropic Messages、OpenAI Responses、OpenAI Chat Completions 或 Gemini 分组；实际组合还需满足相应 Agent 的连接和认证字段约束。不能据此推断任意 Agent、任意协议或账号方式都已支持。

Anthropic 官方 HTTPS 地址使用 API Key，自定义 Anthropic 地址使用 Bearer Token；不符合 CPA 认证语义的组合会报错。普通自定义请求头、User-Agent 与供应商级 `proxyUrl` 可映射，涉及认证、连接控制或 CPA 动态头值语义的内容需要通过专门校验。完整操作 URL 只接受显式完整 URL 模式和相符的协议后缀。

目前明确不支持：云认证（AWS / Google）、凭据 helper（`apiKeyHelper`），以及尚不能准确投影的供应商自定义请求体、特殊推理或缓存覆写。遇到这些配置会阻止接管，不会忽略它们后继续请求。

## 路由、聚合与配置切换

- 每个 Agent 使用独立 CPA 实例，同名模型和供应商 ID 不跨 Agent 混用。
- 路由模式可按故障队列优先级尝试可用供应商；模型映射和重试由生成的 CPA 配置表达。
- 聚合模型保留明确的供应商归属。选中某家就只发送给该家；失效或已移除的聚合 ID 报错，不落到默认供应商。普通模型由默认供应商处理。
- 变更连接或聚合配置时，先校验并启动新内核，再写原生客户端配置；写入成功后发布新配置。已有响应持有原内核直到结束，避免切换中途改变其供应商归属。
- 重启接管读取已应用 Profile 的有效模型配置。项目 MCP、Skills 和指令仍由原项目部署服务管理，不经过 CPA。
- CPA 子进程只监听本机回环地址。应用对外网关继续使用已配置的监听地址，并保留浏览器请求防护、允许端点检查、防自身回环和隐私过滤。
- 当前转发 HTTP 与 SSE。WebSocket Upgrade 返回 **426**，用于让支持该行为的 Codex 客户端回落 HTTP；真实客户端回落仍需验收。
- 成功计数在完整响应结束后结算；超时、取消或流中断不会仅因收到 HTTP 200 响应头就记作成功。

## 用量与失败恢复

CPA 的用量队列按读取即消费处理。Agent Party 只保留白名单计费字段，通过模型、上游地址的不可逆摘要和公开凭据指纹关联供应商，将输入、输出及缓存 token、时间和费用写入原有用量数据库。原始 API Key、完整上游地址、队列中的 `source`、请求/响应正文和认证头不入库、不透传前端。

每批已消费记录在数据库提交前先写入应用数据目录的 `cpa/pending-usage/<uuid>.json`。文件保存当前格式的脱敏记录与无凭据归属快照；数据库失败时保留，后续启动内核时重试。入库具有幂等性，成功后才删除文件。未知版本、错误结构、链接或超限文件会报错并保留，不自动迁移、重置或删除。

停止时会尝试排空队列并等待旧内核的归档任务。磁盘不可写会明确报告未保存记录。CPA 完成队列消费到本地文件写入之间仍存在进程崩溃窗口；这里不承诺崩溃时零丢失。

## 验证与已知缺口

2026-11-29 验证：38 项 CPA 定向检查全部通过，包含真实 CPA 内核的 Claude/Codex 原生和跨协议请求、SSE、工具参数、五个 Agent 的 API Key 协议、模型/凭据归属、桌面路由/聚合/故障切换、原生文件恢复、用量归档、失败重放和 Windows 目录权限。

全量后端单元回归首跑 3395 通过、4 失败、15 忽略。4 项失败是 Windows 沙箱符号链接权限和 PATH 环境造成，使用同一测试二进制在正常权限下逐项复跑全部通过；不将首跑记录改写为全绿。集成套件在正常权限下完整复跑 209 项全部通过。Clippy `--all-targets --features test-hooks -- -D warnings` 通过。上述验证的原始日志仅为本地临时产物，保留时统一归档到 `release/logs/`，不随仓库分发。

前端类型检查、13 项相关组件检查、51 项语言检查、Knip 和生产构建已通过。尚未完成真实 Agent CLI、真实模型 API、发布安装包及非 Windows 平台的实机端到端验收；云认证（AWS/Google）、`apiKeyHelper` 与供应商自定义请求体/特殊推理/缓存覆写仍按不支持明确阻止接管。

Windows 桌面调试版通过了默认 feature 的 `cargo build --offline --bin agent-party`。该产物未启用 Tauri 的 `custom-protocol`，仍使用开发页地址，不能直接复制到虚拟机作为独立测试包。虚拟机验收使用 `tauri build` 生成的 Release MSI 或便携 ZIP，前端资源随正式构建嵌入。生成本地测试包不代表发布 GitHub Release、提交或推送代码。

开发者可在仓库根目录用 PowerShell 重复本地原生验证：

```powershell
$preparedCore = & ./scripts/prepare-cpa-core.ps1
$env:AGENT_PARTY_CPA_BIN = $preparedCore.Executable
$env:CARGO_BUILD_JOBS = '1'
cargo test --offline --manifest-path src-tauri/Cargo.toml --features test-hooks --lib cpa:: -- --include-ignored --test-threads=1 --nocapture
```

准备脚本将已校验的测试内核放在系统临时目录，不安装到用户数据目录。原生测试使用真实 CPA、本地模拟上游、虚拟密钥和隔离配置，不发送付费请求；它们默认忽略，普通测试不会自动下载或启动 CPA。该脚本入口与桌面内的安装按钮用途不同。

本项目只维护当前应用数据格式和生成的 CPA v8 配置，不迁移旧 YAML、旧目录、旧应用数据或 `/v0/management`。

## 参考与许可

首轮参考固定为：

- EasyCLIProxyAPI：`29567ead8164a00724dfdc2087f02a23895636ee`（2026-11-25），其 `core-version.txt` 为 8.1.3。
- CLIProxyAPI：`v8.1.3`，提交 `8cd6817b831f34caa593c76242d2c1f0674bf794`；配置和管理接口依据该版本源码核对。
- 参考 EasyCLIProxyAPI 的 `core_runtime.rs`、`management_api.rs`、`usage.rs` 和 `core_recovery.rs`，采用托管子进程、独立配置、鉴权管理 API 和应用侧用量归档思路。
- 源码来源：<https://github.com/router-for-me/EasyCLIProxyAPI>、<https://github.com/router-for-me/CLIProxyAPI>。

固定 Windows x64 资产摘要：

```text
CLIProxyAPI_8.1.3_windows_amd64.zip
SHA256 764a79b0734338be5c191ff72b72a1441f38cdfcbc40b5d40e4de13d648ca23c

cli-proxy-api.exe
SHA256 9c7f1f125715ae2cbd00d9e1c1b98a80f95493bd2085f75302492903b9b777a4

LICENSE
SHA256 93df585e5fa07ead6d47a3ab2dbdf0255782a39fe830022c0274a70394223cc8
```

ZIP 摘要来自官方 Release 资产；文件摘要在通过 ZIP 校验后取得。两个参考项目的许可证实查均为 MIT。CPA 原始 LICENSE 与可执行文件一起保留；未来打包分发仍需保留原文与版权信息。本次不更改本项目许可证，不创建 Release 或发布安装包，也不表示获得参考项目背书。
