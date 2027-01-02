//! Which AI coding sessions work, wait for the user or are finished, for the
//! desktop widget. Reads the files the tools leave on this Mac; no contents
//! of a conversation leave this module.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::util::{home_dir, now_ms, run_cmd};

mod antigravity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    /// Needs an answer or a permission.
    Waiting,
    Failed,
    Working,
    /// Finished its last task.
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: String,
    /// "Claude" | "Codex" | "Antigravity"
    pub app: String,
    pub name: String,
    /// Empty when the app made the folder itself, for a chat without a project.
    pub folder: String,
    pub state: AgentState,
    /// When it entered this state, in seconds since 1970.
    pub since: f64,
    /// Whether a click can bring the session up.
    pub can_open: bool,
}

/// Links of the sessions offered last. Only these can be opened.
static LINKS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// What was read of each Codex session, so only new lines are read again.
static ROLLOUTS: Mutex<Option<HashMap<PathBuf, Rollout>>> = Mutex::new(None);
/// The same for the databases of Antigravity.
static ANTIGRAVITY: Mutex<Option<antigravity::Known>> = Mutex::new(None);

pub fn read() -> Vec<AgentSession> {
    let home = PathBuf::from(home_dir());
    let now = now_ms() as f64 / 1000.0;
    let mut found = claude_sessions(&home.join(".claude"));
    {
        let mut rollouts = ROLLOUTS.lock().unwrap_or_else(|e| e.into_inner());
        found.extend(codex_sessions(
            &home.join(".codex"),
            now,
            rollouts.get_or_insert_default(),
        ));
    }
    {
        let mut known = ANTIGRAVITY.lock().unwrap_or_else(|e| e.into_inner());
        found.extend(antigravity::sessions(
            &home.join(".gemini"),
            now,
            known.get_or_insert_default(),
        ));
    }
    let links = found
        .iter()
        .filter_map(|f| Some((f.session.id.clone(), f.link.clone()?)))
        .collect();
    *LINKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(links);
    found.into_iter().map(|f| f.session).collect()
}

pub fn open(id: &str) -> Result<(), String> {
    let link = LINKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|links| links.get(id).cloned())
        .ok_or("This session cannot be opened from here")?;
    match run_cmd("/usr/bin/open", &[&link], Duration::from_secs(10)) {
        Ok(out) if out.ok() => Ok(()),
        _ => Err("The session could not be opened".into()),
    }
}

struct Found {
    session: AgentSession,
    link: Option<String>,
}

impl Found {
    fn new(
        id: String,
        app: &str,
        name: Option<String>,
        cwd: &str,
        (state, since): (AgentState, f64),
        link: Option<String>,
    ) -> Self {
        let folder = folder(cwd);
        let name = name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .or_else(|| Some(folder.clone()).filter(|f| !f.is_empty()))
            .unwrap_or_else(|| "Untitled".into());
        Self {
            session: AgentSession {
                id,
                app: app.into(),
                name,
                folder,
                state,
                since,
                can_open: link.is_some(),
            },
            link,
        }
    }
}

fn folder(cwd: &str) -> String {
    let made_by_the_app =
        cwd.contains("/Claude/scratch-workspaces/") || cwd.contains("/Documents/Codex/");
    if made_by_the_app {
        return String::new();
    }
    Path::new(cwd)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Ids go into a link and into file names.
fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// ---------------------------------------------------------------- Claude Code

/// `~/.claude/sessions/<pid>.json`, kept by each running Claude Code. Times
/// are in milliseconds.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ClaudeFile {
    pid: i32,
    session_id: String,
    /// Set when the desktop app runs the session.
    host_session_id: Option<String>,
    name: Option<String>,
    cwd: String,
    started_at: f64,
    /// "busy" also while only its background agents work.
    status: String,
    status_updated_at: f64,
    /// Missing until the first message.
    prompted_at: Option<f64>,
}

/// `~/.claude/state/activity/<hash>.main.json`, written by an optional hook
/// that knows more than the status: whether it waits or failed.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Activity {
    phase: String,
    updated: f64,
}

fn claude_sessions(dir: &Path) -> Vec<Found> {
    let mut files: Vec<(bool, ClaudeFile)> = entries(&dir.join("sessions"))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| read_json::<ClaudeFile>(&p))
        .map(|f| (runs_since_before(f.pid, f.started_at / 1000.0), f))
        .collect();
    // After a crash the file of the old process stays beside the new one.
    files.sort_by(|(a_alive, a), (b_alive, b)| {
        (b_alive, b.status_updated_at)
            .partial_cmp(&(a_alive, a.status_updated_at))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen = Vec::new();
    files.retain(|(_, f)| {
        let new = !seen.contains(&f.session_id);
        seen.push(f.session_id.clone());
        new
    });

    let activity = dir.join("state/activity");
    // Thousands of files: only names are read, and only when a session works.
    let names: Vec<OsString> = if files.iter().any(|(_, f)| f.status == "busy") {
        entries(&activity).map(|e| e.file_name()).collect()
    } else {
        Vec::new()
    };
    files
        .into_iter()
        .filter_map(|(alive, f)| {
            let key = activity_key(&f.session_id);
            let mut notes: Vec<Activity> = read_json(&activity.join(format!("{key}.main.json")))
                .into_iter()
                .collect();
            if f.status == "busy" {
                let its_agents = format!("{key}.agent-");
                notes.extend(
                    names
                        .iter()
                        .map(|n| n.as_encoded_bytes())
                        .filter(|n| n.starts_with(its_agents.as_bytes()) && n.ends_with(b".json"))
                        .filter_map(|n| std::str::from_utf8(n).ok())
                        .filter_map(|n| read_json::<Activity>(&activity.join(n))),
                );
            }
            let state = claude_state(&f, alive, &notes)?;
            let link = f
                .host_session_id
                .filter(|id| id.starts_with("local_") && is_plain_id(id))
                .map(|id| format!("claude://claude.ai/epitaxy/{id}"));
            Some(Found::new(
                f.session_id,
                "Claude",
                f.name,
                &f.cwd,
                state,
                link,
            ))
        })
        .collect()
}

fn activity_key(session_id: &str) -> String {
    Sha256::digest(session_id.as_bytes())[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `activity` holds the hook's note on the session and, while it works, those
/// on its agents.
/// `None` when there is nothing to tell: no status, or no message sent yet.
fn claude_state(f: &ClaudeFile, alive: bool, activity: &[Activity]) -> Option<(AgentState, f64)> {
    /// The hook writes a moment before the status changes with it.
    const SLACK: f64 = 5.0;
    let changed = f.status_updated_at / 1000.0;
    // A note older than the status is about something that was over by then.
    let noted = |phase: &str, from: f64| {
        activity
            .iter()
            .filter(|a| a.phase == phase && a.updated >= from)
            .map(|a| a.updated)
            .reduce(f64::max)
    };
    match f.status.as_str() {
        "" => None,
        "idle" => {
            if let Some(at) = noted("waiting", changed - SLACK).filter(|_| alive) {
                Some((AgentState::Waiting, at))
            } else if let Some(at) = noted("failed", changed - SLACK) {
                Some((AgentState::Failed, at))
            } else {
                f.prompted_at.map(|_| (AgentState::Done, changed))
            }
        }
        // It stopped in the middle, so nothing will finish.
        _ if !alive => Some((AgentState::Failed, changed)),
        "waiting" => Some((AgentState::Waiting, changed)),
        _ => Some(match noted("waiting", changed) {
            Some(at) => (AgentState::Waiting, at),
            None => (AgentState::Working, changed),
        }),
    }
}

// ---------------------------------------------------------------------- Codex

const DAY: f64 = 86_400.0;
/// A turn writes a line every few seconds or minutes. After this long without
/// one it most likely waits for a permission, which Codex does not write down;
/// if it hangs instead, the user should look at it as well.
const QUIET: f64 = 3_600.0;

/// How much of a file's start is remembered. It holds the session id.
const START: usize = 512;
/// How much of a file is read at once.
const BLOCK: u64 = 256 * 1024;
/// Longer lines are skipped.
const MAX_LINE: u64 = 8 * 1024 * 1024;

/// What is known of `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`.
#[derive(Debug, Clone, Default)]
struct Rollout {
    meta: Meta,
    /// The first bytes of the file, which tell it from one put in its place.
    start: Vec<u8>,
    /// Everything before this was read.
    read_to: u64,
    turn: Option<Turn>,
    /// Time of the last line.
    last: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Meta {
    id: String,
    cwd: String,
    originator: String,
    /// "user" | "subagent"
    thread_source: Option<String>,
    source: serde_json::Value,
}

/// The last thing a session wrote about its work, and when.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    Started(f64),
    Ended(f64),
    Failed(f64),
}

/// Only sessions of the last day. Codex keeps every session there ever was,
/// so older ones are history and not even counted.
fn codex_sessions(dir: &Path, now: f64, known: &mut HashMap<PathBuf, Rollout>) -> Vec<Found> {
    let mut names = None;
    let mut found = Vec::new();
    let mut current = HashMap::new();
    for path in changed_rollouts(&dir.join("sessions"), now - DAY) {
        let mut rollout = known.remove(&path).unwrap_or_default();
        if rollout.update(&path).is_none() {
            continue;
        }
        if let Some(state) = codex_state(&rollout, now, |at| runs_since_before_named("codex", at)) {
            let Meta { id, cwd, .. } = &rollout.meta;
            let names = names.get_or_insert_with(|| codex_names(&dir.join("session_index.jsonl")));
            // The app registers this link; a terminal session is not in it.
            let link = (rollout.meta.originator == "Codex Desktop" && is_plain_id(id))
                .then(|| format!("codex://threads/{id}"));
            found.push(Found::new(
                id.clone(),
                "Codex",
                names.remove(id),
                cwd,
                state,
                link,
            ));
        }
        current.insert(path, rollout);
    }
    *known = current;
    found
}

/// A session goes on in the folder of the day it started, so every day is
/// looked at. Codex packs unused ones into `.zst`, which leaves few to check.
fn changed_rollouts(sessions: &Path, after: f64) -> Vec<PathBuf> {
    entries(sessions)
        .flat_map(|year| entries(&year.path()))
        .flat_map(|month| entries(&month.path()))
        .flat_map(|day| entries(&day.path()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .filter(|p| {
            let changed = fs::metadata(p).and_then(|m| m.modified()).ok();
            changed
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .is_some_and(|t| t.as_secs_f64() > after)
        })
        .collect()
}

fn codex_state(
    r: &Rollout,
    now: f64,
    runs_since_before: impl Fn(f64) -> bool,
) -> Option<(AgentState, f64)> {
    let agent_of_another =
        r.meta.thread_source.as_deref() == Some("subagent") || r.meta.source.is_object();
    let (state, since) = match r.turn.filter(|_| !agent_of_another)? {
        Turn::Ended(at) => (AgentState::Done, at),
        Turn::Failed(at) => (AgentState::Failed, at),
        // Its Codex is gone, so nothing will finish.
        Turn::Started(at) if !runs_since_before(at) => (AgentState::Failed, r.last),
        Turn::Started(_) if now - r.last >= QUIET => (AgentState::Waiting, r.last),
        // It may have begun long ago, as long as it still writes.
        Turn::Started(at) => return (now - r.last < DAY).then_some((AgentState::Working, at)),
    };
    (now - since < DAY).then_some((state, since))
}

impl Rollout {
    fn update(&mut self, path: &Path) -> Option<()> {
        let mut file = File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        let start = read_range(&mut file, 0, self.start.len() as u64)?;
        if len < self.read_to || start != self.start {
            // Another file took its place.
            *self = Self::default();
        }
        if self.meta.id.is_empty() {
            file.seek(SeekFrom::Start(0)).ok()?;
            let mut first = String::new();
            BufReader::new((&file).take(1 << 20))
                .read_line(&mut first)
                .ok()?;
            self.meta = serde_json::from_str::<Line<Meta>>(&first).ok()?.payload;
            self.start = first.as_bytes()[..first.len().min(START)].to_vec();
        }
        self.read_new(&mut file, len)
    }

    /// Looks at what came after `read_to`, from the end back to the last turn
    /// and in blocks: a session can write many megabytes in one turn. A line
    /// still being written is left for the next time.
    fn read_new(&mut self, file: &mut (impl Read + Seek), len: u64) -> Option<()> {
        let floor = self.read_to;
        let mut end = len;
        // The rest of a line that starts in an earlier block.
        let mut rest: Vec<u8> = Vec::new();
        // Whether `rest` is complete, so that the line may be looked at.
        let mut is_whole = false;
        let mut is_last = true;
        while end > floor {
            let from = end.saturating_sub(BLOCK).max(floor);
            let mut text = read_range(file, from, end)?;
            end = from;
            if !is_whole {
                let Some(cut) = text.iter().rposition(|&b| b == b'\n') else {
                    continue;
                };
                if is_last {
                    self.read_to = from + cut as u64 + 1;
                }
                text.truncate(cut);
                is_whole = true;
            }
            text.append(&mut rest);
            let lines = if from == floor {
                &text[..]
            } else if let Some(cut) = text.iter().position(|&b| b == b'\n') {
                rest = text[..cut].to_vec();
                &text[cut + 1..]
            } else {
                rest = std::mem::take(&mut text);
                &[]
            };
            if from == floor || !lines.is_empty() {
                for line in lines.rsplit(|&b| b == b'\n') {
                    if std::mem::take(&mut is_last) {
                        self.last = line_time(line).unwrap_or(self.last);
                    }
                    if let Some(turn) = turn_event(line) {
                        self.turn = Some(turn);
                        return Some(());
                    }
                }
            }
            if rest.len() as u64 > MAX_LINE {
                // Far too long to start or end a turn.
                rest = Vec::new();
                is_whole = false;
                is_last = false;
            }
        }
        Some(())
    }
}

#[derive(Deserialize)]
struct Line<T> {
    #[serde(default)]
    timestamp: String,
    #[serde(rename = "type", default)]
    kind: String,
    payload: T,
}

#[derive(Deserialize)]
struct TurnEvent {
    #[serde(rename = "type")]
    kind: String,
    started_at: Option<f64>,
    completed_at: Option<f64>,
    /// Set when a turn is complete only because it could not go on.
    error: Option<serde_json::Value>,
}

/// `None` for the many lines that neither start nor end a turn.
fn turn_event(line: &[u8]) -> Option<Turn> {
    // Lines can be megabytes long, so only those that may be one are parsed.
    static KINDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""(?:task_started|task_complete|turn_aborted)""#).unwrap());
    if !KINDS.is_match(line) {
        return None;
    }
    let Line {
        timestamp,
        kind,
        payload,
    } = serde_json::from_slice::<Line<TurnEvent>>(line).ok()?;
    if kind != "event_msg" {
        return None;
    }
    let at = |known: Option<f64>| known.or_else(|| epoch(&timestamp));
    match payload.kind.as_str() {
        "task_started" => at(payload.started_at).map(Turn::Started),
        "task_complete" if payload.error.is_some() => at(payload.completed_at).map(Turn::Failed),
        // `turn_aborted` is the user stopping it: nothing to look after.
        "task_complete" | "turn_aborted" => at(payload.completed_at).map(Turn::Ended),
        _ => None,
    }
}

fn line_time(line: &[u8]) -> Option<f64> {
    #[derive(Deserialize)]
    struct Stamp {
        timestamp: String,
    }
    epoch(&serde_json::from_slice::<Stamp>(line).ok()?.timestamp)
}

/// `2026-12-26T10:23:09.825Z`, which Codex always writes in UTC.
fn epoch(date: &str) -> Option<f64> {
    let n: Vec<i32> = date
        .get(..19)?
        .split(['-', 'T', ':'])
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let &[year, month, day, hour, min, sec] = n.as_slice() else {
        return None;
    };
    // SAFETY: `tm` is plain numbers and a pointer that may be null.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = min;
    tm.tm_sec = sec;
    // SAFETY: only reads and normalizes the struct above.
    Some(unsafe { libc::timegm(&mut tm) } as f64)
}

fn codex_names(index: &Path) -> HashMap<String, String> {
    #[derive(Deserialize)]
    struct Named {
        id: String,
        thread_name: String,
    }
    // A renamed session has a line for each name, the newest last.
    fs::read_to_string(index)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Named>(l).ok())
        .map(|n| (n.id, n.thread_name))
        .collect()
}

// ------------------------------------------------------------ files, processes

fn entries(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn read_range(file: &mut (impl Read + Seek), from: u64, to: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::new();
    file.take(to.saturating_sub(from))
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Whether the process is the one that ran at that time, not a later one that
/// got the same number.
fn runs_since_before(pid: i32, at: f64) -> bool {
    process(pid).is_some_and(|p| p.pbi_start_tvsec as f64 <= at)
}

/// The same for any process whose name starts like this.
fn runs_since_before_named(name: &str, at: f64) -> bool {
    let mut pids = vec![0i32; 8192];
    // SAFETY: the kernel writes at most the given number of bytes.
    let count = unsafe {
        libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as libc::c_int)
    };
    pids.truncate(count.max(0) as usize);
    pids.into_iter().filter_map(process).any(|p| {
        let its: Vec<u8> = p.pbi_comm.iter().map(|&c| c as u8).collect();
        its.starts_with(name.as_bytes()) && p.pbi_start_tvsec as f64 <= at
    })
}

/// `None` when it is gone or belongs to another user.
fn process(pid: i32) -> Option<libc::proc_bsdinfo> {
    // SAFETY: plain numbers, for which zero is a value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as libc::c_int;
    // SAFETY: the kernel writes at most `size` bytes into `info`.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude(status: &str, status_updated_at: f64) -> ClaudeFile {
        ClaudeFile {
            status: status.into(),
            status_updated_at,
            prompted_at: Some(1_000_000.0),
            ..Default::default()
        }
    }

    fn note(phase: &str, updated: f64) -> Activity {
        Activity {
            phase: phase.into(),
            updated,
        }
    }

    #[test]
    fn claude_status_alone_is_enough() {
        let state = |status| claude_state(&claude(status, 2_000_000.0), true, &[]);
        assert_eq!(state("busy"), Some((AgentState::Working, 2_000.0)));
        assert_eq!(state("waiting"), Some((AgentState::Waiting, 2_000.0)));
        assert_eq!(state("idle"), Some((AgentState::Done, 2_000.0)));
        assert_eq!(state(""), None);
    }

    #[test]
    fn a_session_without_a_message_is_not_done() {
        let mut new = claude("idle", 2_000_000.0);
        new.prompted_at = None;
        assert_eq!(claude_state(&new, true, &[note("idle", 2_000.0)]), None);
    }

    #[test]
    fn work_whose_process_is_gone_failed() {
        let state = |status| claude_state(&claude(status, 2_000_000.0), false, &[]);
        assert_eq!(state("busy"), Some((AgentState::Failed, 2_000.0)));
        assert_eq!(state("waiting"), Some((AgentState::Failed, 2_000.0)));
        assert_eq!(state("idle"), Some((AgentState::Done, 2_000.0)));
    }

    #[test]
    fn the_hook_tells_waiting_and_failed_apart() {
        let busy = claude("busy", 2_000_000.0);
        let idle = claude("idle", 2_000_000.0);
        let state = |f, notes: &[Activity]| claude_state(f, true, notes).unwrap();

        assert_eq!(
            state(&busy, &[note("waiting", 2_300.0)]),
            (AgentState::Waiting, 2_300.0)
        );
        // Answered: the status changed after the question.
        assert_eq!(
            state(&busy, &[note("waiting", 1_900.0)]).0,
            AgentState::Working
        );
        // The session is through, but one of its agents asks.
        assert_eq!(
            state(
                &busy,
                &[note("completed", 2_200.0), note("waiting", 2_300.0)]
            ),
            (AgentState::Waiting, 2_300.0)
        );
        // Its agents are still at it.
        assert_eq!(
            state(&busy, &[note("completed", 2_200.0)]),
            (AgentState::Working, 2_000.0)
        );
        // The hook writes just before the status.
        assert_eq!(
            state(&idle, &[note("failed", 1_999.9)]),
            (AgentState::Failed, 1_999.9)
        );
        assert_eq!(state(&idle, &[note("failed", 1_500.0)]).0, AgentState::Done);
    }

    #[test]
    fn reads_claude_files_and_offers_a_link_to_the_desktop_app() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = dir.path().join("sessions");
        let activity = dir.path().join("state/activity");
        fs::create_dir_all(&sessions).unwrap();
        fs::create_dir_all(&activity).unwrap();
        let me = std::process::id();
        let started = now_ms();
        let write = |name: &str, json: String| fs::write(sessions.join(name), json).unwrap();
        write(
            "1.json",
            format!(
                r#"{{"pid": {me}, "sessionId": "a", "hostSessionId": "local_1-2", "name": "Fix it",
                    "cwd": "/work/app", "startedAt": {started}, "status": "busy",
                    "statusUpdatedAt": 5000, "promptedAt": 4000, "other": [1]}}"#
            ),
        );
        write(
            "2.json",
            format!(
                r#"{{"pid": {me}, "sessionId": "b", "hostSessionId": "local_/../x",
                    "cwd": "/work/api", "startedAt": {started}, "status": "busy",
                    "statusUpdatedAt": 5000}}"#
            ),
        );
        // Left behind by a crash; the number belongs to a newer process now.
        write(
            "3.json",
            format!(
                r#"{{"pid": {me}, "sessionId": "a", "cwd": "/work/app", "startedAt": 1000,
                    "status": "busy", "statusUpdatedAt": 9000}}"#
            ),
        );
        write("4.json", "not json".into());
        write("5.0a.key", "never read".into());
        // sha256("b"), as the hook names its files.
        fs::write(
            activity.join("3e23e8160039594a33894f65.main.json"),
            r#"{"phase": "waiting", "updated": 6.5, "started": 5.0}"#,
        )
        .unwrap();

        let mut found = claude_sessions(dir.path());
        found.sort_by(|a, b| a.session.id.cmp(&b.session.id));
        let [a, b] = &found[..] else {
            panic!("{} sessions", found.len())
        };
        assert_eq!(a.session.name, "Fix it");
        assert_eq!(a.session.folder, "app");
        assert_eq!(a.session.state, AgentState::Working);
        assert_eq!(
            a.link.as_deref(),
            Some("claude://claude.ai/epitaxy/local_1-2")
        );
        assert_eq!(b.session.name, "api");
        assert_eq!(
            (b.session.state, b.session.since),
            (AgentState::Waiting, 6.5)
        );
        assert!(!b.session.can_open);
    }

    const DAY_1: f64 = 1_798_280_589.0; // 2026-12-26T10:23:09Z

    fn event(second: u32, payload: &str) -> String {
        format!(
            r#"{{"timestamp":"2026-12-26T10:23:{second:02}.825Z","type":"event_msg","payload":{payload}}}"#
        ) + "\n"
    }

    fn turn(text: &str) -> Option<Turn> {
        let mut r = Rollout::default();
        let mut file = std::io::Cursor::new(text);
        r.read_new(&mut file, text.len() as u64).unwrap();
        r.turn
    }

    #[test]
    fn codex_turns_start_end_and_fail() {
        let started = event(9, r#"{"type":"task_started","started_at":1798280589}"#);
        let done = event(20, r#"{"type":"task_complete","completed_at":1798280600}"#);
        let failed = event(20, r#"{"type":"task_complete","error":{"message":"x"}}"#);
        let stopped = event(20, r#"{"type":"turn_aborted","reason":"interrupted"}"#);
        // What was said must not count as what happened.
        let quoted = r#"{"type":"response_item","payload":{"text":"\"type\":\"task_complete\""}}"#;

        assert_eq!(turn(&started), Some(Turn::Started(DAY_1)));
        assert_eq!(
            turn(&format!("{started}{quoted}\n")),
            Some(Turn::Started(DAY_1))
        );
        assert_eq!(
            turn(&format!("{started}{done}")),
            Some(Turn::Ended(DAY_1 + 11.0))
        );
        assert_eq!(
            turn(&format!("{started}{failed}")),
            Some(Turn::Failed(DAY_1 + 11.0))
        );
        assert_eq!(
            turn(&format!("{started}{stopped}")),
            Some(Turn::Ended(DAY_1 + 11.0))
        );
        assert_eq!(
            turn(&format!("{done}{started}")),
            Some(Turn::Started(DAY_1))
        );
        // A line that is still being written.
        assert_eq!(turn(started.trim_end()), None);
    }

    #[test]
    fn a_codex_turn_works_only_while_codex_runs_and_writes() {
        let r = |turn, last| Rollout {
            turn: Some(turn),
            last,
            ..Default::default()
        };
        let working = r(Turn::Started(DAY_1), DAY_1 + 60.0);
        let soon = DAY_1 + 90.0;
        assert_eq!(
            codex_state(&working, soon, |at| at == DAY_1),
            Some((AgentState::Working, DAY_1))
        );
        assert_eq!(
            codex_state(&working, soon, |_| false),
            Some((AgentState::Failed, DAY_1 + 60.0))
        );
        assert_eq!(
            codex_state(&working, DAY_1 + 60.0 + QUIET, |_| true),
            Some((AgentState::Waiting, DAY_1 + 60.0))
        );
        let done = r(Turn::Ended(DAY_1), DAY_1);
        assert_eq!(
            codex_state(&done, soon, |_| true),
            Some((AgentState::Done, DAY_1))
        );
        assert_eq!(codex_state(&done, DAY_1 + DAY, |_| true), None);
        // A turn of more than a day that wrote something just now.
        let long = r(Turn::Started(DAY_1), DAY_1 + DAY + 3_600.0);
        assert_eq!(
            codex_state(&long, DAY_1 + DAY + 3_630.0, |_| true),
            Some((AgentState::Working, DAY_1))
        );
        let mut agent = working.clone();
        agent.meta.source = serde_json::json!({"subagent": {}});
        assert_eq!(codex_state(&agent, soon, |_| true), None);
    }

    #[test]
    fn a_long_codex_file_is_read_from_its_end_then_only_what_is_new() {
        let dir = tempfile::tempdir().unwrap();
        let day = dir.path().join("sessions/2026/12/26");
        fs::create_dir_all(&day).unwrap();
        let path = day.join("rollout-x.jsonl");
        let meta = r#"{"timestamp":"2026-12-26T10:23:09.825Z","type":"session_meta","payload":
            {"id":"t-1","cwd":"/work/app","originator":"Codex Desktop","source":"vscode"}}"#
            .replace('\n', "");
        let long = event(
            9,
            &format!(r#"{{"type":"x","text":"{}"}}"#, "a".repeat(600_000)),
        );
        let started = event(9, r#"{"type":"task_started","started_at":1798280589}"#);
        fs::write(&path, format!("{meta}\n{started}{long}")).unwrap();
        fs::write(day.join("rollout-y.jsonl.zst"), "packed").unwrap();
        fs::write(
            dir.path().join("session_index.jsonl"),
            "{\"id\":\"t-1\",\"thread_name\":\"Old\"}\n{\"id\":\"t-1\",\"thread_name\":\"New\"}\n",
        )
        .unwrap();

        let mut known = HashMap::new();
        let now = DAY_1 + 60.0;
        let found = codex_sessions(dir.path(), now, &mut known);
        assert_eq!(known[&path].turn, Some(Turn::Started(DAY_1)));
        assert_eq!(found[0].session.name, "New");
        assert_eq!(found[0].session.folder, "app");
        assert_eq!(found[0].link.as_deref(), Some("codex://threads/t-1"));

        let done = event(40, r#"{"type":"task_complete","completed_at":1798280620}"#);
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut file, done.as_bytes()).unwrap();
        let found = codex_sessions(dir.path(), now, &mut known);
        assert_eq!(found[0].session.state, AgentState::Done);
        assert_eq!(known[&path].read_to, fs::metadata(&path).unwrap().len());
    }

    #[test]
    fn codex_lines_count_however_they_are_written() {
        let started = event(9, r#"{"type":"task_started","started_at":1798280589}"#);
        let spaced = r#"{ "payload" : { "completed_at" : 1798280600, "type" : "task_complete" },
            "type" : "event_msg", "timestamp" : "2026-12-26T10:23:20.825Z" }"#
            .replace('\n', "");
        let mut r = Rollout::default();
        let text = format!("{started}{spaced}\n");
        r.read_new(&mut std::io::Cursor::new(&text), text.len() as u64)
            .unwrap();
        assert_eq!(r.turn, Some(Turn::Ended(DAY_1 + 11.0)));
        assert_eq!(r.last, DAY_1 + 11.0);
    }

    #[test]
    fn a_turn_is_found_across_blocks_and_very_long_lines() {
        let started = event(9, r#"{"type":"task_started","started_at":1798280589}"#);
        let filler = |n: u64| {
            event(
                30,
                &format!(r#"{{"type":"x","text":"{}"}}"#, "a".repeat(n as usize)),
            )
        };
        let part = "{\"timestamp\":\"2026";
        // Line lengths around the block size put the breaks everywhere.
        for n in [
            1,
            BLOCK - 200,
            BLOCK - 90,
            BLOCK,
            2 * BLOCK + 7,
            MAX_LINE + BLOCK,
        ] {
            for after in [String::new(), filler(10), filler(BLOCK)] {
                let text = format!("{started}{}{after}{part}", filler(n));
                let mut r = Rollout::default();
                r.read_new(&mut std::io::Cursor::new(&text), text.len() as u64)
                    .unwrap();
                assert_eq!(r.turn, Some(Turn::Started(DAY_1)), "{n}");
                assert_eq!(r.read_to, (text.len() - part.len()) as u64);
                if n < MAX_LINE || !after.is_empty() {
                    assert_eq!(r.last, DAY_1 + 21.0, "{n}");
                }
            }
        }
    }

    #[test]
    fn a_file_put_in_place_of_another_is_read_anew() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rollout-x.jsonl");
        let session = |id: &str, turn: &str| {
            format!(
                "{{\"timestamp\":\"2026-12-26T10:23:09.825Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\"}}}}\n{turn}"
            )
        };
        let started = event(9, r#"{"type":"task_started","started_at":1798280589}"#);
        let done = event(20, r#"{"type":"task_complete","completed_at":1798280600}"#);
        let mut r = Rollout::default();
        fs::write(&path, session("a", &started)).unwrap();
        r.update(&path).unwrap();
        assert_eq!(
            (r.meta.id.as_str(), r.turn),
            ("a", Some(Turn::Started(DAY_1)))
        );
        // Not shorter than before, which alone would give it away.
        fs::write(&path, session("b", &done)).unwrap();
        r.update(&path).unwrap();
        assert_eq!(
            (r.meta.id.as_str(), r.turn),
            ("b", Some(Turn::Ended(DAY_1 + 11.0)))
        );
    }

    #[test]
    fn a_folder_the_app_made_is_no_project() {
        assert_eq!(folder("/work/내 앱"), "내 앱");
        assert_eq!(folder("/a/Documents/Codex/2026-12-26/new-chat"), "");
        assert_eq!(
            folder("/a/Library/Application Support/Claude/scratch-workspaces/1/2/scratch-3"),
            ""
        );
    }

    #[test]
    fn a_process_is_known_by_when_it_started() {
        let me = std::process::id() as i32;
        assert!(runs_since_before(me, now_ms() as f64 / 1000.0));
        assert!(!runs_since_before(me, 1.0));
        assert!(!runs_since_before(-1, f64::MAX));
    }

    #[test]
    fn only_offered_sessions_open() {
        assert!(open("no-such-session").is_err());
    }
}
