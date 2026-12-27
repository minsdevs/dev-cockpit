# Dev Cockpit

An always-visible macOS menu-bar dashboard for local development environments.

Dev Cockpit discovers projects, listening ports, development processes, Docker containers, and Git state; groups them by project; and provides guarded start, stop, restart, logs, presets, health checks, launch targets, timelines, and settings backup from one popover.

*Read this in [Korean (한국어)](README.ko.md).*

## RC status (2026-08-24)

The current release-candidate source implements the features documented below, and its automated checks pass. It is **not yet an approved production distribution**:

- Production `.app` GUI click-through and installed-app relaunch recovery are not fully verified.
- A real Mac reboot recovery test has not been performed.
- There is no valid Developer ID identity on the verification machine, so real signing, notarization, stapling, and Gatekeeper acceptance are unverified.
- Rust/Node Ed25519 verification and interrupted-install recovery are implemented. The production trust store is empty, so online updates and publishing remain fail-closed.
- Project memory trends and overload alerts remain deferred.

See [Additional features and RC record](ADDITIONAL_FEATURES.md) and [Signing and distribution status](docs/SIGNING.md).

## Features

- **Project-centric monitoring** — listening ports, process CPU/RSS, Docker state, Git status, health, conflicts, and attribution confidence.
- **Desktop widgets** — optional windows fixed on the desktop, under all apps:
  - **Open now:** everything that is running or holds a port, what is not responding, and the documents you changed last, each with **Open** and **Show in Finder**.
  - **AI limits:** how much of each AI plan is used and when it resets, read from your own `ai-limits` command.
  - **AI sessions:** which Claude Code and Codex sessions wait for you, are working, or are done.
  - **Study** and **To-do:** lists another tool writes, with ticks and links.
  - **Automations:** whether your background jobs ran and succeeded, failed or are late, from launchd and the date of a file each job writes.
- **Guarded control** — detected or explicitly configured start commands; process-group stop/restart; confirmation for low-confidence attribution.
- **Preset planning and execution** — dependency ordering, parallel groups, readiness checks, rollback, and a read-only preflight/dry-run. Start repeats the preflight and starts zero services on a blocking error.
- **Conservative session recovery** — a local ledger verifies PID, PGID, OS start time, command hash, cwd, and project before reconnecting. Uncertain records are read-only; nothing is automatically restarted.
- **Representative app launch** — validated healthy loopback web targets, Android Studio, or Xcode (`.xcworkspace` preferred), with explicit selection when ambiguous.
- **Timeline and diagnostics** — bounded project events and logs, filters, local secret masking, and preview-before-copy Markdown/JSON diagnostics.
- **Settings and preset backup/import** — versioned JSON export, import dry-run, selective application, schema checks, and automatic pre-import config backup.
- **Docker, Git, logs, notifications, search, and launch-at-login** — detailed in [FEATURES.md](docs/FEATURES.md).

## Requirements

### Existing npm installer

- macOS 12+
- Apple Silicon (`arm64`)
- Node.js 18+

### Building from source

- macOS 12+
- Node.js 20+ with npm
- Stable Rust toolchain
- Docker CLI/daemon only for Docker features

## Install and package layout

| What is versioned? | Version | Source |
|---|---|---|
| Private React/Tauri app workspace | `1.0.1` | [Root manifest](package.json), not published by this workspace |
| Installer source in this checkout | `1.0.2` | [Installer manifest](installer/package.json) |
| Published installer (`latest`, checked 2026-11-23) | `@min0504/dev-cockpit@1.0.2` | [npm registry metadata](https://registry.npmjs.org/@min0504%2fdev-cockpit/latest) |

Check the current tag without downloading or executing the installer:

```bash
npm view @min0504/dev-cockpit dist-tags.latest
```

Matching version numbers do not prove the published tarball matches this checkout. The published `1.0.2` metadata lists two packaged files; the checkout's installer manifest names four files for inclusion. The notes below describe historical `1.0.1`, not a test of the published `1.0.2`.

### Security status of the existing 1.0.1 installer

The historical `1.0.1` installer used an **unsigned** GitHub artifact and a pinned SHA-256. Neither the hash nor a successful install is proof of publisher identity, signing, or notarization.

- SHA-256 detects bytes that differ from the hash embedded in the installer; it is an integrity check, **not publisher identity or macOS code-signing proof**.
- Removing quarantine bypasses the normal first-launch Gatekeeper quarantine path; it does not make the app signed or notarized.
- The **published npm 1.0.1** supports only `--dir`, `--no-open`, and help. It deletes an existing app before extraction; it has no previous-app rollback or settings-backup option.
- For the checked-in `1.0.2`, see the [installer entry point](installer/install.js) and [transaction code](installer/transaction.js). Do not assume those options or safeguards are present in a registry release solely because its version matches.

Historical, version-pinned help example (not the latest tag):

```bash
npx @min0504/dev-cockpit@1.0.1 --help
```

Manual unsigned installation is also possible from [GitHub Releases](https://github.com/minsdevs/dev-cockpit/releases), but it has the same unsigned-artifact caveat.

## Build and run

```bash
npm install
npm run tauri dev

# production bundle (not automatically Developer ID signed/notarized)
npm run tauri build
# src-tauri/target/release/bundle/macos/Dev Cockpit.app
```

A local source build is an unsigned developer build unless you separately configure and complete Developer ID signing and Apple notarization.

## Usage at a glance

| Action | How |
| --- | --- |
| Toggle panel | Menu-bar icon |
| Search | `/` or `⌘F` |
| Close/back | `Esc` |
| Force-stop a service | `⌥`-click Stop |
| Presets and dry-run | Project menu → **Presets…** → **Plan** |
| Representative app | Project card → **App** |
| Timeline/diagnostics | Project menu → **Timeline & diagnostics…** |
| Recovery and backup | **Settings** |

Full guide: [docs/USAGE.md](docs/USAGE.md).

## Local data

Current application data is stored in:

```text
~/Library/Application Support/com.min0504.devcockpit/
```

It can include `config.json`, `session-ledger.json`, bounded `timeline.ndjson`, and `config.pre-import-*.json` backups. Live log ring buffers are memory-bounded; the structured timeline is persisted and rotated.

## Documentation

| Document | Contents |
| --- | --- |
| [USAGE.md](docs/USAGE.md) | Installation and day-to-day operation ([한국어](docs/USAGE.ko.md)) |
| [FEATURES.md](docs/FEATURES.md) | Current RC feature behavior ([한국어](docs/FEATURES.ko.md)) |
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | Modules, data flow, IPC, and safety ([한국어](docs/ARCHITECTURE.ko.md)) |
| [SIGNING.md](docs/SIGNING.md) | Existing unsigned distribution and blocked production release path |
| [ADDITIONAL_FEATURES.md](ADDITIONAL_FEATURES.md) | RC verification record and deferred work |

## Development validation

```bash
npm test
npm run typecheck
npm run build
(cd src-tauri && cargo fmt --all -- --check)
(cd src-tauri && cargo clippy --all-targets --all-features -- -D warnings)
(cd src-tauri && cargo test --all-targets --all-features)
```

The existing test commands include ephemeral Ed25519, tampering/interrupted installs, Node↔Rust recovery and update UI tests. Production GUI, actual reboot, signing/notarization, production-key provisioning and fresh-machine validation remain separate gates. See [SIGNING.md](docs/SIGNING.md) for the protocol and limits.

## Distribution policy

- **Unsigned developer distribution:** source builds and the existing pinned 1.0.1 npx installer. Suitable only when the user understands the unsigned/quarantine-removal behavior.
- **Formal macOS distribution:** Developer ID signed, Apple-notarized and stapled artifact plus a real Ed25519-signed update manifest verified by the app. Apple Developer Program membership is required for this formal Developer ID/notarization path, **not for npm publication itself**.
- The current release workflow checks these requirements before creating a GitHub Release. Until credentials, entitlements, and production Ed25519 trust keys/signatures are configured, new signed releases are blocked fail-closed.

## License

[MIT](LICENSE)
