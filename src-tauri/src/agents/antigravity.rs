//! Antigravity conversations, from the databases its app and its `agy` command
//! keep in `~/.gemini`. They are read with the `sqlite3` that comes with macOS
//! and never written to.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::{is_plain_id, runs_since_before_named, AgentState, Found, DAY};
use crate::util::run_cmd;

const APP: &str = "/Applications/Antigravity.app";

/// The folder of each, and the process that does its work.
const PLACES: [(&str, &str); 2] = [
    ("antigravity-cli", "agy"),
    ("antigravity", "language_server"),
];

/// `CORTEX_STEP_STATUS_ERROR`
const STEP_ERROR: i64 = 7;

/// What a database answered, and the state of its files at the time.
pub(super) type Known = HashMap<PathBuf, (Stamp, String)>;
type Stamp = [Option<(SystemTime, u64)>; 2];

#[derive(Debug, Clone, Deserialize)]
struct Summary {
    id: String,
    title: String,
    /// "CASCADE_RUN_STATUS_IDLE" | "…_RUNNING" | "…_BUSY" | "…_CANCELING"
    status: String,
    folders: String,
    asked: Option<f64>,
    changed: Option<f64>,
    /// `changed` in days, but exact: both places may be written in one second.
    moment: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
struct Steps {
    waiting: i64,
    last: Option<i64>,
}

pub(super) fn sessions(gemini: &Path, now: f64, known: &mut Known) -> Vec<Found> {
    sessions_with(gemini, now, known, runs_since_before_named)
}

fn sessions_with(
    gemini: &Path,
    now: f64,
    known: &mut Known,
    runs: impl Fn(&str, f64) -> bool,
) -> Vec<Found> {
    let mut before = std::mem::take(known);
    let mut newest: HashMap<String, (f64, Found)> = HashMap::new();
    for (place, process) in PLACES {
        let dir = gemini.join(place);
        let list = dir.join("conversation_summaries.db");
        for s in query::<Summary>(&list, SUMMARIES, &mut before, known) {
            let Some(changed) = s.changed.filter(|at| now - at < DAY) else {
                continue;
            };
            // The app also lists what was done in the terminal, less up to date.
            let moment = s.moment.unwrap_or(0.0);
            if !is_plain_id(&s.id) || newest.get(&s.id).is_some_and(|(at, _)| *at >= moment) {
                continue;
            }
            let steps = dir.join("conversations").join(format!("{}.db", s.id));
            let steps = query::<Steps>(&steps, STEPS, &mut before, known)
                .first()
                .copied()
                .unwrap_or_default();
            let state = state(&s, changed, steps, |at| runs(process, at));
            // No link leads to one conversation, so a click shows the app.
            let link = (place == "antigravity" && Path::new(APP).exists()).then(|| APP.to_string());
            let found = Found::new(
                s.id.clone(),
                "Antigravity",
                Some(s.title),
                &first_folder(&s.folders),
                state,
                link,
            );
            newest.insert(s.id, (moment, found));
        }
    }
    newest.into_values().map(|(_, found)| found).collect()
}

fn state(
    s: &Summary,
    changed: f64,
    steps: Steps,
    runs_since_before: impl Fn(f64) -> bool,
) -> (AgentState, f64) {
    let goes_on = !matches!(s.status.as_str(), "" | "CASCADE_RUN_STATUS_IDLE");
    if !goes_on {
        return match steps.last {
            Some(STEP_ERROR) => (AgentState::Failed, changed),
            _ => (AgentState::Done, changed),
        };
    }
    if !runs_since_before(changed) {
        // It stopped in the middle, so nothing will finish.
        (AgentState::Failed, changed)
    } else if steps.waiting > 0 {
        (AgentState::Waiting, changed)
    } else {
        (AgentState::Working, s.asked.unwrap_or(changed))
    }
}

/// Conversations an agent started for another one are part of that one.
const SUMMARIES: &str = "select conversation_id as id, coalesce(title, '') as title, \
    coalesce(status, '') as status, coalesce(workspace_uris, '') as folders, \
    cast(strftime('%s', last_user_input_time) as real) as asked, \
    cast(strftime('%s', last_modified_time) as real) as changed, \
    julianday(last_modified_time) as moment \
    from conversation_summaries \
    where coalesce(parent_conversation_id, '') = '' and coalesce(nesting_depth, 0) = 0 \
    order by last_modified_time desc limit 50";

/// 9 is `CORTEX_STEP_STATUS_WAITING`.
const STEPS: &str = "select exists(select 1 from steps where status = 9) as waiting, \
    (select status from steps order by idx desc limit 1) as last";

/// `["file:///work/my%20app"]`; empty for a chat without a folder.
fn first_folder(uris: &str) -> String {
    let uris: Vec<String> = serde_json::from_str(uris).unwrap_or_default();
    uris.first()
        .and_then(|uri| uri.strip_prefix("file://"))
        .map(decoded)
        .unwrap_or_default()
}

fn decoded(uri: &str) -> String {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| uri.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The rows, or none when there is no such database or it cannot be read now.
/// Asks again only when its files changed.
fn query<T: DeserializeOwned>(
    db: &Path,
    sql: &str,
    before: &mut Known,
    known: &mut Known,
) -> Vec<T> {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    let stamp = [&db.to_path_buf(), &wal].map(|p| {
        let meta = fs::metadata(p).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    });
    if stamp[0].is_none() {
        return Vec::new();
    }
    let old = before.remove(db);
    let answer = match old {
        Some((at, answer)) if at == stamp => (stamp, answer),
        old => match ask(db, stamp[1].is_some(), sql) {
            Some(answer) => (stamp, answer),
            // Caught in the middle of a change: what was known, and again soon.
            None => match old {
                Some(old) => old,
                None => return Vec::new(),
            },
        },
    };
    // One odd row must not hide the others.
    let rows: Vec<serde_json::Value> = serde_json::from_str(&answer.1).unwrap_or_default();
    let rows = rows
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    known.insert(db.to_path_buf(), answer);
    rows
}

fn ask(db: &Path, in_use: bool, sql: &str) -> Option<String> {
    let mut path = String::new();
    for c in db.to_str()?.chars() {
        match c {
            '%' => path.push_str("%25"),
            '?' => path.push_str("%3f"),
            '#' => path.push_str("%23"),
            c => path.push(c),
        }
    }
    // Without its `-wal` file, plain read-only fails: it would have to be made.
    let mode = if in_use { "mode=ro" } else { "immutable=1" };
    let uri = format!("file:{path}?{mode}");
    let args = ["-init", "/dev/null", "-batch", "-json", &uri, sql];
    let out = run_cmd("/usr/bin/sqlite3", &args, Duration::from_secs(5)).ok()?;
    out.ok().then_some(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_798_362_600.0; // 2026-12-27T09:10:00Z

    fn sqlite(db: &Path, sql: &str) {
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let out = run_cmd(
            "/usr/bin/sqlite3",
            &["-batch", db.to_str().unwrap(), sql],
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(out.ok(), "{}", out.stderr);
    }

    /// (id, title, status, folders, last modified, parent)
    fn list(dir: &Path, rows: &[[&str; 6]]) {
        let mut sql = "drop table if exists conversation_summaries; \
            create table conversation_summaries (conversation_id text, title text, status text, \
            workspace_uris text, last_modified_time datetime, last_user_input_time datetime, \
            parent_conversation_id text, nesting_depth integer);"
            .to_string();
        for [id, title, status, folders, at, parent] in rows {
            let depth = i32::from(!parent.is_empty());
            sql += &format!(
                "insert into conversation_summaries values ('{id}', '{title}', '{status}', \
                 '{folders}', '2026-12-27 {at}.513495+00:00', '2026-12-27 09:00:00.25+00:00', \
                 '{parent}', {depth});"
            );
        }
        sqlite(&dir.join("conversation_summaries.db"), &sql);
    }

    fn steps(dir: &Path, id: &str, statuses: &[i64]) {
        let mut sql = "create table steps (idx integer, status integer);".to_string();
        for (i, status) in statuses.iter().enumerate() {
            sql += &format!("insert into steps values ({i}, {status});");
        }
        sqlite(&dir.join(format!("conversations/{id}.db")), &sql);
    }

    fn found(gemini: &Path, runs: bool) -> Vec<(String, AgentState, f64)> {
        let mut all: Vec<_> = sessions_with(gemini, NOW, &mut Known::new(), |_, _| runs)
            .into_iter()
            .map(|f| (f.session.id, f.session.state, f.session.since))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    const RUNNING: &str = "CASCADE_RUN_STATUS_RUNNING";
    const IDLE: &str = "CASCADE_RUN_STATUS_IDLE";
    const ASKED: f64 = NOW - 600.0;
    const CHANGED: f64 = NOW - 60.0;

    #[test]
    fn tells_what_works_waits_failed_and_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("antigravity");
        list(
            &app,
            &[
                ["done", "", IDLE, "", "09:09:00", ""],
                ["error", "", IDLE, "", "09:09:00", ""],
                ["wait", "", RUNNING, "", "09:09:00", ""],
                ["work", "", RUNNING, "", "09:09:00", ""],
            ],
        );
        steps(&app, "done", &[3, 7, 3]);
        steps(&app, "error", &[3, 7]);
        steps(&app, "wait", &[3, 9]);
        steps(&app, "work", &[3, 2]);
        let named = |id: &str, state, since| (id.to_string(), state, since);

        assert_eq!(
            found(dir.path(), true),
            [
                named("done", AgentState::Done, CHANGED),
                named("error", AgentState::Failed, CHANGED),
                named("wait", AgentState::Waiting, CHANGED),
                named("work", AgentState::Working, ASKED),
            ]
        );
        // Antigravity was closed in the middle.
        let gone = found(dir.path(), false);
        assert_eq!(gone[0].1, AgentState::Done);
        assert_eq!(gone[2], named("wait", AgentState::Failed, CHANGED));
        assert_eq!(gone[3], named("work", AgentState::Failed, CHANGED));
    }

    #[test]
    fn a_conversation_in_both_places_shows_once_as_it_was_last() {
        let dir = tempfile::tempdir().unwrap();
        let folder = r#"["file:///work/%EB%82%B4%20app"]"#;
        list(
            &dir.path().join("antigravity"),
            &[
                ["both", "Old title", IDLE, folder, "09:01:00", ""],
                ["agent", "Part of it", RUNNING, folder, "09:09:00", "both"],
                ["../x", "Not an id", IDLE, folder, "09:09:00", ""],
            ],
        );
        list(
            &dir.path().join("antigravity-cli"),
            &[["both", "New title", RUNNING, folder, "09:09:00", ""]],
        );
        let all = sessions_with(dir.path(), NOW, &mut Known::new(), |process, _| {
            process == "agy"
        });
        let [one] = &all[..] else {
            panic!("{} sessions", all.len())
        };
        assert_eq!(one.session.app, "Antigravity");
        assert_eq!(one.session.name, "New title");
        assert_eq!(one.session.folder, "내 app");
        assert_eq!(one.session.state, AgentState::Working);
        assert!(!one.session.can_open);
    }

    #[test]
    fn the_later_of_two_in_the_same_second_counts_and_an_odd_row_hides_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("antigravity");
        let cli = dir.path().join("antigravity-cli");
        list(&app, &[["both", "", IDLE, "", "09:09:00", ""]]);
        list(&cli, &[["both", "", RUNNING, "", "09:09:00", ""]]);
        sqlite(
            &cli.join("conversation_summaries.db"),
            "update conversation_summaries set last_modified_time = '2026-12-27 09:09:00.1+00:00'",
        );
        sqlite(
            &app.join("conversation_summaries.db"),
            "insert into conversation_summaries (conversation_id, status, last_modified_time) \
             values ('untitled', 'CASCADE_RUN_STATUS_IDLE', '2026-12-27 09:09:00+00:00'); \
             insert into conversation_summaries (last_modified_time) \
             values ('2026-12-27 09:09:00+00:00');",
        );
        assert_eq!(
            found(dir.path(), true),
            [
                ("both".to_string(), AgentState::Done, CHANGED),
                ("untitled".to_string(), AgentState::Done, CHANGED),
            ]
        );
    }

    #[test]
    fn older_than_a_day_or_not_there_is_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(found(dir.path(), true).is_empty());
        list(
            &dir.path().join("antigravity"),
            &[["old", "", IDLE, "", "09:09:00", ""]],
        );
        let later = NOW + DAY;
        assert!(sessions_with(dir.path(), later, &mut Known::new(), |_, _| true).is_empty());
    }

    #[test]
    fn asks_again_only_after_a_change_and_keeps_what_it_knew() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("antigravity/conversation_summaries.db");
        list(
            &dir.path().join("antigravity"),
            &[["a", "First", IDLE, "", "09:09:00", ""]],
        );
        let mut known = Known::new();
        let name = |known: &mut Known| {
            sessions_with(dir.path(), NOW, known, |_, _| true)
                .pop()
                .map(|f| f.session.name)
        };
        assert_eq!(name(&mut known).as_deref(), Some("First"));
        let text = &mut known.get_mut(&db).unwrap().1;
        *text = text.replace("First", "Remembered");
        assert_eq!(name(&mut known).as_deref(), Some("Remembered"));
        // Something that is no database yet.
        fs::write(&db, "half written").unwrap();
        assert_eq!(name(&mut known).as_deref(), Some("Remembered"));
        fs::remove_file(&db).unwrap();
        assert_eq!(name(&mut known), None);
        assert!(known.is_empty());
    }

    #[test]
    fn reads_a_database_that_is_open_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("antigravity");
        list(&app, &[["a", "First", IDLE, "", "09:09:00", ""]]);
        let db = app.join("conversation_summaries.db");
        sqlite(&db, "pragma journal_mode = wal;");
        let mut writer = std::process::Command::new("/usr/bin/sqlite3")
            .arg(&db)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = writer.stdin.take().unwrap();
        std::io::Write::write_all(
            &mut input,
            b"update conversation_summaries set title = 'Second'; select 'written';\n",
        )
        .unwrap();
        let mut line = String::new();
        let mut output = std::io::BufReader::new(writer.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut output, &mut line).unwrap();
        let all = sessions_with(dir.path(), NOW, &mut Known::new(), |_, _| true);
        drop(input);
        writer.wait().unwrap();
        assert_eq!(all[0].session.name, "Second");
    }

    #[test]
    fn a_folder_is_decoded() {
        assert_eq!(
            first_folder(r#"["file:///a%20b/%ED%95%9C", "file:///c"]"#),
            "/a b/한"
        );
        assert_eq!(first_folder(r#"["file:///100%"]"#), "/100%");
        assert_eq!(first_folder(""), "");
        assert_eq!(first_folder("[]"), "");
    }
}
