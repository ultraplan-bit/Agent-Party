# Bundled CLIProxyAPI Core Resource Directory

This directory holds the platform-specific official `CLIProxyAPI` release archive bundled with Agent Party at build time so the resident CPA core is ready out of the box on first launch without a manual download step.

- Upstream project: https://github.com/router-for-me/CLIProxyAPI
- License: MIT License (the original `LICENSE` file from the official release archive is verified by SHA-256 and extracted alongside the `cli-proxy-api` executable into `~/.agent-party/cpa/core/`).
- Agent Party is an independent open-source project and is not affiliated with or endorsed by the upstream CLIProxyAPI authors.

## Local preparation

Run:

```bash
pnpm cpa:prepare
```

Release archives (`*.zip`, `*.tar.gz`) placed in this directory are excluded from Git tracking via `.gitignore` and populated during local packaging or CI release builds.
