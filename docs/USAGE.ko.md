# 사용 가이드

현재 Dev Cockpit 릴리스 후보를 설치하고 사용하는 방법입니다.

*English version: [USAGE.md](USAGE.md)*

## 1. 배포 경로 선택

### 기존 unsigned npm installer (1.0.1)

```bash
npx @min0504/dev-cockpit@1.0.1
```

private 루트 소스 package가 아니라 별도로 게시된 installer package를 실행합니다. macOS Apple Silicon과 Node.js 18+를 지원합니다.

1.0.1의 실제 동작:

1. GitHub Releases의 `Dev-Cockpit-1.0.1-macos-aarch64.zip`을 다운로드합니다.
2. byte를 `install.js`에 고정된 SHA-256과 비교합니다.
3. `/Applications`, 쓰기 불가 시 `~/Applications`, 또는 `--dir` 위치에 설치합니다.
4. 압축을 풀기 전에 기존 `Dev Cockpit.app`을 삭제합니다. 공개 installer에는 자동 rollback copy가 없습니다.
5. `ditto`로 풀고 `com.apple.quarantine`을 제거한 뒤, `--no-open`이 없으면 실행합니다.

```bash
npx @min0504/dev-cockpit@1.0.1 --help
npx @min0504/dev-cockpit@1.0.1 --dir "$HOME/Applications" --no-open
```

중요한 제약:

- artifact는 unsigned이며 공증되지 않았습니다. SHA-256은 installer에 고정된 값과의 무결성을 확인할 뿐 publisher identity를 증명하지 않습니다.
- quarantine 제거는 기존 개발자용 installer가 명시적으로 사용하는 Gatekeeper 우회입니다.
- npm에 게시된 1.0.1에는 `--channel`, `--no-preserve`, settings backup, previous-app rollback option이 없습니다.
- 현재 repository의 RC `installer/install.js`에는 이 option들과 `Dev Cockpit.previous.app`이 추가됐지만 새 npm version으로 재게시되지 않았습니다. channel option도 고정 v1.0.1 URL을 사용합니다. backup path는 legacy `~/.config/dev-cockpit`이고 현재 app data는 `~/Library/Application Support/com.min0504.devcockpit/`에 있어 `.app` 교체로 삭제되지 않습니다.

unsigned 개발자용 배포로만 사용하세요. [SIGNING.md](SIGNING.md)를 참고하세요.

### 소스에서 빌드

```bash
git clone https://github.com/minsdevs/dev-cockpit.git
cd dev-cockpit
npm install
npm run tauri build
```

출력:

```text
src-tauri/target/release/bundle/macos/Dev Cockpit.app
```

이 명령만으로 Developer ID 서명·공증 artifact가 생성되지는 않습니다.

## 2. 열기와 이동

실행 후 메뉴바 게이지 아이콘을 사용합니다.

| 키/동작 | 결과 |
| --- | --- |
| 메뉴바 게이지 아이콘 클릭 | 패널 표시/숨기기 |
| 메뉴바 게이지 아이콘 오른쪽 클릭 | Tray 메뉴 열기 |
| `/` 또는 `⌘F` | 검색 포커스 |
| `Esc` | 현재 sheet 닫기 → 검색 지우기 → 패널 숨기기 |
| Pin | 포커스를 잃어도 패널 유지 |
| 패널 → Pause 또는 Tray → Pause Monitoring | 주기 스캔 중지 |
| 패널 → Refresh 또는 Tray → Rescan Now | 즉시 스캔과 프로젝트 재발견 |
| Tray → Desktop Widgets | 바탕화면 위젯을 하나씩 표시/숨기기 |

패널은 **Running**, **Running outside a project**, 연결되지 않은 컨테이너, **Not running**, **Other open ports**, **No remote repository**로 묶어 표시합니다. 한 포트를 두 프로세스가 쓰면 맨 위에 알립니다.

초록 점은 프로세스나 컨테이너가 실행 중이라는 뜻입니다. 검사에서 문제가 나왔을 때만 노란색이나 빨간색으로 바뀌고 이유를 글자로 보여 줍니다. health를 실제로 검사했는지는 행을 펼치면 나옵니다.

### 바탕화면 위젯

여섯 가지가 있고 **Settings**나 **Tray → Desktop Widgets**에서 하나씩 켭니다. 모든 앱 뒤, 모든 Space의 바탕화면에 고정되며 포커스를 가져가지 않습니다. 제목을 끌면 옮길 수 있고 위치는 저장됩니다.

#### Open now

- 개수 제한 없이 모두 보여 줍니다. 실행 중인 것(문제 있는 것부터)과 그 밖에 열린 포트(프로그램별)입니다. 화면보다 길면 스크롤됩니다.
- **Settings → Other open ports**를 끄면 위젯에서도 그 칸이 사라집니다.
- 위젯이나 **Open panel**을 클릭하면 패널이 열립니다. **Open**은 브라우저에서 볼 화면이 있는 포트에만 나오고, 기본 브라우저로 엽니다.

#### AI limits

AI 요금제마다 기간별로 얼마나 썼는지, 언제 초기화되는지 보여 줍니다. 첫 사용부터 시간을 세는 요금제는 쓰기 전에 `resets 5h after first use`처럼 나옵니다. 막대는 70%부터 노란색, 90%부터 빨간색입니다. 최신이 아닌 값은 흐려지고 언제 값인지 글자로 나옵니다. 칸에 마우스를 올리면 정확한 초기화 시각이 나옵니다.

Dev Cockpit은 AI 서비스에 직접 묻지 않습니다. 사용자가 준비한 명령 `~/.local/bin/ai-limits --widget`을 2분마다 실행합니다(모니터링을 멈춘 동안은 제외). **Refresh**는 `--refresh`를 덧붙입니다. 명령은 다음을 출력합니다.

```json
{"services": [{"name": "Codex", "plan": "team", "icon": "data:image/png;base64,…",
  "updatedAt": 1798295454, "failed": false,
  "limits": [{"group": "", "minutes": 300, "usedPercent": 48, "resetsAt": 1798313454}]}]}
```

`name`, `limits`, `usedPercent`만 필수입니다. 시각은 1970년부터의 초, `minutes`는 기간의 길이, `group`은 모델별로 따로 세는 서비스의 모델 이름입니다. 마지막 조회가 실패해 옛 값을 낼 때는 `failed`를 켭니다.

#### AI sessions

이 Mac의 Claude Code, Codex, Antigravity 세션 가운데 무엇이 나를 기다리는지, 실패했는지, 얼마나 오래 작업 중인지, 끝났는지 보여 줍니다. 각 도구가 `~/.claude`, `~/.codex`, `~/.gemini`에 남기는 상태 파일만 읽고 대화 내용은 보여 주지 않습니다. Codex는 권한을 기다린다는 기록을 남기지 않아서 그런 세션은 작업 중으로 나오고, 한 시간 동안 소식이 없으면 기다리는 것으로 바뀝니다. Antigravity는 대화 하나를 여는 링크가 없어서, 앱에서 한 대화를 누르면 앱만 열리고 `agy` 명령으로 한 대화는 열 수 없습니다.

#### Study와 To-do

둘 다 스크립트나 AI 비서 같은 다른 도구가 쓴 목록을 보여 줍니다. Dev Cockpit은 그 파일을 읽기만 하고, 체크는 따로 `study-done.json`과 `todo-done.json`에 저장합니다. 목록을 언제 다시 써도 항목의 `id`가 같으면 체크가 남습니다.

`~/Library/Application Support/com.min0504.devcockpit/study.json`에는 앞으로의 공부일을 적습니다. 지난 공부일 하루를 남겨 두면 그날 못 끝낸 단계도 알려 줍니다.

```json
{"syncedAt": 1798334288, "days": [{"date": "2027-01-04", "start": "14:00", "end": "18:00",
  "title": "Networks", "notes": ["Exam at 20:00"], "links": [],
  "steps": [{"id": "2027-01-04/textbook", "label": "Textbook", "text": "p.120–142",
    "links": [{"label": "Chapter 7", "url": "https://example.com/7"}]}]}]}
```

`date`, `title`, `steps`와 단계의 `id`, `label`만 필수입니다. `syncedAt`은 1970년부터의 초이고, 오래되면 화면에 알려 줍니다.

같은 폴더의 `todo.json`에는 직접 해야 하는 일을 적습니다.

```json
[{"id": "library-books", "title": "Return the library books", "due": "2027-01-15T18:00",
  "detail": "Main building, first floor", "links": [{"label": "Map", "url": "https://example.com/map"}]}]
```

`id`와 `title`만 필수입니다. `due`는 현지 날짜이고 시각은 있을 때만 붙입니다.

링크는 웹 주소나 앱으로 가는 링크(`myapp://…`)만 됩니다. 파일 링크는 거부하고, 지금 목록에 있는 링크만 엽니다.

#### Automations

백그라운드 작업이 돌았고 성공했는지 로그를 열지 않고 볼 수 있습니다. 목록은 같은 폴더의 `automations.json`에 직접 적고, 상태는 Dev Cockpit이 1분마다 확인합니다(모니터링을 멈춘 동안은 제외).

```json
[{"id": "backup", "title": "Nightly backup", "schedule": "Every day 02:00",
  "launchdLabel": "com.example.backup", "successFile": "~/backups/last-success",
  "logFile": "~/Library/Logs/backup.log", "maxAgeHours": 26},
 {"id": "digest", "title": "Mail digest", "schedule": "Weekdays 08:30",
  "successFile": "~/digest/latest.txt", "maxAgeHours": 80}]
```

| 항목 | 뜻 |
| --- | --- |
| `id` | 필수. 작업마다 다르게, 200자까지 |
| `title`, `schedule` | 필수. 한 줄, 각각 120자와 80자까지. 일정은 보여 주기만 함 |
| `launchdLabel` | 내 LaunchAgent의 이름. 영문자, 숫자, `.` `_` `-` |
| `successFile` | 작업이 성공했을 때 쓰는 파일. 이 파일의 날짜를 마지막 성공으로 봄 |
| `maxAgeHours` | 마지막 성공이 이 시간보다 오래되면 늦은 것으로 봄. 0보다 크고 8784까지. `successFile`이 있어야 함 |
| `logFile` | **Open log** 버튼이 생기고, 기본 앱으로 파일을 엶 |

경로는 `/`나 `~/`로 시작합니다. 목록은 작업 50개, 256 KB까지입니다. 이름이 다른 항목, 겹치는 `id` 같은 잘못은 짐작하지 않고 위젯에 알려 줍니다.

위에서부터 처음 맞는 상태를 보여 줍니다.

| 상태 | 조건 |
| --- | --- |
| **Running** | launchd가 지금 실행 중. 바로 전 실행이 실패했다면 함께 알려 줌 |
| **Failed** | 마지막 실행이 0이 아닌 종료 코드나 시그널로 끝남 |
| **Late** | 마지막 성공이 `maxAgeHours`보다 오래됨 |
| **Not run yet** | 로그인한 뒤로 launchd가 아직 실행하지 않았고 `maxAgeHours` 안의 성공 기록도 없음. 재시동한 뒤의 월간 작업 같은 경우 |
| **OK** | 마지막 성공이 `maxAgeHours` 안이거나 마지막 실행의 종료 코드가 0. `successFile`을 적었다면 그 파일이 있어야 함 |
| **Unknown** | 위의 어느 것도 알 수 없음. 이유를 줄에 적음(예: **Not loaded in launchd**) |

실패한 작업과 늦은 작업이 맨 위에 옵니다. 다른 앱이 예약해 돌리는 작업은 `launchdLabel` 없이 `successFile`만으로 판단합니다. `maxAgeHours`를 적지 않으면 **Unknown**으로 남습니다. 이 파일들의 내용은 읽지 않으며, 환경 변수처럼 launchd가 함께 알려 주는 다른 정보는 저장하거나 보여 주지 않습니다.

## 3. 서비스와 귀속 안전성

서비스 행에는 이름, 포트, CPU, 메모리, uptime과 **Open** / **Stop** / **Start** 버튼이 표시됩니다. 행을 펼치면 로그, 재시작, 명령, PID, health와 귀속 근거가 나옵니다.

- **Start:** 서비스 cwd에서 발견된 시작 명령 또는 명시적 프로젝트 override를 실행합니다.
- **Stop:** SIGTERM을 보냅니다. 펼친 행의 **Force kill**은 SIGKILL을 보냅니다. managed process group은 함께 중지합니다.
- **Restart:** 시작 명령을 아는 경우 중지 후 다시 시작합니다.
- **저신뢰 귀속:** PID, 전체 명령, cwd, 부모 정보를 보여 주고 승인을 요청합니다. 시스템·무관 프로세스를 자동으로 안전한 대상으로 간주하지 않습니다.
- **Health:** 안전한 기본값은 TCP입니다. 확인된 HTTP 서비스나 서비스별 명시 설정에만 HTTP를 사용합니다. method/path/status/interval을 설정할 수 있고 원격 health URL은 거부합니다.

## 4. 프리셋, preflight, dry-run

프로젝트 메뉴에서 **Presets…**를 엽니다.

- 프리셋은 발견된 서비스, 의존 edge와 readiness 조건으로 구성됩니다.
- **Plan**은 읽기 전용 dry-run입니다. 순차/병렬 group, command, cwd, 예상 포트, readiness와 rollback 순서를 표시합니다.
- preflight는 첫 실행 파일, cwd, 알려진 포트 충돌, Docker, Compose 파일과 health 설정을 확인합니다.
- 차단 결과는 **blocked — zero-start**로 표시되며 progress를 만들거나 process/container를 시작하지 않습니다.
- **Start**는 실행 직전에 preflight를 다시 수행합니다. 의존 group 순서대로 시작하고 readiness 실패 시 뒤 group을 중단한 뒤 소유한 서비스만 rollback합니다.
- **Stop**은 역순과 정확한 preset ownership을 사용합니다.
- **Open representative app once after health is ready**는 최대 60초 동안 확인해 한 번만 열며 무한 반복하지 않습니다.

Dry-run 자체는 읽기 전용이지만 그 뒤 상태가 바뀔 수 있으므로 Start가 핵심 검사를 반복합니다.

## 5. 이전 세션 복구

managed-process 원장 경로:

```text
~/Library/Application Support/com.min0504.devcockpit/session-ledger.json
```

시작 시 PID, PGID, OS process 시작 시각, command hash, cwd와 프로젝트 관계가 모두 일치해야 재연결합니다.

- **Recovered:** identity가 일치해 managed로 표현할 수 있습니다.
- **Ended:** 이전 process가 더 이상 없습니다.
- **Uncertain:** identity 불일치 또는 읽기 실패. 제어를 끄고 읽기 전용으로 둡니다.
- 어떤 record도 자동 재시작하지 않습니다. 새 앱 instance가 종료된다는 이유만으로 recovered process를 자동 중지하지 않습니다.
- 이전 stdout/stderr pipe는 복원할 수 없으며 recovered log session에 이 제약을 표시합니다.

**Settings → Previous session recovery**에서 확인합니다. 앱 재실행은 자동/process 수준 검증이 있지만 설치된 production 앱 재실행과 실제 reboot는 아직 RC gate입니다.

## 6. 대표 앱 열기

프로젝트 카드의 **App**을 누릅니다.

선택 순서:

1. 저장된 프로젝트 기본 대상(현재 후보로 재검증).
2. `127.0.0.1`의 정상 HTTP 서비스가 정확히 하나.
3. Android Studio 또는 Xcode 후보가 정확히 하나.
4. 그 외에는 picker에서 선택하고 필요하면 기본값으로 저장.

지원 대상:

- **Web:** 검증된 loopback URL과 `/docs`, `/admin` 같은 선택적 local path.
- **Android:** Gradle settings와 `app/src/main/AndroidManifest.xml`이 있을 때만 allowlist의 Android Studio로 프로젝트 root를 엽니다.
- **iOS:** Xcode로 열며 `.xcworkspace`를 `.xcodeproj`보다 우선합니다.

임의 앱 이름이나 shell command는 받지 않습니다. IDE가 없으면 설치 안내를 표시합니다. backend/API와 loopback launch smoke는 통과했지만 production GUI click-through는 아직 검증 공백입니다.

## 7. 타임라인과 진단

**Project menu → Timeline & diagnostics…**를 선택합니다.

- managed/Docker log line과 service start/stop, health, preset, port conflict event를 합칩니다.
- service, event kind, 15분/1시간/6시간/24시간으로 필터링합니다.
- **Preview diagnostic**에서 Markdown 또는 JSON을 로컬 생성합니다.
- token, password, secret, Authorization/Bearer, cookie, session ID, webhook 주소, 서명된 URL, 일회용 인증번호의 일반 형태를 preview 전에 마스킹합니다.
- **Copy**를 누르기 전에는 clipboard에 쓰지 않으며 외부로 업로드하지 않습니다.

상한: structured event 메모리 5,000개, non-blocking disk queue, 5 MiB `timeline.ndjson`을 절반 수준으로 rotation, log session/line 상한. 마스킹은 방어 기능이지 모든 비밀 형태를 보장하지 않으므로 preview를 확인하세요.

## 8. 설정·프리셋 백업/가져오기

**Settings → Settings & preset backup**을 엽니다.

- **Export & copy JSON:** schema version이 있는 global config와 project override를 내보냅니다. preset, health check와 launch default도 포함합니다.
- PID, log 내용, session ledger와 감지된 secret-like command 값을 제외합니다. query가 있는 legacy health URL도 경고와 함께 제외합니다.
- **Dry-run import:** 지원하지 않는 future/zero schema와 알 수 없는 nested field를 거부하고 global/project 변경을 added, changed, unchanged, missing, conflict로 나눕니다.
- 없는 프로젝트와 잘못된 service/preset reference는 선택할 수 없습니다.
- **Apply selected:** 유효한 선택 항목만 적용하며 먼저 현재 config를 `config.pre-import-<timestamp>.json`으로 복사합니다.

installer의 legacy settings backup과 앱 내부 backup 기능은 서로 다릅니다.

## 9. 로그, Docker, Git, 알림

- Live log는 session별 ring buffer(2,000줄, 줄당 4,000자)를 사용하며 filter, pause/catch-up, clear, copy, follow를 지원합니다.
- Docker daemon이 있으면 state, health, port, CPU/memory, log, start/stop/restart와 Compose up/down을 제공합니다.
- Git은 branch, dirty, ahead/behind와 마지막 commit을 표시합니다.
- 알림은 예상치 못한 service/container 종료, health 실패/복구, 충돌과 Docker 전이를 대상으로 하며 cooldown과 sleep/wake grace가 있습니다.

## 10. 설정 경로와 제거

앱 데이터 디렉터리:

```text
~/Library/Application Support/com.min0504.devcockpit/
```

`config.json`, `session-ledger.json`, `timeline.ndjson`, pre-import backup 등이 생길 수 있습니다.

제거:

1. Dev Cockpit을 종료합니다.
2. `Dev Cockpit.app`과, 있으면 `Dev Cockpit.previous.app`을 삭제합니다.
3. 원하면 위 Application Support 디렉터리를 삭제합니다.
4. 구 installer가 만들었다면 `~/.config/dev-cockpit.backup/`과 빈 legacy `~/.config/dev-cockpit/`도 선택적으로 삭제합니다.

## 11. 검증 경계

자동·command/API 검증은 preflight zero-start, process ownership, recovery identity, launch 선택, masking, backup schema 등 핵심 RC logic을 다룹니다. production 앱 GUI 전체 click-through, 설치 앱 relaunch recovery, 실제 reboot, Developer ID 서명/공증/스테이플, 실제 Ed25519 성공/실패 chain, fresh-machine install/rollback은 미검증입니다.
