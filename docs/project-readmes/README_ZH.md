# Agent Party

[English](../../README.md) | 简体中文 | [繁體中文](README_ZH-TW.md) | [日本語](README_JA.md) | [한국어](README_KO.md) | [Türkçe](README_TR.md) | [Русский](README_RU.md) | [Deutsch](README_DE.md) | [更新日志](../../CHANGELOG.md)

Agent Party 是管理 AI Agent、API 供应商、MCP、Skills、提示词、项目、会话和用量的桌面应用，支持相关 Agent 的直连与本地路由。

## 从源码构建

按 [CONTRIBUTING.md](../../CONTRIBUTING.md) 安装项目要求的 Node.js、pnpm、Rust 和系统依赖，然后执行：

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` 会打开桌面应用，`pnpm build` 可构建本地安装包。自动更新在本项目配置自己的签名发布渠道前保持关闭。目前尚未发布 Agent Party 安装包，Homebrew、AUR 和上游安装包均不是本项目的安装渠道。

## 数据与配置

默认数据目录为 `~/.agent-party`，包含 `agent-party.db`、`settings.json`、日志和托管资源；安装版与便携版都默认使用此目录，可在设置中覆盖数据位置；本机设置仍保存在用户主目录。深链接协议为 `agentparty://`。不会自动迁移或覆盖其他应用的既有目录。

路由与聚合使用 CPA 内核，在「设置 → 本地路由」安装固定版本后使用。当前内核安装支持 Windows x64；API Key、协议及尚未支持的托管账号范围见 [CPA 接入说明](../integrations/cpa-kernel-integration-zh.md)。

## 文档

[文档导航](../README.md) · [用户手册](../user-manual/zh/README.md) · [贡献指南](../../CONTRIBUTING.md) · [安全策略](../../SECURITY.md) · [历史变更](../../CHANGELOG.md)

## 项目与来源

Agent Party 由 [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch) 独立维护，最初基于[上游项目](https://github.com/farion1231/cc-switch)，并独立开发配置管理、Profile、资源部署与数据处理行为；不是上游官方发行版。[LICENSE](../../LICENSE) 保留原始 MIT 许可证及 Jason Young 的版权声明。来源与审阅记录见 [UPSTREAM.md](../../UPSTREAM.md)。仓库网址暂时保留原有名称，后续单独改名。
