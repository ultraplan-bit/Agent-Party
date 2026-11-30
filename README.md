# Agent Party

English | [简体中文](docs/project-readmes/README_ZH.md) | [繁體中文](docs/project-readmes/README_ZH-TW.md) | [日本語](docs/project-readmes/README_JA.md) | [한국어](docs/project-readmes/README_KO.md) | [Türkçe](docs/project-readmes/README_TR.md) | [Русский](docs/project-readmes/README_RU.md) | [Deutsch](docs/project-readmes/README_DE.md) | [Changelog](CHANGELOG.md)

Agent Party is a desktop app for managing AI agents, API providers, MCP servers, skills, prompts, projects, sessions, and usage. It supports direct connections and local routing for supported agents.

## Build from source

Install the versions of Node.js, pnpm, Rust, and platform dependencies described in [CONTRIBUTING.md](CONTRIBUTING.md), then run:

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev` opens the desktop app. Use `pnpm build` to build local installers. Automatic updates are disabled until this project configures its own signed release channel. No Agent Party package has been published yet; Homebrew, AUR, and upstream installers are not installation channels for this project.

## Data and configuration

The default data directory is `~/.agent-party`, containing `agent-party.db`, `settings.json`, logs, and managed resources. Installed and portable builds both use this default directory. The data location can be changed in settings; device settings remain in the home directory. The URL scheme is `agentparty://`. Existing directories from other applications are not migrated or overwritten.

Routing and aggregation use the pinned CPA core, installed explicitly from the routing settings page. Core installation currently supports Windows x64. See the [integration notes](docs/integrations/cpa-kernel-integration-zh.md) for supported API-key protocols and remaining managed-account limitations.

## Documentation

[Documentation index](docs/README.md) · [User manual](docs/user-manual/en/README.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Change history](CHANGELOG.md)

## Project and attribution

Agent Party is independently maintained by [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch). It was derived from [the upstream project](https://github.com/farion1231/cc-switch), with independent development of configuration management, profiles, resource deployment, and data handling. It is not an official upstream distribution. The original MIT license and copyright notice for Jason Young are preserved in [LICENSE](LICENSE). Historical source and review records are in [UPSTREAM.md](UPSTREAM.md). The repository URL retains its previous name until it is renamed separately.
