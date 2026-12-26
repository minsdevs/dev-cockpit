//! Bounded project timeline and masked diagnostic bundles.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::config;
use crate::mask::mask_secrets;
use crate::models::{HealthLevel, Snapshot};
use crate::util::now_ms;

const MAX_EVENTS: usize = 5000;
const MAX_EVENT_CHARS: usize = 2000;
const MAX_DISK_BYTES: u64 = 5 * 1024 * 1024;
const MAX_DIAGNOSTIC_EVENTS: usize = 3000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub id: u64,
    pub at_ms: u64,
    pub project_path: String,
    pub service: Option<String>,
    pub kind: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticBundle {
    pub project_path: String,
    pub generated_at_ms: u64,
    pub events: Vec<TimelineEvent>,
    pub markdown: String,
    pub json: String,
    pub masked: bool,
}

#[derive(Clone)]
pub struct TimelineRegistry {
    inner: Arc<Mutex<VecDeque<TimelineEvent>>>,
    disk_tx: mpsc::SyncSender<TimelineEvent>,
}

impl Default for TimelineRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineRegistry {
    pub fn new() -> Self {
        Self::with_path(timeline_path())
    }

    /// Continue the history stored at `path` and append new events to it.
    fn with_path(path: PathBuf) -> Self {
        let mut history = VecDeque::with_capacity(512);
        history.extend(load_disk(&path));
        let (tx, rx) = mpsc::sync_channel::<TimelineEvent>(1024);
        std::thread::Builder::new()
            .name("timeline-writer".into())
            .spawn(move || {
                while let Ok(event) = rx.recv() {
                    let _ = append_disk(&path, &event);
                }
            })
            .expect("spawn timeline writer");
        Self {
            inner: Arc::new(Mutex::new(history)),
            disk_tx: tx,
        }
    }

    pub fn record(
        &self,
        project_path: &str,
        service: Option<&str>,
        kind: &str,
        level: &str,
        message: &str,
    ) {
        let event = TimelineEvent {
            id: now_ms().saturating_mul(1000).saturating_add(fastrand_id()),
            at_ms: now_ms(),
            project_path: project_path.into(),
            service: service.map(str::to_string),
            kind: kind.into(),
            level: level.into(),
            message: truncate(&mask_secrets(message)),
        };
        if let Ok(mut events) = self.inner.lock() {
            if events.len() >= MAX_EVENTS {
                events.pop_front();
            }
            events.push_back(event.clone());
        }
        let _ = self.disk_tx.try_send(event);
    }

    pub fn events(&self, project_path: &str, limit: usize) -> Vec<TimelineEvent> {
        let events = self.inner.lock().expect("timeline lock");
        events
            .iter()
            .rev()
            .filter(|e| e.project_path == project_path)
            .take(limit.clamp(1, MAX_EVENTS))
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    }

    pub fn observe_snapshot(&self, previous: &Snapshot, next: &Snapshot) {
        let old_health = health_map(previous);
        for project in &next.projects {
            for service in &project.services {
                let Some(level) = service.health.level else {
                    continue;
                };
                if old_health
                    .get(&(project.path.as_str(), service.name.as_str()))
                    .copied()
                    != Some(level)
                {
                    self.record(
                        &project.path,
                        Some(&service.name),
                        "health",
                        health_level(level),
                        service
                            .health
                            .detail
                            .as_deref()
                            .unwrap_or(health_level(level)),
                    );
                }
            }
        }
        for conflict in &next.conflicts {
            if !previous
                .conflicts
                .iter()
                .any(|old| old.port == conflict.port && old.entries == conflict.entries)
            {
                let projects: Vec<_> = conflict
                    .entries
                    .iter()
                    .filter_map(|entry| entry.project.as_deref())
                    .collect();
                for project in &next.projects {
                    if projects.iter().any(|name| *name == project.name) {
                        self.record(
                            &project.path,
                            None,
                            "port",
                            "warn",
                            &format!(
                                "Port {} conflict: {} owners",
                                conflict.port,
                                conflict.entries.len()
                            ),
                        );
                    }
                }
            }
        }
    }

    pub fn diagnostic(
        &self,
        project_path: &str,
        extra: Vec<TimelineEvent>,
    ) -> Result<DiagnosticBundle, String> {
        let mut events = self.events(project_path, 2000);
        events.extend(extra.into_iter().map(|mut event| {
            event.message = mask_secrets(&event.message);
            event
        }));
        events.sort_by_key(|event| (event.at_ms, event.id));
        // Keep the newest events: those are what a diagnosis is about.
        let excess = events.len().saturating_sub(MAX_DIAGNOSTIC_EVENTS);
        events.drain(..excess);
        let generated_at_ms = now_ms();
        let markdown = render_markdown(project_path, generated_at_ms, &events);
        let json = serde_json::to_string_pretty(&events).map_err(|e| e.to_string())?;
        Ok(DiagnosticBundle {
            project_path: project_path.into(),
            generated_at_ms,
            events,
            markdown,
            json,
            masked: true,
        })
    }
}

fn health_map(snapshot: &Snapshot) -> HashMap<(&str, &str), HealthLevel> {
    snapshot
        .projects
        .iter()
        .flat_map(|project| {
            project.services.iter().filter_map(move |service| {
                service
                    .health
                    .level
                    .map(|level| ((project.path.as_str(), service.name.as_str()), level))
            })
        })
        .collect()
}

fn health_level(level: HealthLevel) -> &'static str {
    match level {
        HealthLevel::Ok => "ok",
        HealthLevel::Warn => "warn",
        HealthLevel::Down => "down",
        HealthLevel::Unknown => "unknown",
    }
}

fn render_markdown(project: &str, generated: u64, events: &[TimelineEvent]) -> String {
    let mut out = format!("# Dev Cockpit diagnostic\n\n- Project: `{}`\n- Generated: {} ms since epoch\n- Secrets masked locally: yes\n\n| Time (ms) | Kind | Service | Level | Message |\n| ---: | --- | --- | --- | --- |\n", mask_secrets(project), generated);
    for event in events {
        let message = event.message.replace('|', "\\|").replace('\n', " ");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            event.at_ms,
            event.kind,
            event.service.as_deref().unwrap_or("-"),
            event.level,
            message
        ));
    }
    out
}

fn truncate(input: &str) -> String {
    input.chars().take(MAX_EVENT_CHARS).collect()
}
fn fastrand_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed) % 1000
}
fn timeline_path() -> PathBuf {
    config::config_dir().join("timeline.ndjson")
}

/// Read back the newest stored events. Lines that do not parse are skipped,
/// messages are masked again because older versions hid fewer secrets, and
/// repeats of an unchanged health state are dropped.
fn load_disk(path: &Path) -> Vec<TimelineEvent> {
    let Ok(raw) = fs::read(path) else {
        return Vec::new();
    };
    let mut last_health: HashMap<(String, Option<String>), String> = HashMap::new();
    let mut events: Vec<TimelineEvent> = raw
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<TimelineEvent>(line).ok())
        .filter(|event| {
            if event.kind != "health" {
                return true;
            }
            let key = (event.project_path.clone(), event.service.clone());
            last_health.insert(key, event.level.clone()).as_ref() != Some(&event.level)
        })
        .collect();
    let excess = events.len().saturating_sub(MAX_EVENTS);
    events.drain(..excess);
    for event in &mut events {
        event.message = mask_secrets(&event.message);
    }
    events
}

fn append_disk(path: &Path, event: &TimelineEvent) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if path
        .metadata()
        .map(|m| m.len() > MAX_DISK_BYTES)
        .unwrap_or(false)
    {
        rotate_disk(path)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut file, event).map_err(|e| e.to_string())?;
    file.write_all(b"\n").map_err(|e| e.to_string())
}

fn rotate_disk(path: &Path) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let keep = MAX_DISK_BYTES / 2;
    file.seek(SeekFrom::Start(len.saturating_sub(keep)))
        .map_err(|e| e.to_string())?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail).map_err(|e| e.to_string())?;
    if let Some(pos) = tail.iter().position(|b| *b == b'\n') {
        tail.drain(..=pos);
    }
    let tmp = path.with_extension("ndjson.tmp");
    fs::write(&tmp, tail).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: u64, kind: &str, level: &str, message: &str) -> TimelineEvent {
        TimelineEvent {
            id,
            at_ms: id,
            project_path: "/p".into(),
            service: Some("web".into()),
            kind: kind.into(),
            level: level.into(),
            message: message.into(),
        }
    }

    fn write(path: &Path, events: &[TimelineEvent]) {
        let body: String = events
            .iter()
            .map(|e| serde_json::to_string(e).unwrap() + "\n")
            .collect();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn restores_history_without_noise_or_old_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timeline.ndjson");
        write(
            &path,
            &[
                event(1, "health", "ok", "ok"),
                event(2, "health", "ok", "ok"),
                event(3, "start", "info", "TOKEN=abc123"),
                event(4, "health", "warn", "slow"),
                event(5, "health", "ok", "ok"),
            ],
        );
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"{broken\n")
            .unwrap();

        let registry = TimelineRegistry::with_path(path);
        let events = registry.events("/p", 100);
        let ids: Vec<u64> = events.iter().map(|e| e.id).collect();
        assert_eq!(ids, [1, 3, 4, 5]);
        assert!(!events[1].message.contains("abc123"));
    }

    #[test]
    fn missing_history_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let registry = TimelineRegistry::with_path(dir.path().join("none.ndjson"));
        assert!(registry.events("/p", 100).is_empty());
    }

    #[test]
    fn diagnostic_keeps_the_newest_events() {
        let dir = tempfile::tempdir().unwrap();
        let registry = TimelineRegistry::with_path(dir.path().join("t.ndjson"));
        let total = MAX_DIAGNOSTIC_EVENTS as u64 + 10;
        let extra = (1..=total).map(|i| event(i, "log", "info", "x")).collect();
        let bundle = registry.diagnostic("/p", extra).unwrap();
        assert_eq!(bundle.events.len(), MAX_DIAGNOSTIC_EVENTS);
        assert_eq!(bundle.events.last().unwrap().id, total);
        assert_eq!(bundle.events[0].id, 11);
    }

    #[test]
    fn health_is_recorded_only_when_it_changes() {
        let snapshot = |level: &str| Snapshot {
            projects: serde_json::from_value(serde_json::json!([{
                "path": "/p", "name": "p", "active": true, "frameworks": [],
                "containers": [], "ports": [], "hasCompose": false,
                "composeRunning": false,
                "services": [{
                    "id": "s", "kind": "process", "name": "web", "ports": [80],
                    "managed": false, "isHttp": true,
                    "health": { "level": level },
                }],
            }]))
            .unwrap(),
            ..Snapshot::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let registry = TimelineRegistry::with_path(dir.path().join("t.ndjson"));
        let (ok, down) = (snapshot("ok"), snapshot("down"));
        registry.observe_snapshot(&Snapshot::default(), &ok);
        registry.observe_snapshot(&ok, &ok);
        registry.observe_snapshot(&ok, &down);
        registry.observe_snapshot(&down, &down);
        let levels: Vec<String> = registry
            .events("/p", 100)
            .into_iter()
            .map(|e| e.level)
            .collect();
        assert_eq!(levels, ["ok", "down"]);
    }
}
