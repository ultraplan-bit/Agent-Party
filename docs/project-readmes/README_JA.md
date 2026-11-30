# Agent Party

[English](../../README.md) | [简体中文](README_ZH.md) | [繁體中文](README_ZH-TW.md) | 日本語 | [한국어](README_KO.md) | [Türkçe](README_TR.md) | [Русский](README_RU.md) | [Deutsch](README_DE.md) | [変更履歴](../../CHANGELOG.md)

Agent Party は、AI エージェント、API プロバイダー、MCP、スキル、プロンプト、プロジェクト、セッション、使用量を管理するデスクトップアプリです。対応エージェントで直接接続とローカルルーティングを利用できます。

## ソースからビルド

[CONTRIBUTING.md](../../CONTRIBUTING.md) に記載の Node.js、pnpm、Rust、OS の依存関係を準備し、次を実行します。

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` でアプリが開き、`pnpm build` でローカルのインストーラーを作成できます。独自の署名付き配布経路を設定するまで自動更新は無効です。Agent Party のパッケージはまだ公開されていません。Homebrew、AUR、上流のインストーラーは本プロジェクトの配布経路ではありません。

## データと設定

既定のデータディレクトリは `~/.agent-party` です。`agent-party.db`、`settings.json`、ログ、管理リソースを保存します。インストール版とポータブル版はどちらもこの既定ディレクトリを使用します。設定でデータの保存先を変更できますが、端末設定はホームディレクトリに残ります。URL スキームは `agentparty://` です。他のアプリの既存ディレクトリは自動移行・上書きしません。

## ドキュメント

[ドキュメント一覧](../README.md) · [ユーザーマニュアル](../user-manual/ja/README.md) · [開発への参加](../../CONTRIBUTING.md) · [セキュリティ](../../SECURITY.md) · [変更履歴](../../CHANGELOG.md)

## プロジェクトと帰属

Agent Party は [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch) が独立して保守しています。[上流プロジェクト](https://github.com/farion1231/cc-switch) を基に、設定管理、Profile、リソース配布、データ処理を独自に開発しています。上流の公式配布版ではありません。[LICENSE](../../LICENSE) に元の MIT ライセンスと Jason Young の著作権表示を保持しています。出典は [UPSTREAM.md](../../UPSTREAM.md) を参照してください。リポジトリ URL の変更は後で別途行います。
