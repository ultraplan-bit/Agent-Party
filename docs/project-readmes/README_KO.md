# Agent Party

[English](../../README.md) | [简体中文](README_ZH.md) | [繁體中文](README_ZH-TW.md) | [日本語](README_JA.md) | 한국어 | [Türkçe](README_TR.md) | [Русский](README_RU.md) | [Deutsch](README_DE.md) | [변경 이력](../../CHANGELOG.md)

Agent Party는 AI 에이전트, API 제공자, MCP, 스킬, 프롬프트, 프로젝트, 세션 및 사용량을 관리하는 데스크톱 앱입니다. 지원하는 에이전트에서 직접 연결과 로컬 라우팅을 사용할 수 있습니다.

## 소스에서 빌드

[CONTRIBUTING.md](../../CONTRIBUTING.md)에 명시된 Node.js, pnpm, Rust 및 시스템 의존성을 설치한 뒤 실행하세요.

```bash
corepack enable
pnpm install
pnpm dev
```

`pnpm dev`는 앱을 실행하고 `pnpm build`는 로컬 설치 파일을 만듭니다. 자체 서명 배포 채널을 구성할 때까지 자동 업데이트는 꺼져 있습니다. Agent Party 패키지는 아직 배포되지 않았으며 Homebrew, AUR 및 상위 프로젝트의 설치 파일은 이 프로젝트의 배포 경로가 아닙니다.

## 데이터와 설정

기본 데이터 폴더는 `~/.agent-party`이며 `agent-party.db`, `settings.json`, 로그 및 관리 리소스를 저장합니다. 설치 버전과 포터블 버전 모두 이 기본 폴더를 사용합니다. 설정에서 데이터 위치를 변경할 수 있으며 기기 설정은 홈 폴더에 남습니다. URL 스킴은 `agentparty://`입니다. 다른 앱의 기존 폴더는 자동 이전하거나 덮어쓰지 않습니다.

## 문서

[문서 목록](../README.md) · [사용 설명서](../user-manual/en/README.md) · [기여 안내](../../CONTRIBUTING.md) · [보안](../../SECURITY.md) · [변경 이력](../../CHANGELOG.md)

## 프로젝트와 출처

Agent Party는 [ultraplan-bit](https://github.com/ultraplan-bit/cc-switch)가 독립적으로 관리합니다. [상위 프로젝트](https://github.com/farion1231/cc-switch)에서 시작하여 설정 관리, Profile, 리소스 배포 및 데이터 처리를 독자적으로 개발하며 상위 프로젝트의 공식 배포판이 아닙니다. 원래 MIT 라이선스와 Jason Young의 저작권 표시는 [LICENSE](../../LICENSE)에 보존되어 있습니다. 출처 기록은 [UPSTREAM.md](../../UPSTREAM.md)를 참조하세요. 저장소 URL은 이후 별도로 변경합니다.
