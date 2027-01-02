//! Monitor orchestrator: the background loop that scans ports, processes,
//! Docker, git and health on independent cadences, assembles snapshots,
//! emits them to the UI only when something changed, and feeds the notifier.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::models::{GitInfo, Health, HealthLevel, Service, ServiceKind, Snapshot};
use crate::notify::Notifier;
use crate::scan::docker::{self, ContainerStats, DockerState};
use crate::scan::link::{self, LinkInput};
use crate::scan::ports::{self, Listener};
use crate::scan::procs::{self, ProcScanner};
use crate::scan::projects::{self, ProjectStatic};
use crate::scan::{git, health};
use crate::state::AppState;
use crate::util::now_ms;

const DOCKER_REPROBE_MS: u64 = 30_000;
/// With the panel hidden only the tray count, alerts and the desktop widget
/// need data, and none of them needs it every few seconds.
const HIDDEN_POLL_FACTOR: u64 = 3;
const HIDDEN_POLL_MAX_MS: u64 = 15_000;
/// Opening the panel refreshes git info older than this.
const GIT_FRESH_MS: u64 = 10_000;
const GIT_PARALLEL: usize = 8;
/// Probes between HTTP retries on a port that accepted but never spoke HTTP.
const HTTP_RETRY_PROBES: u32 = 20;

/// What we remember about one service between health probes.
#[derive(Debug, Clone)]
struct HealthTrack {
    pid: Option<i32>,
    checked_at: u64,
    health: Health,
    /// The peer has answered HTTP at least once.
    speaks_http: bool,
    /// Plain TCP probes left before HTTP is tried again.
    http_retry_in: u32,
    page: PageSearch,
}

/// Which port has a web page. Asked until one is found, less and less often:
/// a dev server may need a while, and an API never has one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PageSearch {
    port: Option<u16>,
    /// Probes left before it is asked again.
    retry_in: u32,
    /// How many to skip after the next miss.
    pause: u32,
}

impl PageSearch {
    fn due(&self) -> bool {
        self.port.is_none() && self.retry_in == 0
    }

    /// `asked` is `None` when this probe did not ask.
    fn next(self, asked: Option<Option<u16>>) -> Self {
        match asked {
            None => Self {
                retry_in: self.retry_in.saturating_sub(1),
                ..self
            },
            Some(Some(port)) => Self {
                port: Some(port),
                ..Self::default()
            },
            Some(None) => Self {
                port: None,
                retry_in: self.pause,
                pause: (self.pause * 2 + 1).min(HTTP_RETRY_PROBES),
            },
        }
    }
}

struct Core {
    procs: ProcScanner,
    /// Last successful port scan, reused while a scan fails.
    listeners: Vec<Listener>,
    /// Start time of each listening process at that scan.
    listener_started: HashMap<i32, u64>,
    docker: DockerState,
    docker_checked_at: u64,
    stats: HashMap<String, ContainerStats>,
    stats_at: u64,
    git_cache: HashMap<String, (GitInfo, u64)>,
    discovery: Vec<ProjectStatic>,
    discovery_errors: Vec<String>,
    discovered_at: u64,
    notifier: Notifier,
    last_hash: u64,
    seq: u64,
    last_tick_ms: u64,
    /// Wait that was in force after the last tick.
    last_interval_ms: u64,
    last_tray: String,
    /// Service id -> last health probe.
    health: HashMap<String, HealthTrack>,
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(run(app));
}

async fn run(app: AppHandle) {
    let mut core = Core {
        procs: ProcScanner::new(),
        listeners: Vec::new(),
        listener_started: HashMap::new(),
        docker: DockerState::default(),
        docker_checked_at: 0,
        stats: HashMap::new(),
        stats_at: 0,
        git_cache: HashMap::new(),
        discovery: Vec::new(),
        discovery_errors: Vec::new(),
        discovered_at: 0,
        notifier: Notifier::default(),
        last_hash: 0,
        seq: 0,
        last_tick_ms: 0,
        last_interval_ms: 0,
        last_tray: String::from("\u{0}"), // force first tray update
        health: HashMap::new(),
    };

    loop {
        let state = app.state::<AppState>();
        if state.is_paused() {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(800)) => {},
                _ = state.scan_trigger.notified() => {},
            }
            continue;
        }
        let cfg = state.config_clone();
        let t0 = Instant::now();
        let now = now_ms();
        // Sleep/wake or long stall → resync cycle (no "stopped" alerts).
        let resync = core.last_tick_ms > 0
            && now.saturating_sub(core.last_tick_ms) > core.last_interval_ms * 3 + 2000;

        tick(&app, &mut core, &cfg, now, resync).await;

        core.last_tick_ms = now;
        core.last_interval_ms = poll_interval_ms(cfg.poll_interval_ms, panel_visible(&app));
        let state = app.state::<AppState>();
        let budget = Duration::from_millis(core.last_interval_ms).saturating_sub(t0.elapsed());
        tokio::select! {
            _ = tokio::time::sleep(budget) => {},
            _ = state.scan_trigger.notified() => {
                // Debounce bursts of triggers (e.g. stop + escalate).
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        }
    }
}

/// A failed scan says nothing about the ports. Keep the last known listeners
/// whose process is still the same one, so nothing is reported as stopped by
/// mistake and no port moves to a process that got the same number.
fn settle_listeners(
    last: &mut Vec<Listener>,
    scanned: Result<Vec<Listener>, String>,
    is_same: impl Fn(i32) -> bool,
    errors: &mut Vec<String>,
) -> Vec<Listener> {
    match scanned {
        Ok(listeners) => *last = listeners,
        Err(e) => {
            errors.push(e);
            last.retain(|l| is_same(l.pid));
        }
    }
    last.clone()
}

/// `known` is unknown for processes of other users, and then stays so.
fn still_listening(known: Option<u64>, current: Option<u64>, exists: bool) -> bool {
    match known {
        Some(_) => known == current,
        None => exists && current.is_none(),
    }
}

fn panel_visible(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|win| win.is_visible().ok())
        .unwrap_or(true)
}

fn poll_interval_ms(configured: u64, visible: bool) -> u64 {
    if visible {
        configured
    } else {
        configured.max((configured * HIDDEN_POLL_FACTOR).min(HIDDEN_POLL_MAX_MS))
    }
}

async fn tick(
    app: &AppHandle,
    core: &mut Core,
    cfg: &crate::models::AppConfig,
    now: u64,
    resync: bool,
) {
    let state = app.state::<AppState>();
    let mut errors: Vec<String> = state.startup_notice.iter().cloned().collect();

    // ---- 1. project discovery (slow cadence) ----
    let discovery_due = core.discovered_at == 0
        || now.saturating_sub(core.discovered_at) > cfg.discovery_interval_ms
        || state.discovery_trigger.swap(false, Ordering::Relaxed);
    if discovery_due {
        let roots = cfg.roots.clone();
        if let Ok(res) =
            tauri::async_runtime::spawn_blocking(move || projects::discover(&roots)).await
        {
            core.discovery = res.projects;
            core.discovery_errors = res.errors;
            core.discovered_at = now;
        }
    }
    errors.extend(core.discovery_errors.iter().cloned());

    // ---- 2. listening ports ----
    let scanned = match tauri::async_runtime::spawn_blocking(ports::scan).await {
        Ok(result) => result,
        Err(e) => Err(format!("port scan task failed: {e}")),
    };
    let scan_ok = scanned.is_ok();
    let known = &core.listener_started;
    let is_same = |pid: i32| {
        still_listening(
            known.get(&pid).copied(),
            procs::started_sec(pid),
            procs::exists(pid),
        )
    };
    let listeners = settle_listeners(&mut core.listeners, scanned, is_same, &mut errors);

    // ---- 3. process enrichment (only pids that matter) ----
    let managed_views = state.managed_views();
    let mut pids: Vec<i32> = listeners.iter().map(|l| l.pid).collect();
    pids.extend(managed_views.iter().map(|m| m.pid));
    pids.sort_unstable();
    pids.dedup();
    let procs_map = core.procs.refresh(&pids);
    if scan_ok {
        core.listener_started = listeners
            .iter()
            .filter_map(|l| Some((l.pid, procs_map.get(&l.pid)?.started_sec)))
            .filter(|&(_, started)| started > 0)
            .collect();
    }

    // ---- 4. docker (own cadence, cheap when daemon is down) ----
    let docker_due = if core.docker.available {
        now.saturating_sub(core.docker_checked_at) >= cfg.docker_interval_ms
    } else {
        core.docker_checked_at == 0
            || now.saturating_sub(core.docker_checked_at) >= DOCKER_REPROBE_MS
    };
    if docker_due {
        core.docker_checked_at = now;
        let refreshed = tauri::async_runtime::spawn_blocking(|| {
            let mut st = docker::probe();
            if st.available {
                match docker::list_containers() {
                    Ok(cs) => st.containers = cs,
                    Err(e) => {
                        st.available = false;
                        st.reason = Some(e);
                    }
                }
            }
            st
        })
        .await;
        if let Ok(st) = refreshed {
            core.docker = st;
        }
        // stats on a slower cadence, only when containers run
        let any_running = core.docker.containers.iter().any(|c| c.state == "running");
        if core.docker.available
            && any_running
            && now.saturating_sub(core.stats_at) >= cfg.docker_stats_interval_ms
        {
            core.stats_at = now;
            if let Ok(Ok(stats)) = tauri::async_runtime::spawn_blocking(docker::sample_stats).await
            {
                core.stats = stats;
            }
        }
    }
    // merge stats into container list
    let mut docker_state = core.docker.clone();
    for c in docker_state.containers.iter_mut() {
        let key = docker_state_stats_key(&core.stats, &c.id);
        if let Some(st) = key {
            c.cpu = st.cpu.map(|v| (v * 10.0).round() / 10.0);
            c.mem_bytes = st.mem_bytes.map(round_mem);
            c.mem_limit_bytes = st.mem_limit_bytes;
        }
        // running_for changes every minute; quantize display server-side to
        // keep snapshots stable (UI recomputes from status_text rarely).
        c.running_for = None;
    }

    // ---- 5. git (active projects fast lane, idle slow lane) ----
    let force_git = state.git_trigger.swap(false, Ordering::Relaxed);
    let active_paths: HashSet<String> = {
        let snap = state.snapshot_clone();
        snap.projects
            .iter()
            .filter(|p| p.active)
            .map(|p| p.path.clone())
            .collect()
    };
    let mut due_git: Vec<String> = Vec::new();
    for p in &core.discovery {
        if !p.has_git {
            continue;
        }
        let interval = if active_paths.contains(&p.path) {
            cfg.git_interval_ms
        } else {
            cfg.git_interval_ms * 6
        };
        let due = match core.git_cache.get(&p.path) {
            Some((_, at)) => {
                let age = now.saturating_sub(*at);
                age > interval || (force_git && age > GIT_FRESH_MS)
            }
            None => true,
        };
        if due {
            due_git.push(p.path.clone());
        }
        if due_git.len() >= 6 && !force_git {
            break;
        }
    }
    for batch in due_git.chunks(GIT_PARALLEL) {
        let handles: Vec<_> = batch
            .iter()
            .cloned()
            .map(|path| {
                tauri::async_runtime::spawn_blocking(move || {
                    let info = git::collect(&path);
                    (path, info)
                })
            })
            .collect();
        for h in handles {
            if let Ok((path, info)) = h.await {
                match info {
                    Some(g) => {
                        core.git_cache.insert(path, (g, now));
                    }
                    None => {
                        core.git_cache.remove(&path);
                    }
                }
            }
        }
    }
    let discovery_paths: HashSet<&str> = core.discovery.iter().map(|p| p.path.as_str()).collect();
    core.git_cache
        .retain(|k, _| discovery_paths.contains(k.as_str()));
    let git_map: HashMap<String, GitInfo> = core
        .git_cache
        .iter()
        .map(|(k, (g, _))| (k.clone(), g.clone()))
        .collect();

    // ---- 6. assemble ----
    let mut snap = link::assemble(LinkInput {
        listeners: &listeners,
        procs: &procs_map,
        docker: &docker_state,
        projects: &core.discovery,
        git: &git_map,
        config: cfg,
        managed: &managed_views,
        self_pid: std::process::id() as i32,
        errors,
    });

    // ---- 7. health checks (parallel, bounded by service count) ----
    run_health_checks(&mut snap, cfg, now, &mut core.health).await;

    snap.scan_ms = now_ms().saturating_sub(now);

    // ---- 8. project timeline transitions (bounded and non-blocking) ----
    let previous_snapshot = state.snapshot_clone();
    state.timeline.observe_snapshot(&previous_snapshot, &snap);

    // ---- 9. notify (every tick, before dedup-emit) ----
    core.notifier
        .process(app, &state, &cfg.notifications, &snap, resync);

    // ---- 9. emit only on change ----
    let hash = {
        // seq/scan_ms/generated_at are volatile — hash the rest.
        let mut probe = snap.clone();
        probe.seq = 0;
        probe.generated_at_ms = 0;
        probe.scan_ms = 0;
        let json = serde_json::to_string(&probe).unwrap_or_default();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        json.hash(&mut h);
        h.finish()
    };
    if hash != core.last_hash {
        core.last_hash = hash;
        core.seq += 1;
        snap.seq = core.seq;
        *state.snapshot.lock().expect("snapshot lock") = snap.clone();
        let _ = app.emit("snapshot", &snap);
        update_tray(app, core, &snap);
    } else {
        // Keep the stored snapshot fresh for control validation.
        snap.seq = core.seq;
        *state.snapshot.lock().expect("snapshot lock") = snap;
    }
}

fn docker_state_stats_key<'a>(
    stats: &'a HashMap<String, ContainerStats>,
    id: &str,
) -> Option<&'a ContainerStats> {
    stats.get(id).or_else(|| {
        // `docker stats` reports short ids; `docker ps --no-trunc` long ones.
        stats
            .iter()
            .find(|(k, _)| id.starts_with(k.as_str()) || k.starts_with(id))
            .map(|(_, v)| v)
    })
}

fn round_mem(bytes: u64) -> u64 {
    const MB: u64 = 1024 * 1024;
    ((bytes + MB / 2) / MB) * MB
}

/// TCP + HTTP probes for every running service with a port.
/// Protocol selection: per-service config > auto (is_http flag) > TCP-only default.
/// Implements exponential backoff on repeated failures; a service that is not
/// due keeps its last result.
async fn run_health_checks(
    snap: &mut Snapshot,
    cfg: &crate::models::AppConfig,
    now: u64,
    tracks: &mut HashMap<String, HealthTrack>,
) {
    struct Check {
        id: String,
        pid: Option<i32>,
        port: u16,
        method: &'static str,
        /// HTTP was guessed, not asked for by the user.
        guessed_http: bool,
        http_method: String,
        http_path: String,
        expected_status: Vec<u16>,
        /// Look for a web page on these ports.
        page_ports: Vec<u16>,
    }
    let mut checks: Vec<Check> = Vec::new();
    // HTTP is switched off for these, so whether there is a page is not known.
    let mut unasked: HashSet<String> = HashSet::new();
    for s in process_services(snap) {
        let Some(port) = s.first_port() else { continue };

        // Resolve health check config from project overrides
        let mut method = "auto".to_string();
        let mut http_method = "GET".to_string();
        let mut http_path = "/".to_string();
        let mut expected_status: Vec<u16> = Vec::new();
        let mut service_interval_ms: u64 = 0;

        if let Some(project_path) = &s.project_path {
            if let Some(ov) = cfg.project_overrides.get(project_path) {
                if let Some(hc) = ov.health_checks.get(&s.name) {
                    if !hc.method.is_empty() {
                        method = hc.method.clone();
                    }
                    if !hc.path.is_empty() {
                        http_path = hc.path.clone();
                    }
                    if !hc.http_method.is_empty() {
                        http_method = hc.http_method.clone();
                    }
                    expected_status = hc.expected_status.clone();
                    service_interval_ms = hc.interval_ms;
                }
                // Legacy health_url override (backward compat)
                if method == "auto" || method == "http" {
                    if let Some(url) = &ov.health_url {
                        if !url.is_empty() {
                            method = "http".to_string();
                            http_path = url.clone();
                        }
                    }
                }
            }
        }

        let web = s.is_http || method == "http";
        let may_ask = cfg.http_health && !matches!(method.as_str(), "tcp" | "none");
        if web && !may_ask {
            unasked.insert(s.id.clone());
        }

        // A new pid is a new service: forget what the old process did.
        let track = tracks.get(&s.id).filter(|t| t.pid == s.pid);
        if let Some(t) = track {
            let base = if service_interval_ms > 0 {
                service_interval_ms
            } else {
                cfg.poll_interval_ms
            };
            let backoff = health::backoff_multiplier(t.health.consecutive_failures) as u64;
            if now.saturating_sub(t.checked_at) < base * backoff {
                continue;
            }
        }

        let guessing = !matches!(method.as_str(), "http" | "tcp" | "none");
        let try_http = s.is_http && cfg.http_health && track.is_none_or(|t| t.http_retry_in == 0);
        let resolved = health::resolve_method(&method, try_http);
        checks.push(Check {
            id: s.id.clone(),
            pid: s.pid,
            port,
            method: resolved,
            guessed_http: guessing && resolved == "http",
            http_method,
            http_path,
            expected_status,
            page_ports: if web && may_ask && track.is_none_or(|t| t.page.due()) {
                s.ports.clone()
            } else {
                Vec::new()
            },
        });
    }
    let handles: Vec<_> = checks
        .into_iter()
        .map(|c| {
            tauri::async_runtime::spawn_blocking(move || {
                let result = health::check_service(
                    c.port,
                    c.method,
                    &c.http_method,
                    &c.http_path,
                    &c.expected_status,
                );
                let page = (result.tcp_ok && !c.page_ports.is_empty())
                    .then(|| health::page_port(&c.page_ports));
                (c.id, c.pid, c.guessed_http, result, page)
            })
        })
        .collect();
    for h in handles {
        if let Ok((id, pid, guessed_http, result, page)) = h.await {
            let prev = tracks.remove(&id).filter(|t| t.pid == pid);
            let page = prev.as_ref().map(|t| t.page).unwrap_or_default().next(page);
            let mut track = settle(prev, pid, guessed_http, result, now);
            track.health.page_port = page.port;
            track.page = page;
            tracks.insert(id, track);
        }
    }

    let mut active_ids: HashSet<String> = HashSet::new();
    for s in process_services_mut(snap) {
        if let Some(t) = tracks.get(&s.id).filter(|t| t.pid == s.pid) {
            s.health = t.health.clone();
        }
        if unasked.contains(&s.id) {
            s.health.page_port = s.first_port();
        }
        active_ids.insert(s.id.clone());
    }
    tracks.retain(|id, _| active_ids.contains(id));
}

fn process_services(snap: &Snapshot) -> impl Iterator<Item = &Service> {
    snap.projects
        .iter()
        .flat_map(|p| p.services.iter())
        .chain(snap.orphan_services.iter())
        .filter(|s| s.kind == ServiceKind::Process)
}

fn process_services_mut(snap: &mut Snapshot) -> impl Iterator<Item = &mut Service> {
    snap.projects
        .iter_mut()
        .flat_map(|p| p.services.iter_mut())
        .chain(snap.orphan_services.iter_mut())
        .filter(|s| s.kind == ServiceKind::Process)
}

/// Fold one probe result into what we know about the service.
fn settle(
    prev: Option<HealthTrack>,
    pid: Option<i32>,
    guessed_http: bool,
    mut result: health::HealthResult,
    now: u64,
) -> HealthTrack {
    let speaks_http = result.http_status.is_some() || prev.as_ref().is_some_and(|t| t.speaks_http);
    let mut http_retry_in = prev
        .as_ref()
        .map_or(0, |t| t.http_retry_in.saturating_sub(1));
    if guessed_http && result.tcp_ok && !speaks_http {
        // The port works and we only assumed HTTP, so silence is no fault.
        // A slow starter may still turn out to be a web server: retry later.
        result.failure_reason = None;
        result.method_used = "tcp";
        http_retry_in = HTTP_RETRY_PROBES;
    }
    let failed = result.failure_reason.is_some();
    let level = if !result.tcp_ok {
        HealthLevel::Down
    } else if failed {
        HealthLevel::Warn
    } else {
        HealthLevel::Ok
    };
    let failures = prev.map_or(0, |t| t.health.consecutive_failures);
    HealthTrack {
        pid,
        checked_at: now,
        health: Health {
            tcp: Some(result.tcp_ok),
            http_status: result.http_status,
            level: Some(level),
            detail: result.failure_reason,
            consecutive_failures: if failed {
                failures.saturating_add(1)
            } else {
                0
            },
            check_method: Some(result.method_used.to_string()),
            page_port: None,
        },
        speaks_http,
        http_retry_in,
        page: PageSearch::default(),
    }
}

fn update_tray(app: &AppHandle, core: &mut Core, snap: &Snapshot) {
    let n = snap.totals.running_services + snap.totals.running_containers;
    let title = if n == 0 {
        String::new()
    } else {
        format!(" {n}")
    };
    let tooltip = format!(
        "Dev Cockpit — {} services · {} containers · {} ports{}",
        snap.totals.running_services,
        snap.totals.running_containers,
        snap.totals.listening_ports,
        if snap.conflicts.is_empty() {
            String::new()
        } else {
            format!(" · {} conflict(s)", snap.conflicts.len())
        }
    );
    let shown = format!("{title}\n{tooltip}");
    if core.last_tray != shown {
        core.last_tray = shown;
        if let Some(tray) = app.tray_by_id("main-tray") {
            let _ = tray.set_title(Some(title.as_str()));
            let _ = tray.set_tooltip(Some(tooltip.as_str()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_port_scan_keeps_live_listeners() {
        let listener = |pid, port| Listener {
            pid,
            process: "node".into(),
            addr: format!("*:{port}"),
            port,
            ipv6: false,
            loopback: false,
        };
        let mut last = Vec::new();
        let mut errors = Vec::new();
        let first = vec![listener(10, 3000), listener(11, 4000)];
        settle_listeners(&mut last, Ok(first), |_| true, &mut errors);
        assert!(errors.is_empty());

        // 11 exited while lsof kept timing out: only 10 is still listed.
        let failed = || Err("lsof timed out".to_string());
        let kept = settle_listeners(&mut last, failed(), |pid| pid == 10, &mut errors);
        assert_eq!(kept, vec![listener(10, 3000)]);
        assert_eq!(errors, ["lsof timed out"]);

        // A successful empty scan really means that nothing listens.
        let empty = settle_listeners(&mut last, Ok(Vec::new()), |_| true, &mut errors);
        assert!(empty.is_empty());
    }

    #[test]
    fn a_reused_pid_does_not_inherit_a_port() {
        assert!(still_listening(Some(100), Some(100), true));
        assert!(!still_listening(Some(100), Some(160), true));
        assert!(!still_listening(Some(100), None, true));
        assert!(still_listening(None, None, true));
        assert!(!still_listening(None, None, false));
        assert!(!still_listening(None, Some(160), true));
    }

    fn probe(tcp_ok: bool, status: Option<u16>, reason: Option<&str>) -> health::HealthResult {
        health::HealthResult {
            tcp_ok,
            http_status: status,
            method_used: "http",
            failure_reason: reason.map(String::from),
        }
    }

    #[test]
    fn a_page_is_looked_for_less_and_less_often_and_then_kept() {
        let mut p = PageSearch::default();
        let mut asked = Vec::new();
        for probe in 0..60 {
            let ask = p.due();
            if ask {
                asked.push(probe);
            }
            p = p.next(ask.then_some(None));
        }
        assert_eq!(asked[..5], [0, 1, 3, 7, 15]);
        assert!(asked
            .windows(2)
            .all(|w| w[1] - w[0] <= HTTP_RETRY_PROBES as i32 + 1));
        let found = p.next(Some(Some(5173)));
        assert_eq!(found.port, Some(5173));
        assert!(!found.due());
        assert_eq!(found.next(None).port, Some(5173));
    }

    #[test]
    fn hidden_panel_polls_slower_within_bounds() {
        assert_eq!(poll_interval_ms(3000, true), 3000);
        assert_eq!(poll_interval_ms(3000, false), 9000);
        assert_eq!(poll_interval_ms(10_000, false), 15_000);
        assert_eq!(poll_interval_ms(60_000, false), 60_000);
    }

    #[test]
    fn silent_port_counts_as_tcp_when_http_was_a_guess() {
        let t = settle(None, Some(1), true, probe(true, None, Some("no HTTP")), 5);
        assert_eq!(t.health.level, Some(HealthLevel::Ok));
        assert_eq!(t.health.check_method.as_deref(), Some("tcp"));
        assert_eq!(t.http_retry_in, HTTP_RETRY_PROBES);
        // Each plain TCP probe brings the next HTTP attempt closer.
        let t = settle(Some(t), Some(1), false, probe(true, None, None), 6);
        assert_eq!(t.http_retry_in, HTTP_RETRY_PROBES - 1);
    }

    #[test]
    fn silence_is_a_warning_when_http_is_known_or_configured() {
        let web = settle(None, Some(1), true, probe(true, Some(200), None), 5);
        assert!(web.speaks_http);
        let hung = settle(Some(web), Some(1), true, probe(true, None, Some("x")), 6);
        assert_eq!(hung.health.level, Some(HealthLevel::Warn));
        assert_eq!(hung.health.consecutive_failures, 1);
        let configured = settle(None, Some(1), false, probe(true, None, Some("x")), 5);
        assert_eq!(configured.health.level, Some(HealthLevel::Warn));
    }

    #[test]
    fn failures_add_up_and_reset() {
        let one = settle(None, Some(1), true, probe(false, None, Some("x")), 5);
        assert_eq!(one.health.level, Some(HealthLevel::Down));
        let two = settle(Some(one), Some(1), true, probe(false, None, Some("x")), 6);
        assert_eq!(two.health.consecutive_failures, 2);
        let ok = settle(Some(two), Some(1), true, probe(true, Some(200), None), 7);
        assert_eq!(ok.health.consecutive_failures, 0);
    }
}
