# Agent Party

[English](../../README.md) | [简体中文](README_ZH.md) | 繁體中文 | [日本語](README_JA.md) | [한국어](README_KO.md) | [Türkçe](README_TR.md) | [Русский](README_RU.md) | [Deutsch](README_DE.md) | [更新日誌](../../CHANGELOG.md)

Agent Party 是管理 AI Agent、API 供應商、MCP、Skills、提示詞、專案、工作階段和用量的桌面應用程式，支援相關 Agent 的直接連線與本機路由。

## 從原始碼建置

依 [CONTRIBUTING.md](../../CONTRIBUTING.md) 安裝指定的 Node.js、pnpm、Rust 與系統相依套件，然後執行：

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` 會開啟桌面應用程式，`pnpm build` 可建立本機安裝套件。本專案設定自己的簽章發佈管道前，自動更新保持關閉。目前尚未發佈 Agent Party 安裝套件；Homebrew、AUR 與上游安裝套件不是本專案的安裝管道。

## 資料與設定

預設資料目錄為 `~/.agent-party`，包含 `agent-party.db`、`settings.json`、日誌與託管資源。安裝版與可攜版皆預設使用此目錄，可在設定中變更資料位置；本機設定仍保存在使用者家目錄。深層連結協定為 `agentparty://`。不會自動遷移或覆寫其他應用程式的既有目錄。

## 文件

[文件導覽](../README.md) · [使用手冊](../user-manual/zh/README.md) · [貢獻指南](../../CONTRIBUTING.md) · [安全政策](../../SECURITY.md) · [歷史變更](../../CHANGELOG.md)

## 專案與來源

Agent Party 由 [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch) 獨立維護，最初基於[上游專案](https://github.com/farion1231/cc-switch)，並獨立開發設定管理、Profile、資源部署與資料處理；不是上游官方發行版。[LICENSE](../../LICENSE) 保留原始 MIT 授權及 Jason Young 的著作權聲明。來源記錄見 [UPSTREAM.md](../../UPSTREAM.md)。儲存庫網址暫時保留原有名稱，之後另行更名。
