//! Service control: start / stop / restart processes, compose actions and
//! "open in …" helpers. Every mutating entry point validates its target
//! against the current snapshot — the UI can only act on what was detected.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::models::{ServiceKind, Snapshot};
use crate::scan::procs;
use crate::state::{AppState, ManagedChild};
use crate::util::{now_ms, run_cmd};

/// Notification-suppression key for a service (mirrors notify.rs).
pub fn service_suppress_key(project: &Option<String>, name: &str, port: u16) -> String {
    format!("s|{}|{}|{}", project.as_deref().unwrap_or("-"), name, port)
}

fn find_service_by_pid(snapshot: &Snapshot, pid: i32) -> Option<crate::models::Service> {
    snapshot
        .projects
        .iter()
        .flat_map(|p| p.services.iter())
        .chain(snapshot.orphan_services.iter())
        .find(|s| s.pid == Some(pid) && s.kind == ServiceKind::Process)
        .cloned()
}

// ---------------------------------------------------------------------------
// stop / kill
// ---------------------------------------------------------------------------

/// Both start times must be known and equal; an unknown one proves nothing.
fn is_same_process(expected: Option<u64>, current: Option<u64>) -> bool {
    expected.is_some() && expected == current
}

/// SIGTERM (or SIGKILL when `force`) a detected dev process. Kills the whole
/// process group when the target leads it or when we started that group, so
/// `npm run dev` trees die together; otherwise only the process itself. Escalates to SIGKILL automatically after a grace period.
///
/// Safety: low-attribution or system processes require explicit `confirmed`
/// flag to prevent accidental termination of unrelated processes.
pub fn stop_pid(app: &AppHandle, pid: i32, force: bool, confirmed: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let me = std::process::id() as i32;
    if pid <= 1 || pid == me {
        return Err("refusing to signal this pid".into());
    }
    let snapshot = state.snapshot_clone();
    let Some(svc) = find_service_by_pid(&snapshot, pid) else {
        return Err("process is not a detected dev service".into());
    };
    if state
        .managed
        .lock()
        .expect("managed lock")
        .values()
        .any(|child| child.pid == pid && child.read_only)
    {
        return Err(
            "recovery identity is uncertain; this process is read-only and cannot be stopped"
                .into(),
        );
    }

    // Safety gate: require explicit confirmation for low-confidence attribution
    if !confirmed
        && matches!(
            svc.attribution,
            Some(crate::models::AttributionLevel::Low) | None
        )
    {
        return Err(format!(
            "confirmation_required:Low attribution confidence — verify before stopping.\n\
                 PID: {}\n\
                 Command: {}\n\
                 CWD: {}\n\
                 Parent: {}\n\
                 Attribution: {}",
            pid,
            svc.cmd_full.as_deref().unwrap_or("unknown"),
            svc.cwd.as_deref().unwrap_or("unknown"),
            match (&svc.parent_pid, &svc.parent_command) {
                (Some(ppid), Some(pcmd)) => format!("{pcmd} (pid {ppid})"),
                (Some(ppid), None) => format!("pid {ppid}"),
                _ => "unknown".to_string(),
            },
            svc.attribution_reason.as_deref().unwrap_or("none"),
        ));
    }

    // The snapshot can be old (monitoring paused, scan failing) and the pid may
    // belong to another process by now. Our own children keep their pid until
    // they leave the ledger.
    let is_own_child = state
        .managed
        .lock()
        .expect("managed lock")
        .values()
        .any(|child| child.pid == pid);
    if !is_own_child && !is_same_process(svc.proc_started_sec, procs::started_sec(pid)) {
        state.request_scan();
        return Err(format!(
            "pid {pid} is no longer the process shown in the list; nothing was stopped"
        ));
    }

    // Suppress "service stopped" notifications for this intentional action.
    for port in svc.ports.iter().copied().chain(std::iter::once(0)) {
        state.suppress(
            &service_suppress_key(&svc.project_path, &svc.name, port),
            30,
        );
    }

    if let Some(project) = &svc.project_path {
        state.timeline.record(
            project,
            Some(&svc.name),
            "stop",
            "info",
            &format!(
                "{} requested for pid {pid}",
                if force { "Force stop" } else { "Stop" }
            ),
        );
    }
    let target = StopTarget::of(pid, &managed_pgids(&state));
    target.signal(if force { libc::SIGKILL } else { libc::SIGTERM })?;

    if !force {
        // Escalate if it, or anything else in its group, ignores SIGTERM.
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if target.survives() {
                let _ = target.signal(libc::SIGKILL);
            }
            app2.state::<AppState>().request_scan();
        });
    }
    state.request_scan();
    Ok(())
}

/// Stop a process only when it is present in the managed ledger. This is used
/// by preset rollback before the monitor snapshot necessarily observes a new PID.
pub fn stop_owned_managed(app: &AppHandle, pid: i32) -> Result<(), String> {
    let state = app.state::<AppState>();
    let child = state
        .managed
        .lock()
        .expect("managed lock")
        .values()
        .find(|child| child.pid == pid && !child.read_only)
        .cloned()
        .ok_or_else(|| "process is not owned by the managed session ledger".to_string())?;
    if let Some(project) = &child.project_path {
        state.timeline.record(
            project,
            Some(&child.name),
            "stop",
            "info",
            &format!("Preset-owned stop requested for pid {pid}."),
        );
    }
    let target = StopTarget::of(pid, &[child.pgid]);
    target.signal(libc::SIGTERM)?;
    let app2 = app.clone();
    let managed_id = child.id.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let state = app2.state::<AppState>();
        let still_owned = state
            .managed
            .lock()
            .expect("managed lock")
            .get(&managed_id)
            .is_some_and(|current| current.pid == pid && !current.read_only);
        if still_owned && target.survives() {
            let _ = target.signal(libc::SIGKILL);
        }
        state.request_scan();
    });
    state.request_scan();
    Ok(())
}

/// Whether stopping `pid` may take its whole process group down. A process
/// that merely sits in somebody else's group (a shell script, an editor)
/// must not drag its neighbours along.
fn may_signal_group(pid: i32, pgid: i32, own_pgid: i32, managed_pgids: &[i32]) -> bool {
    pgid > 1 && pgid != own_pgid && (pgid == pid || managed_pgids.contains(&pgid))
}

/// Process groups that Dev Cockpit started itself.
fn managed_pgids(state: &AppState) -> Vec<i32> {
    state
        .managed
        .lock()
        .expect("managed lock")
        .values()
        .filter(|child| !child.read_only)
        .map(|child| child.pgid)
        .collect()
}

/// What one stop action is about, settled before the first signal: once the
/// process is gone, its group can no longer be looked up.
#[derive(Debug, Clone, Copy)]
struct StopTarget {
    /// The process group when `may_signal_group` allows it, else the process.
    id: i32,
    whole_group: bool,
    /// Start time of process `id`, which for a group is its leader.
    started: Option<u64>,
}

impl StopTarget {
    fn of(pid: i32, managed_pgids: &[i32]) -> Self {
        let own_pgid = unsafe { libc::getpgid(0) };
        let pgid = procs::pgid_of(pid);
        let whole_group = may_signal_group(pid, pgid, own_pgid, managed_pgids);
        let id = if whole_group { pgid } else { pid };
        Self {
            id,
            whole_group,
            started: procs::started_sec(id),
        }
    }

    fn signal(&self, sig: i32) -> Result<(), String> {
        let r = unsafe {
            if self.whole_group {
                libc::killpg(self.id, sig)
            } else {
                libc::kill(self.id, sig)
            }
        };
        if r != 0 {
            let err = std::io::Error::last_os_error();
            // ESRCH = already gone: that's success for a stop action.
            if err.raw_os_error() == Some(libc::ESRCH) {
                return Ok(());
            }
            return Err(format!("signal failed: {err}"));
        }
        Ok(())
    }

    /// Whether anything of it still runs. A group id stays taken as long as
    /// the group has members, so without a leader it is still the same group;
    /// a leader that started later belongs to a new one.
    fn survives(&self) -> bool {
        let now = procs::started_sec(self.id);
        if self.whole_group {
            procs::group_alive(self.id) && (now.is_none() || now == self.started)
        } else {
            procs::alive(self.id) && is_same_process(self.started, now)
        }
    }
}

// ---------------------------------------------------------------------------
// start
// ---------------------------------------------------------------------------

/// Spawn a start command in its own process group, with output captured into
/// a log session. The command runs through the user's login shell so nvm /
/// pnpm / pyenv installs resolve exactly like in a terminal.
pub fn start_service(
    app: &AppHandle,
    project_path: &str,
    service_name: &str,
) -> Result<String, String> {
    start_service_for_preset(app, project_path, service_name, None)
}

pub fn start_service_for_preset(
    app: &AppHandle,
    project_path: &str,
    service_name: &str,
    preset_id: Option<String>,
) -> Result<String, String> {
    let state = app.state::<AppState>();
    let snapshot = state.snapshot_clone();
    let project = snapshot
        .projects
        .iter()
        .find(|p| p.path == project_path)
        .ok_or_else(|| "unknown project".to_string())?;
    let svc = project
        .services
        .iter()
        .find(|s| s.name == service_name && s.kind == ServiceKind::Startable)
        .or_else(|| project.services.iter().find(|s| s.name == service_name))
        .ok_or_else(|| format!("no service named {service_name}"))?;
    let command = svc
        .start_command
        .clone()
        .ok_or_else(|| "no start command detected — set one in project settings".to_string())?;
    let dir = svc.cwd.clone().unwrap_or_else(|| project_path.to_string());
    spawn_managed(
        app,
        &command,
        &dir,
        service_name,
        Some(project_path.to_string()),
        preset_id,
    )
}

pub fn spawn_managed(
    app: &AppHandle,
    command: &str,
    dir: &str,
    name: &str,
    project_path: Option<String>,
    preset_id: Option<String>,
) -> Result<String, String> {
    if command.trim().is_empty() {
        return Err("empty command".into());
    }
    if !Path::new(dir).is_dir() {
        return Err(format!("directory not found: {dir}"));
    }
    let state = app.state::<AppState>();

    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-ilc", command])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("FORCE_COLOR", "0")
        .env("NO_COLOR", "1");
    #[allow(unused_imports)]
    use std::os::unix::process::CommandExt;
    cmd.process_group(0); // own group → clean tree kill, survives our stdout

    let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
    let pid = child.id() as i32;
    let managed_id = format!("{}-{pid}", now_ms() % 1_000_000);

    let session = state.logs.open_managed(
        app,
        &managed_id,
        &format!("{name} — {command}"),
        project_path.clone(),
        Some(name.to_string()),
        (child.stdout.take(), child.stderr.take()),
    );

    let project_for_timeline = project_path.clone();
    let mut managed_child = ManagedChild {
        id: managed_id.clone(),
        pid,
        pgid: pid,
        name: name.to_string(),
        project_path,
        dir: dir.to_string(),
        command: command.to_string(),
        started_ms: now_ms(),
        process_started_sec: 0,
        command_hash: String::new(),
        preset_id,
        log_session: session.clone(),
        recovered: false,
        read_only: false,
    };
    let identity = match crate::session::register(&managed_child) {
        Ok(identity) => identity,
        Err(error) => {
            unsafe {
                libc::killpg(pid, libc::SIGTERM);
            }
            state.logs.push(
                app,
                &session,
                "── session ledger failed; process stopped ──",
                true,
            );
            state.logs.mark_ended(app, &session);
            return Err(format!(
                "session ledger failed; zero ownership retained: {error}"
            ));
        }
    };
    managed_child.process_started_sec = identity.process_started_sec;
    managed_child.command_hash = identity.command_hash;
    state
        .managed
        .lock()
        .expect("managed lock")
        .insert(managed_id.clone(), managed_child);
    if let Some(project) = &project_for_timeline {
        state.timeline.record(
            project,
            Some(name),
            "start",
            "info",
            &format!("Started pid {pid}: {command}"),
        );
    }

    // Reap + lifecycle: wait for the direct child, then watch the group.
    // The log readers keep draining until every pipe writer is gone.
    let app2 = app.clone();
    let mid = managed_id.clone();
    let exit_project = project_for_timeline;
    let exit_name = name.to_string();
    std::thread::Builder::new()
        .name(format!("managed-wait-{pid}"))
        .spawn(move || {
            let _ = child.wait();
            // The direct child died; grandchildren may keep the group alive.
            loop {
                if !procs::group_alive(pid) {
                    break;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            let state = app2.state::<AppState>();
            let session = {
                let mut managed = state.managed.lock().expect("managed lock");
                managed.remove(&mid).map(|m| m.log_session)
            };
            if let Some(sid) = session {
                state.logs.push(&app2, &sid, "── process exited ──", false);
                state.logs.mark_ended(&app2, &sid);
            }
            let _ = crate::session::remove(&mid);
            if let Some(project) = &exit_project {
                state.timeline.record(
                    project,
                    Some(&exit_name),
                    "stop",
                    "info",
                    &format!("Process group {pid} exited."),
                );
            }
            let _ = app2.emit("managed-exited", &mid);
            state.request_scan();
        })
        .map_err(|e| e.to_string())?;

    state.request_scan();
    Ok(session)
}

/// Stop then start. Works for processes with a known start command.
pub fn restart_service(
    app: &AppHandle,
    pid: Option<i32>,
    project_path: Option<String>,
    service_name: String,
    confirmed: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let snapshot = state.snapshot_clone();
    let svc = pid
        .and_then(|p| find_service_by_pid(&snapshot, p))
        .or_else(|| {
            project_path.as_ref().and_then(|pp| {
                snapshot
                    .projects
                    .iter()
                    .find(|p| &p.path == pp)
                    .and_then(|p| p.services.iter().find(|s| s.name == service_name).cloned())
            })
        })
        .ok_or_else(|| "service not found".to_string())?;

    let command = svc.start_command.clone().ok_or_else(|| {
        "no start command known — stop/start manually or set an override".to_string()
    })?;
    let dir = svc.cwd.clone().unwrap_or_else(|| {
        svc.project_path
            .clone()
            .unwrap_or_else(crate::util::home_dir)
    });
    let name = svc.name.clone();
    let project = svc.project_path.clone();

    // A managed service is gone only when its whole group is.
    let old_pid = svc.pid.unwrap_or(0);
    let old_group = {
        let pgid = procs::pgid_of(old_pid);
        managed_pgids(&state).contains(&pgid).then_some(pgid)
    };
    if let Some(p) = svc.pid {
        // Same safety gate as Stop: restarting kills the process too.
        stop_pid(app, p, false, confirmed)?;
    }

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        // Wait for the old process (and its ports) to disappear. Stop sends
        // SIGKILL after 5 s, so give that a moment to land as well.
        let still_running = || procs::alive(old_pid) || old_group.is_some_and(procs::group_alive);
        for _ in 0..32 {
            if !still_running() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if still_running() {
            let _ = app2.emit(
                "toast",
                format!("Restart cancelled: pid {old_pid} is still running"),
            );
            return;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        if let Err(e) = spawn_managed(&app2, &command, &dir, &name, project, None) {
            let _ = app2.emit("toast", format!("Restart failed: {e}"));
        }
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// docker / compose
// ---------------------------------------------------------------------------

pub fn docker_action(app: &AppHandle, id: &str, action: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let snapshot = state.snapshot_clone();
    let container = snapshot
        .projects
        .iter()
        .flat_map(|p| p.containers.iter())
        .chain(snapshot.unlinked_containers.iter())
        .find(|c| c.id == id || c.id.starts_with(id))
        .ok_or_else(|| "unknown container".to_string())?;
    state.suppress(&format!("c|{}", container.name), 40);
    if let Some(cp) = &container.compose_project {
        state.suppress(&format!("cp|{cp}"), 40);
    }

    let id = container.id.clone();
    let action = action.to_string();
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let r = crate::scan::docker::container_action(&id, &action);
        let state = app2.state::<AppState>();
        if let Err(e) = &r {
            let _ = app2.emit("toast", format!("Docker {action} failed: {e}"));
        }
        state.request_scan();
    });
    Ok(())
}

/// `docker compose up -d` / `down` for a project, output captured to a log
/// session so the user can watch progress.
pub fn compose_action(app: &AppHandle, project_path: &str, action: &str) -> Result<String, String> {
    let state = app.state::<AppState>();
    let snapshot = state.snapshot_clone();
    let project = snapshot
        .projects
        .iter()
        .find(|p| p.path == project_path)
        .ok_or_else(|| "unknown project".to_string())?;
    if !project.has_compose {
        return Err("project has no compose file".into());
    }
    let cmd = match action {
        "up" => "docker compose up -d",
        "down" => "docker compose down",
        "restart" => "docker compose restart",
        _ => return Err(format!("unsupported compose action: {action}")),
    };
    // Suppress container notifications for everything in this project.
    let dir_name = Path::new(project_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    state.suppress(&format!("cp|{dir_name}"), 60);
    for c in &project.containers {
        state.suppress(&format!("c|{}", c.name), 60);
        if let Some(cp) = &c.compose_project {
            state.suppress(&format!("cp|{cp}"), 60);
        }
    }
    spawn_managed(
        app,
        cmd,
        project_path,
        &format!("compose {action}"),
        Some(project_path.into()),
        None,
    )
}

// ---------------------------------------------------------------------------
// open in …
// ---------------------------------------------------------------------------

pub fn open_path(app: &AppHandle, path: &str, target: &str) -> Result<(), String> {
    if !Path::new(path).exists() {
        return Err(format!("path does not exist: {path}"));
    }
    let state = app.state::<AppState>();
    let cfg = state.config_clone();
    let out = match target {
        "terminal" => run_cmd(
            "open",
            &["-a", &cfg.terminal_app, path],
            Duration::from_secs(6),
        ),
        "editor" => run_cmd(
            "open",
            &["-a", &cfg.editor_app, path],
            Duration::from_secs(6),
        ),
        "finder" => run_cmd("open", &[path], Duration::from_secs(6)),
        _ => return Err(format!("unknown open target: {target}")),
    }
    .map_err(|e| e.to_string())?;
    if !out.ok() {
        return Err(format!(
            "open failed: {}",
            out.stderr.lines().next().unwrap_or("app not found?")
        ));
    }
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    if !is_loopback_url(url) {
        return Err("only exact localhost/127.0.0.1/[::1] HTTP(S) URLs can be opened".into());
    }
    let out = run_cmd("open", &[url], Duration::from_secs(6)).map_err(|e| e.to_string())?;
    if !out.ok() {
        return Err("open failed".into());
    }
    Ok(())
}

pub(crate) fn is_loopback_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if authority.starts_with('[') {
        return authority
            .strip_prefix("[::1]")
            .map(|tail| {
                tail.is_empty()
                    || tail.strip_prefix(':').is_some_and(|port| {
                        !port.is_empty() && port.chars().all(|c| c.is_ascii_digit())
                    })
            })
            .unwrap_or(false);
    }
    let mut parts = authority.split(':');
    let host = parts.next().unwrap_or_default();
    let port = parts.next();
    if parts.next().is_some() || !matches!(host, "localhost" | "127.0.0.1") {
        return false;
    }
    port.is_none_or(|value| !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()))
}

// ---------------------------------------------------------------------------
// shutdown
// ---------------------------------------------------------------------------

/// Terminate every process we spawned (predictable quit semantics: externally
/// started processes are never touched).
pub fn shutdown_managed(state: &AppState) {
    let children: Vec<ManagedChild> = {
        let managed = state.managed.lock().expect("managed lock");
        managed
            .values()
            .filter(|child| !child.recovered && !child.read_only)
            .cloned()
            .collect()
    };
    for c in &children {
        unsafe {
            libc::killpg(c.pgid, libc::SIGTERM);
        }
    }
    if !children.is_empty() {
        std::thread::sleep(Duration::from_millis(1200));
        for c in &children {
            if procs::group_alive(c.pgid) {
                unsafe {
                    libc::killpg(c.pgid, libc::SIGKILL);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_loopback_url, is_same_process, may_signal_group, StopTarget};
    use crate::scan::procs;
    use std::time::Duration;

    #[test]
    fn loopback_url_validation_is_exact() {
        assert!(is_loopback_url("http://localhost:5173/docs"));
        assert!(is_loopback_url("https://127.0.0.1/"));
        assert!(is_loopback_url("http://[::1]:8080/"));
        assert!(!is_loopback_url("http://localhost.evil.test/"));
        assert!(!is_loopback_url("http://127.0.0.1.evil/"));
        assert!(!is_loopback_url("http://user@localhost/"));
        assert!(!is_loopback_url("file:///tmp/index.html"));
    }

    #[test]
    fn group_is_signalled_only_for_leaders_and_our_own_groups() {
        assert!(may_signal_group(200, 200, 50, &[]));
        assert!(may_signal_group(201, 200, 50, &[200]));
        assert!(!may_signal_group(201, 200, 50, &[]));
        assert!(!may_signal_group(201, 200, 50, &[300]));
        assert!(!may_signal_group(50, 50, 50, &[50]));
        assert!(!may_signal_group(201, 0, 50, &[]));
        assert!(!may_signal_group(201, 1, 50, &[1]));
    }

    #[test]
    fn a_reused_or_unknown_pid_is_not_the_same_process() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let started = procs::started_sec(pid);
        assert!(started.is_some());
        assert!(is_same_process(started, procs::started_sec(pid)));
        assert!(!is_same_process(
            started.map(|t| t - 1),
            procs::started_sec(pid)
        ));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!is_same_process(started, procs::started_sec(pid)));
        assert!(!is_same_process(None, None));
    }

    fn signal_tree(pid: i32, sig: i32, managed: &[i32]) -> Result<(), String> {
        StopTarget::of(pid, managed).signal(sig)
    }

    #[test]
    fn a_member_that_outlives_its_leader_is_still_stopped() {
        use std::os::unix::process::CommandExt;
        // The shell obeys SIGTERM; the child it left behind ignores it.
        let mut leader = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "/bin/sh -c 'trap \"\" TERM; while :; do sleep 1; done' & wait",
            ])
            .process_group(0)
            .spawn()
            .unwrap();
        let group = leader.id() as i32;
        std::thread::sleep(Duration::from_millis(200));
        let target = StopTarget::of(group, &[]);
        target.signal(libc::SIGTERM).unwrap();
        leader.wait().unwrap();
        assert!(!procs::alive(group));
        assert!(target.survives(), "the child went unnoticed");

        // The same number with another start time is somebody else's group.
        let other = StopTarget {
            started: target.started.map(|t| t - 1),
            ..StopTarget::of(std::process::id() as i32, &[])
        };
        assert!(!other.survives());

        target.signal(libc::SIGKILL).unwrap();
        for _ in 0..50 {
            if !target.survives() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the group is still there");
    }

    #[test]
    fn stopping_a_group_member_spares_its_neighbours() {
        use std::os::unix::process::CommandExt;
        // The leader stands in for a script that started two servers.
        let mut leader = std::process::Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let group = leader.id() as i32;
        let mut member = std::process::Command::new("/bin/sleep")
            .arg("30")
            .process_group(group)
            .spawn()
            .unwrap();
        let member_pid = member.id() as i32;
        assert_eq!(procs::pgid_of(member_pid), group);

        signal_tree(member_pid, libc::SIGTERM, &[]).unwrap();
        member.wait().unwrap();
        assert!(leader.try_wait().unwrap().is_none(), "neighbour was killed");

        signal_tree(group, libc::SIGTERM, &[]).unwrap();
        leader.wait().unwrap();
    }

    #[test]
    fn preset_process_scenarios_success_failure_cancel_force() {
        use std::os::unix::process::CommandExt;
        let success = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .status()
            .unwrap();
        let failure = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 7"])
            .status()
            .unwrap();
        assert!(success.success());
        assert_eq!(failure.code(), Some(7));

        let mut cancelled = std::process::Command::new("/bin/sleep")
            .arg("5")
            .process_group(0)
            .spawn()
            .unwrap();
        let cancelled_pid = cancelled.id() as i32;
        signal_tree(cancelled_pid, libc::SIGTERM, &[]).unwrap();
        let _ = cancelled.wait();
        assert!(!procs::group_alive(cancelled_pid));

        let mut forced = std::process::Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; while :; do sleep 1; done"])
            .process_group(0)
            .spawn()
            .unwrap();
        let forced_pid = forced.id() as i32;
        std::thread::sleep(Duration::from_millis(50));
        signal_tree(forced_pid, libc::SIGTERM, &[]).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(procs::group_alive(forced_pid));
        signal_tree(forced_pid, libc::SIGKILL, &[]).unwrap();
        let _ = forced.wait();
        assert!(!procs::group_alive(forced_pid));
    }
}
