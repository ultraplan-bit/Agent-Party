# 文档导航 / Documentation

按阅读目的查找文档。开发环境、架构和验证命令集中在根目录的 [贡献指南](../CONTRIBUTING.md)；上游审阅范围与取舍见 [UPSTREAM.md](../UPSTREAM.md)。

Start with the user manual for everyday use, the guides for specific workflows, and the integration notes for implementation boundaries. Development setup, architecture, and validation commands live in [CONTRIBUTING.md](../CONTRIBUTING.md).

| 目录 / Directory | 内容 / Contents |
| --- | --- |
| [user-manual/](user-manual/README.md) | 用户手册：[中文](user-manual/zh/README.md)、[English](user-manual/en/README.md)、[日本語](user-manual/ja/README.md) |
| [guides/](guides/) | 按任务组织的操作指南 / Task-oriented guides |
| [integrations/](integrations/) | Agent、协议、内核的接入边界与验收记录 / Agent, protocol, and kernel integration notes |
| [design/](design/) | 设计参考与界面约定 / Design references and UI guidelines |
| [tools/](tools/) | 可本地打开的独立辅助页面 / Standalone local tools |
| [archive/](archive/) | 早期需求与一次性分析，保留背景，不作为当前实现要求 / Historical proposals and one-time analyses |
| [release-notes/](release-notes/) | 历史发布说明，按原版本保留 / Historical release notes, preserved by version |
| [images/](images/) | 手册与指南的配图 / Manual and guide images |

## 常用指南 / Common workflows

- [Agent 配置方案与生效位置](guides/project-agent-profiles-zh.md)
- [全项目可维护性重构范围与进度](guides/maintainability-refactor.md)
- [聚合模式](guides/aggregation-mode-guide-zh.md)
- [Claude Code 使用 Codex](guides/claude-codex-routing-guide-zh.md)
- [Codex 使用 Claude](guides/codex-claude-routing-guide-zh.md)
- [Claude 官方账号](guides/claude-official-accounts-guide-zh.md)
- [网站深链接接入](guides/deeplink-site-integration-guide-zh.md)

## 接入说明 / Integration notes

- [CPA 内核](integrations/cpa-kernel-integration-zh.md)
- [Antigravity CLI](integrations/agy-integration-zh.md)
- [GitHub Copilot CLI](integrations/copilot-cli-integration-zh.md)
- [DeepSeek Harness](integrations/deepseek-harness-integration-zh.md)
- [Kimi Code](integrations/kimi-code-integration-zh.md)
- Pi：[原生契约](integrations/pi-native-contract-zh.md)、[显式供应商同步](integrations/pi-live-provider-sync-requirements-zh.md)、[模型能力与思考档位](integrations/pi-thinking-level-map-requirements-zh.md)

## 设计、工具与归档 / Design, tools, and archive

- [设计系统参考页](design/design-system.html)：下载仓库后可直接在浏览器打开。
- [Pi 前端 UI/UX 规范](design/pi-frontend-uiux-guidelines-zh.md)
- [深链接生成器](tools/deeplink-generator.html)：独立 HTML 页面，可在本地浏览器打开。
- [早期会话管理 PRD](archive/session-manager.md)
- [DeepSeek Harness 与上游 PR #8771 的历史合并分析](archive/deepseek-harness-pr8771-compatibility.md)

新增说明放入对应目录并更新此导航。根目录保留项目入口、贡献说明、治理与许可文件、变更日志和上游记录；组件、测试 fixture 和打包目录的 README 留在对应代码旁。移动文档时同步修复相对链接与源码中的路径引用，不改写历史发布说明。

Add documentation to the matching directory and update this index. Keep project entry points and governance files at the root, and keep component, fixture, and packaging READMEs beside the files they explain. Update relative links and source references when moving documents; retain historical release notes.
