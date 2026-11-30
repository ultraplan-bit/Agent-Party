# Agent Party

[English](../../README.md) | [简体中文](README_ZH.md) | [繁體中文](README_ZH-TW.md) | [日本語](README_JA.md) | [한국어](README_KO.md) | [Türkçe](README_TR.md) | [Русский](README_RU.md) | Deutsch | [Änderungsverlauf](../../CHANGELOG.md)

Agent Party ist eine Desktop-Anwendung zur Verwaltung von KI-Agenten, API-Anbietern, MCP-Servern, Skills, Prompts, Projekten, Sitzungen und Nutzung. Unterstützte Agenten können direkt oder über lokales Routing verbunden werden.

## Aus dem Quellcode bauen

Installiere Node.js, pnpm, Rust und die Systemabhängigkeiten gemäß [CONTRIBUTING.md](../../CONTRIBUTING.md). Führe anschließend Folgendes aus:

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` öffnet die Anwendung; `pnpm build` erstellt lokale Installationspakete. Automatische Updates bleiben deaktiviert, bis dieses Projekt einen eigenen signierten Veröffentlichungskanal eingerichtet hat. Für Agent Party wurden noch keine Pakete veröffentlicht. Homebrew, AUR und Upstream-Installer sind keine Bezugsquellen dieses Projekts.

## Daten und Konfiguration

Das Standardverzeichnis `~/.agent-party` enthält `agent-party.db`, `settings.json`, Protokolle und verwaltete Ressourcen. Installierte und portable Builds verwenden dieses Standardverzeichnis. Der Datenpfad kann in den Einstellungen geändert werden; die Geräteeinstellungen bleiben im Home-Verzeichnis. Das URL-Schema lautet `agentparty://`. Bestehende Verzeichnisse anderer Anwendungen werden weder automatisch migriert noch überschrieben.

## Dokumentation

[Dokumentationsübersicht](../README.md) · [Handbuch](../user-manual/en/README.md) · [Mitwirken](../../CONTRIBUTING.md) · [Sicherheit](../../SECURITY.md) · [Änderungsverlauf](../../CHANGELOG.md)

## Projekt und Herkunft

Agent Party wird unabhängig von [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch) gepflegt. Es basiert auf [dem Upstream-Projekt](https://github.com/farion1231/cc-switch), mit eigener Entwicklung bei Konfigurationsverwaltung, Profiles, Ressourcenverteilung und Datenverarbeitung. Es ist keine offizielle Upstream-Distribution. Die ursprüngliche MIT-Lizenz und der Urheberrechtshinweis für Jason Young bleiben in [LICENSE](../../LICENSE) erhalten. Herkunftsangaben stehen in [UPSTREAM.md](../../UPSTREAM.md). Die Repository-URL wird später separat umbenannt.
