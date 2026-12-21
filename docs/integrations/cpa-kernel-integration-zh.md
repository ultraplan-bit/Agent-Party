# CPA 路由、授权与插件内核

当前开发版本已将桌面的本地代理路由、统一 OAuth 授权中心、代理化订阅额度查询与插件体系完整接入内置常驻 **CLIProxyAPI（CPA）v8.1.29**（默认监听 `127.0.0.1:8317`）。

原 Rust Axum 代理、Stack 聚合模式，以及旧版独立授权中心和全部 6+1 套托管 OAuth 管理器（Copilot / Codex OAuth / xAI OAuth / Antigravity / Claude Official / WorkBuddy / Kimi / DeepSeek Harness 账号切号模块）均已彻底删除，不再保留静默回退或旧数据兼容路径。

## 架构概览

1. **内置常驻 CPA 核心（随包 v8.1.29 + 本地在线更新）**
   - 官方发布包经 SHA-256 校验后随应用打包于 `src-tauri/resources/cpa-core/`，首次启动自动解压可执行文件与原始 `LICENSE` 至应用数据目录下的 `cpa/core/`，无需手动下载。
   - 支持 **Windows x64 / arm64**、**macOS arm64 / x64** 与 **Linux x64 / arm64**（Linux 使用标准插件版构建，保留动态插件支持）。
   - 支持本地 CPA 内核独立在线更新与版本切换（参考 `EasyCLIProxyAPI`）：通过 GitHub Atom / Releases API 检查并列出官方 CLIProxyAPI v8 版本（支持 `GitHub`、`gh-proxy.com`、`ghfast.top` 下载源并遵循全局代理），下载阶段保持常驻服务在线且支持取消，强制校验官方 `checksums.txt` SHA-256，仅在解压校验完成后原子切换并重启验证；若新版本启动验证失败则自动回滚至上一版本，且已更新的新版在下次启动时不会被旧随包版本降级覆盖。
   - 常驻进程由 Rust 后端 `cpa::resident` 托管启动、健康检查、配置热更新、日志读取与退出清理。
2. **直连 CPA 路由与供应商池同步**
   - 统一供应商库中的 API Key 供应商通过 `sync_cpa_provider_pool` 同步到 CPA 上游池；各 Agent 切入 CPA 路由模式时直接指向常驻 CPA 端点，不再经本地 Axum 转发。
   - 支持对外 API Key 管理（`list/create/delete/toggle_cpa_external_key`）、自定义监听地址与端口、上游路由策略（round-robin / fill-first / session affinity / retry / cooldown）和出站代理配置。
   - 使用“全部回到直连”或退出应用时恢复客户端原生配置，保留不属于 Agent Party 管理的内容。
3. **统一 CPA OAuth 授权中心与代理化额度查询**
   - 所有 OAuth / 订阅账号统一在 **CPA 授权中心** 管理，经 `cpa_management_request` 对接 CPA v8 Management API（`/v8/management/...`），涵盖浏览器 OAuth、设备码、Sign-in-with-ChatGPT、Vertex 服务账号 JSON 导入（`cpa_oauth_import_vertex`）以及凭据健康/禁用/删除操作。
   - 订阅额度与余额查询由 CPA 代理路径或本地只读探测完成，不再维护旧版多套独立 OAuth token 存储。
4. **CPA 内核插件体系**
   - 前端插件管理页通过 CPA Management API 浏览商店、启用/禁用/更新内核插件，并支持通过 `cpa_install_local_plugin` 安装本地插件包。

## 用量与失败恢复

CPA 的用量队列按读取即消费处理。Agent Party 只保留白名单计费字段，通过模型与公开凭据归属将输入、输出及缓存 token、时间和费用写入本地用量数据库。原始 API Key、完整上游地址、请求/响应正文和认证头不入库、不透传前端。

每批已消费记录在数据库提交前先写入应用数据目录的 `cpa/pending-usage/<uuid>.json`。数据库失败时保留文件并在后续启动或排空时幂等重试，成功后删除。未知版本、错误结构、链接或超限文件会明确报错并保留，不自动迁移、重置或删除。

## 本地准备与验证

打包前准备内置 CPA 核心归档：

```bash
pnpm cpa:prepare
```

运行 CPA 后端原生测试（使用内置/临时核心与本地模拟上游，不发送付费请求）：

```bash
cargo test --manifest-path src-tauri/Cargo.toml --lib cpa::
```

本项目只维护当前应用数据格式和生成的 CPA v8 配置，不迁移旧 YAML、旧目录、旧应用数据或 `/v0/management`。

## 参考与许可

- 上游核心项目：<https://github.com/router-for-me/CLIProxyAPI>（v8.1.29，MIT License）。
- 参考架构：<https://github.com/router-for-me/EasyCLIProxyAPI>（MIT License）。
- CPA 原始 `LICENSE` 与可执行文件一并校验并随分发保留；Agent Party 为独立开源项目，不声称拥有上游版权，也不表示获得上游背书。
