# Usage Guide

How to install and operate the current Dev Cockpit release candidate.

*한국어판: [USAGE.ko.md](USAGE.ko.md)*

## 1. Choose a distribution path

### Existing unsigned npm installer (1.0.1)

```bash
npx @min0504/dev-cockpit@1.0.1
```

This runs the separately published installer package, not the private root source package. It supports macOS Apple Silicon and Node.js 18+.

What 1.0.1 actually does:

1. Downloads `Dev-Cockpit-1.0.1-macos-aarch64.zip` from GitHub Releases.
2. Compares the bytes with the SHA-256 embedded in `install.js`.
3. Installs to `/Applications`, falling back to `~/Applications`, or uses `--dir`.
4. Deletes an existing `Dev Cockpit.app` before extraction. The published installer has no automatic rollback copy.
5. Extracts with `ditto`, removes `com.apple.quarantine`, and opens the app unless `--no-open` is supplied.

```bash
npx @min0504/dev-cockpit@1.0.1 --help
npx @min0504/dev-cockpit@1.0.1 --dir "$HOME/Applications" --no-open
```

Important limitations:

- The artifact is unsigned and not notarized. SHA-256 verifies integrity against the installer’s pinned value, not publisher identity.
- Quarantine removal is an explicit Gatekeeper bypass used by this existing developer installer.
- The published npm 1.0.1 has no `--channel`, `--no-preserve`, settings-backup, or previous-app rollback option.
- The checked-in RC `installer/install.js` adds those options and `Dev Cockpit.previous.app`, but it has not been republished as a new npm version; its channel option still uses the pinned v1.0.1 URL. Its backup path is legacy `~/.config/dev-cockpit`, while current app data is under `~/Library/Application Support/com.min0504.devcockpit/` and is not removed by replacing the `.app`.

Use this only as an unsigned developer distribution. See [SIGNING.md](SIGNING.md).

### Build from source

```bash
git clone https://github.com/minsdevs/dev-cockpit.git
cd dev-cockpit
npm install
npm run tauri build
```

Output:

```text
src-tauri/target/release/bundle/macos/Dev Cockpit.app
```

This does not by itself produce a Developer ID signed or notarized artifact.

## 2. Open and navigate

After launch, use the menu-bar gauge icon.

| Key/action | Result |
| --- | --- |
| Click the menu-bar gauge icon | Show or hide the panel |
| Right-click the menu-bar gauge icon | Open the tray menu |
| `/` or `⌘F` | Focus search |
| `Esc` | Close the current sheet, clear search, then hide the panel |
| Pin | Keep the panel visible on focus loss |
| Panel → Pause, or Tray → Pause Monitoring | Stop periodic scans |
| Panel → Refresh, or Tray → Rescan Now | Force scan and project rediscovery |
| Tray → Desktop Widgets | Show or hide each desktop widget |

The panel groups projects into **Running**, **Running outside a project**, unlinked containers, **Not running**, **Other open ports**, and **No remote repository**. Two processes on one port are reported at the top.

A green dot means the process or container is running. It turns yellow or red, with the reason in words, only when a check found a problem. Open a row to see whether its health was checked at all.

### Desktop widgets

There are six, each turned on in **Settings** or **Tray → Desktop Widgets**. They stay on the desktop under every app and on every Space, and do not take focus. Drag a widget by its title to move it; the position is remembered.

#### Open now

- It lists everything, without a maximum: what is running (problems first) and other open ports by program. If the list is longer than the screen, it scrolls.
- **Settings → Other open ports** also hides that column here.
- Click it, or **Open panel**, to open the panel. **Open** appears only for a port with something to show in a browser, and opens it in your default browser.

#### AI limits

It shows how much of each AI plan is used, per period, and when that starts over. Plans that count from the first use say so until then, as in `resets 5h after first use`. The bar turns yellow at 70% and red at 90%. Numbers that are not current are dimmed and say how old they are. Point at a cell for the exact reset time.

Dev Cockpit does not ask any AI service itself. It runs `~/.local/bin/ai-limits --widget`, a command you provide, every two minutes (not while monitoring is paused). **Refresh** adds `--refresh`. The command prints:

```json
{"services": [{"name": "Codex", "plan": "team", "icon": "data:image/png;base64,…",
  "updatedAt": 1798295454, "failed": false,
  "limits": [{"group": "", "minutes": 300, "usedPercent": 48, "resetsAt": 1798313454}]}]}
```

Only `name`, `limits` and `usedPercent` are required. Times are seconds since 1970, `minutes` is the length of the period, and `group` names the models when a service counts them apart. Set `failed` when the numbers are older ones because the last read did not work.

#### AI sessions

Claude Code, Codex and Antigravity sessions on this Mac: which one waits for you, which failed, which is still working and for how long, and which are done. It reads the state files those tools keep in `~/.claude`, `~/.codex` and `~/.gemini`, and never what was said in a session. Codex does not note that it waits for a permission: such a session shows as working, and as waiting after an hour without news. Antigravity has no link to a single conversation, so a click on one from its app only brings the app up; those from its `agy` command cannot be opened.

#### Study and To-do

Both show a list another tool writes, such as a script or an AI assistant. Dev Cockpit reads the file, keeps your ticks in a file of its own (`study-done.json`, `todo-done.json`), and never changes the list. Rewrite the list whenever you like: a tick stays as long as the item keeps its `id`.

`~/Library/Application Support/com.min0504.devcockpit/study.json` holds the study days: the coming ones, and the last one if you want to be told what was left of it:

```json
{"syncedAt": 1798334288, "days": [{"date": "2027-01-04", "start": "14:00", "end": "18:00",
  "title": "Networks", "notes": ["Exam at 20:00"], "links": [],
  "steps": [{"id": "2027-01-04/textbook", "label": "Textbook", "text": "p.120–142",
    "links": [{"label": "Chapter 7", "url": "https://example.com/7"}]}]}]}
```

Only `date`, `title`, `steps`, and each step's `id` and `label` are required. `syncedAt` is in seconds since 1970; an old one is pointed out.

`todo.json` in the same folder holds what you have to do yourself:

```json
[{"id": "library-books", "title": "Return the library books", "due": "2027-01-15T18:00",
  "detail": "Main building, first floor", "links": [{"label": "Map", "url": "https://example.com/map"}]}]
```

Only `id` and `title` are required. `due` is a local date, with a time if there is one.

Links may be web pages or links into apps (`myapp://…`). Links to files are refused, and only a link that is in the list now can be opened.

#### Automations

It shows whether your background jobs ran and succeeded, without opening a log. You write the list, `automations.json` in the same folder; Dev Cockpit works out the state every minute (not while monitoring is paused):

```json
[{"id": "backup", "title": "Nightly backup", "schedule": "Every day 02:00",
  "launchdLabel": "com.example.backup", "successFile": "~/backups/last-success",
  "logFile": "~/Library/Logs/backup.log", "maxAgeHours": 26},
 {"id": "digest", "title": "Mail digest", "schedule": "Weekdays 08:30",
  "successFile": "~/digest/latest.txt", "maxAgeHours": 80}]
```

| Field | Meaning |
| --- | --- |
| `id` | Required, different for each job, up to 200 characters |
| `title`, `schedule` | Required, one line, up to 120 and 80 characters. The schedule is only shown |
| `launchdLabel` | A LaunchAgent of yours: letters, digits and `.` `_` `-` |
| `successFile` | A file the job writes when it succeeds. Its date counts as the last success |
| `maxAgeHours` | How old the last success may get before the job is late: above 0, up to 8784. Needs a `successFile` |
| `logFile` | Adds **Open log**, which opens the file in its default app |

Paths start with `/` or `~/`. The list holds up to 50 jobs and 256 KB. A field with another name, an `id` used twice or any other mistake is reported in the widget instead of a guess.

The first state that fits is shown:

| State | When |
| --- | --- |
| **Running** | launchd is running it now. A failure of the run before is mentioned |
| **Failed** | The last run ended with an exit code other than 0, or by a signal |
| **Late** | The last success is older than `maxAgeHours` |
| **Not run yet** | launchd has not started it since you logged in, as with a monthly job after a restart, and no success within `maxAgeHours` is known |
| **OK** | The last success is within `maxAgeHours`, or the last run ended with exit code 0. With a `successFile`, that file must exist |
| **Unknown** | None of the above can be told. The row says why, for example **Not loaded in launchd** |

Failed and late jobs come first. A job that another app schedules has no `launchdLabel` and is judged by its `successFile` alone; give it `maxAgeHours`, or it stays **Unknown**. The contents of these files are never read, and nothing else that launchd reports, such as environment variables, is kept or shown.

## 3. Services and attribution safety

Service rows show the name, port, CPU, memory, uptime, and **Open** / **Stop** / **Start** buttons. Open a row for logs, restart, the command, PID, health, and attribution.

- **Start:** uses a discovered start command or an explicit project override in the service cwd.
- **Stop:** sends SIGTERM. **Force kill** in the opened row sends SIGKILL. Managed process groups are stopped together.
- **Restart:** stop then start when the command is known.
- **Low-confidence ownership:** the UI asks for confirmation showing PID, full command, cwd, and parent information. System or unrelated processes are not silently treated as safe.
- **Health:** TCP is the safe default. HTTP checks are used only for recognized HTTP services or explicit per-service configuration. Custom method/path/status/interval settings are available through project config; remote health URLs are rejected.

## 4. Presets, preflight, and dry-run

Open a project menu and choose **Presets…**.

- A preset contains discovered services, dependency edges, and readiness conditions.
- **Plan** runs a read-only dry-run. It displays sequential/parallel groups, command, cwd, expected ports, readiness, and rollback order.
- Preflight checks the first executable, cwd, known port conflicts, Docker availability, Compose files, and health settings.
- A blocking result shows **blocked — zero-start** and does not create progress or start a process/container.
- **Start** repeats preflight immediately before execution. Services start by dependency group; readiness failure cancels later groups and rolls back owned services.
- **Stop** uses reverse dependency order and exact preset ownership.
- **Open representative app once after health is ready** polls for up to 60 seconds, opens once, and does not retry forever.

Dry-run is read-only, but state may change afterward; this is why Start repeats the critical checks.

## 5. Previous-session recovery

Dev Cockpit writes a managed-process ledger to:

```text
~/Library/Application Support/com.min0504.devcockpit/session-ledger.json
```

On launch, it requires matching PID, PGID, OS process start time, command hash, cwd, and project relationship before reconnecting.

- **Recovered:** identity matches and the process can be represented as managed.
- **Ended:** the old process no longer exists.
- **Uncertain:** an identity mismatch or unreadable identity; controls are disabled and the record is read-only.
- No record is automatically restarted. Recovered processes are not automatically stopped merely because the new app instance exits.
- Historical stdout/stderr pipes cannot be reconstructed; the recovered log session explains this limitation.

View records in **Settings → Previous session recovery**. App relaunch behavior has automated/process-level coverage, but installed production-app relaunch and real reboot remain unverified RC gates.

## 6. Representative app launch

Press **App** on a project card.

Selection order:

1. Saved project default, revalidated against current candidates.
2. Exactly one healthy HTTP service on `127.0.0.1`.
3. Exactly one Android Studio or Xcode candidate.
4. Otherwise, a picker asks you to choose and optionally save a default.

Supported targets:

- **Web:** validated loopback URL and optional local path such as `/docs` or `/admin`.
- **Android:** project root only when Gradle settings and `app/src/main/AndroidManifest.xml` are present; opens allowlisted Android Studio.
- **iOS:** Xcode; `.xcworkspace` is preferred over `.xcodeproj`.

No arbitrary app name or shell command is accepted. Missing IDEs produce installation guidance. Production GUI click-through is still an RC verification gap even though backend/API and loopback launch smoke tests pass.

## 7. Timeline and diagnostics

Choose **Project menu → Timeline & diagnostics…**.

- Combines managed/Docker log lines with service start/stop, health, preset, and port-conflict events.
- Filters by service, event kind, and 15-minute/1-hour/6-hour/24-hour ranges.
- **Preview diagnostic** builds Markdown or JSON locally.
- Common token, password, secret, Authorization/Bearer, cookie, session ID, webhook URL, signed URL, and one-time code shapes are masked before preview.
- Nothing is copied until you click **Copy**; no diagnostic is uploaded.

Limits: 5,000 in-memory structured events, non-blocking disk queue, a 5 MiB `timeline.ndjson` rotated to roughly half-size, bounded log sessions and line lengths. Masking is defensive, not a guarantee that every possible secret format is recognized; review the preview.

## 8. Settings and preset backup/import

Open **Settings → Settings & preset backup**.

- **Export & copy JSON:** schema-versioned global config and project overrides, including presets, health checks, and launch defaults.
- Excludes PID, log content, session ledger, and detected secret-like command values. Query-bearing legacy health URLs are excluded with warnings.
- **Dry-run import:** rejects unsupported future/zero schemas and unknown nested fields; classifies global/project changes as added, changed, unchanged, missing, or conflict.
- Missing projects and invalid service/preset references are not selectable.
- **Apply selected:** applies only selected valid items and first copies the current config to `config.pre-import-<timestamp>.json`.

The installer’s legacy settings backup is not this in-app backup feature.

## 9. Logs, Docker, Git, and notifications

- Live logs use a per-session ring buffer (2,000 lines, 4,000 characters per line); filter, pause/catch-up, clear, copy, and follow are available.
- Docker rows expose state, health, ports, CPU/memory, logs, start/stop/restart, and Compose up/down when the daemon is available.
- Git shows branch, dirty count, ahead/behind, and last commit.
- Notifications cover unexpected service/container exit, health failure/recovery, conflicts, and Docker transitions, with cooldown and sleep/wake grace.

## 10. Configuration and uninstall

App data directory:

```text
~/Library/Application Support/com.min0504.devcockpit/
```

Possible files include `config.json`, `session-ledger.json`, `timeline.ndjson`, and pre-import backups.

To uninstall:

1. Quit Dev Cockpit.
2. Delete `Dev Cockpit.app` and, if present, `Dev Cockpit.previous.app`.
3. Optionally delete the Application Support directory above.
4. If the old installer created them, optionally remove `~/.config/dev-cockpit.backup/` and an empty legacy `~/.config/dev-cockpit/`.

## 11. Validation boundary

Automated and command/API tests cover the main RC logic, including preflight zero-start, process ownership, recovery identity, launch selection, masking, and backup schema checks. The following remain unverified: full production-app GUI click-through, installed-app relaunch recovery, real reboot, Developer ID signing/notarization/stapling, real Ed25519 success/failure chain, and fresh-machine install/rollback.
