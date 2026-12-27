# Dev Cockpit

macOS 메뉴바에 상주하는 로컬 개발 환경 대시보드입니다.

프로젝트, 리스닝 포트, 개발 프로세스, Docker 컨테이너와 Git 상태를 발견해 프로젝트별로 묶고, 하나의 팝오버에서 안전한 시작·중지·재시작, 로그, 프리셋, 헬스체크, 실행 대상, 타임라인과 설정 백업을 제공합니다.

*English version: [README.md](README.md)*

## RC 상태 (2026-08-24)

현재 릴리스 후보 소스에는 아래 기능이 구현되어 있고 자동 검증도 통과합니다. 그러나 아직 **정식 production 배포 승인 상태는 아닙니다**.

- production `.app` GUI 전체 click-through와 설치 앱 재실행 복구를 끝까지 검증하지 못했습니다.
- 실제 Mac 재부팅 후 복구는 수행하지 않았습니다.
- 검증 Mac에 유효한 Developer ID가 없어 실제 서명·공증·스테이플·Gatekeeper 허용 경로가 미검증입니다.
- Rust/Node Ed25519 검증과 중단된 설치 복구는 구현했습니다. Production 신뢰 공개키 목록은 비어 있어 운영 업데이트·배포는 fail-closed로 차단합니다.
- 프로젝트별 메모리 추세와 과부하 알림은 계속 보류합니다.

[추가 기능 및 RC 기록](ADDITIONAL_FEATURES.md)과 [서명·배포 상태](docs/SIGNING.md)를 참고하세요.

## 기능

- **프로젝트 중심 모니터링** — 포트, 프로세스 CPU/RSS, Docker, Git, health, 충돌과 귀속 신뢰도.
- **바탕화면 위젯** — 모든 앱 뒤, 바탕화면에 고정되는 창(선택):
  - **Open now:** 실행 중이거나 포트를 쓰는 모든 것, 응답 없는 것, 최근에 바꾼 문서. 문서마다 **Open**과 **Show in Finder** 버튼이 있습니다.
  - **AI limits:** AI 요금제마다 얼마나 썼고 언제 초기화되는지. 사용자가 준비한 `ai-limits` 명령에서 읽습니다.
  - **AI sessions:** 나를 기다리거나 작업 중이거나 끝난 Claude Code·Codex·Antigravity 세션.
  - **Study**와 **To-do:** 다른 도구가 쓴 목록. 체크와 링크를 씁니다.
  - **Automations:** 백그라운드 작업이 돌았고 성공했는지, 실패했거나 늦었는지. launchd와 작업마다 남기는 파일의 날짜로 판단합니다.
- **보호된 제어** — 발견되거나 명시적으로 설정한 시작 명령, 프로세스 그룹 단위 중지/재시작, 저신뢰 귀속의 승인 절차.
- **프리셋 계획·실행** — 의존 순서, 병렬 그룹, readiness, rollback, 읽기 전용 preflight/dry-run. 실제 시작 직전에도 재검사하며 차단 오류가 있으면 0개 서비스를 시작합니다.
- **보수적 세션 복구** — PID, PGID, OS 시작 시각, 명령 hash, cwd와 프로젝트를 모두 검증한 뒤 재연결합니다. 불확실 항목은 읽기 전용이며 자동 재시작하지 않습니다.
- **대표 앱 실행** — 검증된 정상 loopback 웹 대상, Android Studio, Xcode(`.xcworkspace` 우선). 모호하면 사용자가 선택합니다.
- **타임라인·진단** — 상한이 있는 프로젝트 이벤트·로그, 필터, 로컬 비밀 마스킹, Markdown/JSON 미리보기 후 복사.
- **설정·프리셋 백업/가져오기** — 버전 JSON, import dry-run, 선택 적용, schema 검사, 적용 전 config 자동 백업.
- **Docker, Git, 로그, 알림, 검색, 로그인 시 실행** — [FEATURES.ko.md](docs/FEATURES.ko.md)에 상세히 설명합니다.

## 요구사항

### 기존 npm installer

- macOS 12+
- Apple Silicon(`arm64`)
- Node.js 18+

### 소스 빌드

- macOS 12+
- Node.js 20+와 npm
- Stable Rust toolchain
- Docker 기능에만 Docker CLI/daemon 필요

## 설치와 package 구조

| 버전 대상 | 버전 | 근거 |
|---|---|---|
| 비공개 React/Tauri 앱 워크스페이스 | `1.0.1` | [루트 매니페스트](package.json). 이 워크스페이스는 npm 게시 대상이 아님 |
| 현재 체크아웃의 설치 프로그램 소스 | `1.0.2` | [설치 패키지 매니페스트](installer/package.json) |
| npm에 게시된 설치 패키지 (`latest`, 2026-11-23 확인) | `@min0504/dev-cockpit@1.0.2` | [npm 레지스트리 메타데이터](https://registry.npmjs.org/@min0504%2fdev-cockpit/latest) |

설치 프로그램을 내려받거나 실행하지 않고 현재 태그만 확인하려면:

```bash
npm view @min0504/dev-cockpit dist-tags.latest
```

버전 번호가 같아도 게시된 압축 파일과 이 체크아웃의 내용이 같다는 뜻은 아닙니다. 게시된 `1.0.2`의 메타데이터에는 파일 2개가 기록돼 있고, 로컬 설치 매니페스트는 포함할 파일 4개를 나열합니다. 아래 내용은 과거 `1.0.1`에 관한 설명이며 게시된 `1.0.2`의 설치·보안 동작을 검증한 결과가 아닙니다.

### 기존 1.0.1 installer의 보안 현실

과거 `1.0.1` 설치 프로그램은 **서명되지 않은** GitHub 산출물과 고정 SHA-256을 사용했습니다. 해시 일치나 설치 성공은 배포자 신원·코드 서명·공증의 증거가 아닙니다.

- SHA-256은 installer에 내장된 hash와 byte가 같은지 확인하는 무결성 검사입니다. **publisher identity나 macOS 코드서명 증명이 아닙니다.**
- quarantine 제거는 정상적인 첫 실행 Gatekeeper quarantine 경로를 우회할 뿐, 앱을 서명하거나 공증하지 않습니다.
- **npm에 게시된 1.0.1**은 `--dir`, `--no-open`, help만 지원합니다. 기존 앱을 삭제한 뒤 새 앱을 풀며 previous-app rollback이나 settings-backup option이 없습니다.
- 체크아웃된 `1.0.2`의 동작은 [설치 진입점](installer/install.js)과 [교체 처리 코드](installer/transaction.js)를 확인하세요. 버전 번호만으로 해당 옵션이나 보호 장치가 npm 배포본에도 있다고 단정하지 않습니다.

과거 버전을 고정한 도움말 예시입니다. 최신 태그를 뜻하지 않습니다.

```bash
npx @min0504/dev-cockpit@1.0.1 --help
```

[GitHub Releases](https://github.com/minsdevs/dev-cockpit/releases)에서 수동 설치할 수도 있지만 기존 artifact가 unsigned라는 제약은 같습니다.

## 빌드와 실행

```bash
npm install
npm run tauri dev

# production bundle 생성(자동 Developer ID 서명/공증 아님)
npm run tauri build
# src-tauri/target/release/bundle/macos/Dev Cockpit.app
```

별도로 Developer ID 서명과 Apple 공증을 구성·완료하지 않았다면 로컬 소스 빌드도 unsigned 개발자 빌드입니다.

## 사용법 요약

| 동작 | 방법 |
| --- | --- |
| 패널 토글 | 메뉴바 아이콘 |
| 검색 | `/` 또는 `⌘F` |
| 닫기/뒤로 | `Esc` |
| 서비스 강제 중지 | Stop을 `⌥`-클릭 |
| 프리셋과 dry-run | 프로젝트 메뉴 → **Presets…** → **Plan** |
| 대표 앱 열기 | 프로젝트 카드 → **App** |
| 타임라인/진단 | 프로젝트 메뉴 → **Timeline & diagnostics…** |
| 복구와 백업 | **Settings** |

전체 가이드: [docs/USAGE.ko.md](docs/USAGE.ko.md).

## 로컬 데이터

현재 앱 데이터 경로:

```text
~/Library/Application Support/com.min0504.devcockpit/
```

`config.json`, `session-ledger.json`, 상한·rotation이 있는 `timeline.ndjson`, `config.pre-import-*.json`이 생길 수 있습니다. 실시간 로그 ring buffer는 메모리 상한이 있고 구조화 타임라인은 디스크에 저장·rotation됩니다.

## 문서

| 문서 | 내용 |
| --- | --- |
| [USAGE.ko.md](docs/USAGE.ko.md) | 설치와 일상 사용 ([English](docs/USAGE.md)) |
| [FEATURES.ko.md](docs/FEATURES.ko.md) | 현재 RC 기능 동작 ([English](docs/FEATURES.md)) |
| [ARCHITECTURE.ko.md](docs/ARCHITECTURE.ko.md) | 모듈, 데이터 흐름, IPC, 안전성 ([English](docs/ARCHITECTURE.md)) |
| [SIGNING.md](docs/SIGNING.md) | 기존 unsigned 배포와 차단된 정식 release 경로 |
| [ADDITIONAL_FEATURES.md](ADDITIONAL_FEATURES.md) | RC 검증 기록과 보류 작업 |

## 개발 검증

```bash
npm test
npm run typecheck
npm run build
(cd src-tauri && cargo fmt --all -- --check)
(cd src-tauri && cargo clippy --all-targets --all-features -- -D warnings)
(cd src-tauri && cargo test --all-targets --all-features)
```

기존 테스트 명령에 ephemeral Ed25519, 변조/중단 설치, Node↔Rust 복구 및 업데이트 UI 테스트가 포함됩니다. Production GUI, 실제 reboot, 서명/공증, 운영 key provisioning, fresh-machine 검증은 별도로 필요합니다. 규약과 제한은 [SIGNING.md](docs/SIGNING.md)를 참고하세요.

## 배포 정책

- **Unsigned 개발자용 배포:** 소스 빌드와 기존 고정 1.0.1 npx installer. unsigned/quarantine 제거 동작을 이해한 사용자를 위한 경로입니다.
- **정식 macOS 배포:** Developer ID 서명, Apple 공증·스테이플 artifact와 앱이 실제 검증하는 Ed25519 서명 update manifest가 필요합니다. Apple Developer Program은 이 정식 Developer ID/공증 경로의 요구사항이며, **npm package 게시 자체의 요구사항이 아닙니다.**
- 현재 release workflow는 GitHub Release 생성 전에 위 조건을 검사합니다. credentials, entitlements와 운영 Ed25519 신뢰키·서명이 준비될 때까지 새 signed release를 fail-closed로 차단합니다.

## 라이선스

[MIT](LICENSE)
