# 文档导航 / Documentation

按阅读目的查找文档。开发环境、架构和验证命令集中在根目录的 [贡献指南](../CONTRIBUTING.md)；上游审阅范围与取舍见 [UPSTREAM.md](../UPSTREAM.md)。

Start with the user manual for everyday use, the guides for specific workflows, and the integration notes for implementation boundaries. Development setup, architecture, and validation commands live in [CONTRIBUTING.md](../CONTRIBUTING.md).

## README 文件归类 / README placement

- 根目录的 `README.md` 是 GitHub 自动展示的项目入口。其他语言版本集中放在 [`project-readmes/`](project-readmes/)，由根 README 提供语言切换入口；语言链接和章节结构由 `tests/config/readmeParity.test.ts` 校验。
- `docs/user-manual/README.md` 是用户手册的语言选择入口；`docs/user-manual/{zh,en,ja}/README.md` 是各语言手册目录。
- `flatpak/README.md`、`src/whats-new/README.md` 和插件 fixture 的 README 只说明相邻目录，留在对应代码或构建目录旁。

- The root `README.md` is the project entry point displayed by GitHub. Translations live in [`project-readmes/`](project-readmes/) and are linked from the root README; `tests/config/readmeParity.test.ts` checks the language links and heading structure.
- `docs/user-manual/README.md` selects the manual language; `docs/user-manual/{zh,en,ja}/README.md` indexes each localized manual.
- `flatpak/README.md`, `src/whats-new/README.md`, and the plugin fixture README describe their adjacent code or packaging directory and stay there.

| 目录 / Directory | 内容 / Contents |
| --- | --- |
| [project-readmes/](project-readmes/) | GitHub 项目入口的多语言版本 / Translated project entry points |
| [user-manual/](user-manual/README.md) | 用户手册：[中文](user-manual/zh/README.md)、[English](user-manual/en/README.md)、[日本語](user-manual/ja/README.md) |
| [guides/](guides/) | 按任务组织的操作指南 / Task-oriented guides |
| [integrations/](integrations/) | Agent、协议、内核的接入边界与验收记录 / Agent, protocol, and kernel integration notes |
| [design/](design/) | 设计参考与界面约定 / Design references and UI guidelines |
| [tools/](tools/) | 可本地打开的独立辅助页面 / Standalone local tools |
| [archive/](archive/) | 早期需求、开发批次与一次性分析，保留背景，不作为当前实现要求 / Historical proposals, development records, and one-time analyses |
| [release-notes/](release-notes/) | 历史发布说明，按原版本保留 / Historical release notes, preserved by version |
| [images/](images/) | 手册与指南的配图 / Manual and guide images |

## 常用指南 / Common workflows

- [Agent 配置方案与生效位置](guides/project-agent-profiles-zh.md)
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
- Pi：[原生契约](integrations/pi-native-contract-zh.md)、[模型能力与思考档位](integrations/pi-thinking-level-map-requirements-zh.md)

## 设计、工具与归档 / Design, tools, and archive

- [设计系统参考页](design/design-system.html)：下载仓库后可直接在浏览器打开。
- [Pi 前端 UI/UX 规范](design/pi-frontend-uiux-guidelines-zh.md)
- [深链接生成器](tools/deeplink-generator.html)：独立 HTML 页面，可在本地浏览器打开。
- [早期会话管理 PRD](archive/session-manager.md)
- [DeepSeek Harness 与上游 PR #8771 的历史合并分析](archive/deepseek-harness-pr8771-compatibility.md)
- [2026-11-30 可维护性重构批次记录](archive/maintainability-refactor.md)：保留已合并批次的验证与剩余审阅范围。
- [Pi 显式供应商同步的早期需求](archive/pi-live-provider-sync-requirements-zh.md)：当前契约已覆盖此功能，原需求仅供追溯。

新增说明放入对应目录并更新此导航。根目录保留项目入口、贡献说明、治理与许可文件、变更日志和上游记录；组件、测试 fixture 和打包目录的 README 留在对应代码旁。移动文档时同步修复相对链接与源码中的路径引用，不改写历史发布说明。

Add documentation to the matching directory and update this index. Keep project entry points and governance files at the root, and keep component, fixture, and packaging READMEs beside the files they explain. Update relative links and source references when moving documents; retain historical release notes.

临时构建/测试日志放在 `release/logs/`；本地任务清单与草稿放在 `docs/local/`。两者均由 Git 忽略，不作为公共文档入口。需要长期保留的批次记录和已被当前契约替代的需求移入 `docs/archive/`，说明历史状态并链接到现行文档。

Keep temporary build/test logs in `release/logs/` and local task notes or drafts in `docs/local/`; both are ignored by Git. Archive development records and superseded proposals in `docs/archive/`, label their historical status, and link to the current documentation.
