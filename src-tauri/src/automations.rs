//! Did the background jobs run, and did they succeed? For the desktop widget.
//!
//! The user's list, `automations.json`, says which jobs there are. What became
//! of them comes from launchd and from the date of a file a job writes when it
//! succeeds. No contents of those files are read, and only three lines of what
//! launchd prints are kept: the rest holds environment variables.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::checks::List;
use crate::scan::projects::shellexpand_home;
use crate::util::{ellipsize, now_ms, run_cmd, CmdOutput};

const LIST: &str = "automations";
const MAX_FILE: u64 = 256 * 1024;
const MAX_JOBS: usize = 50;
const MAX_ID: usize = 200;
const MAX_TITLE: usize = 120;
const MAX_SCHEDULE: usize = 80;
const MAX_LABEL: usize = 200;
const MAX_PATH: usize = 1024;
const MAX_HOURS: f64 = 366.0 * 24.0;

/// For one job, and for all of them together.
const ASK_TIMEOUT: Duration = Duration::from_secs(3);
const ASK_ALL: Duration = Duration::from_secs(10);
/// How launchctl exits when launchd does not know the label.
const UNKNOWN_LABEL: i32 = 113;

/// One entry of the list. A name that is not known here is an error: a typing
/// mistake would otherwise leave a job unwatched without a word.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    /// The same each time the list is written.
    id: String,
    title: String,
    /// `Every day 02:00`, only shown.
    schedule: String,
    #[serde(default)]
    launchd_label: Option<String>,
    /// Written by the job when it succeeds.
    #[serde(default)]
    success_file: Option<String>,
    #[serde(default)]
    log_file: Option<String>,
    /// How old the last success may get.
    #[serde(default)]
    max_age_hours: Option<f64>,
}

/// What the page gets: what is known about each job, but no paths.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Automations {
    /// In milliseconds since 1970.
    checked_at: u64,
    jobs: Vec<Automation>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Automation {
    id: String,
    title: String,
    schedule: String,
    /// `None` when the list names no launchd job.
    launchd: Option<Launchd>,
    has_success_file: bool,
    /// In seconds since 1970. `None` while there is no such file.
    last_success: Option<f64>,
    max_age_hours: Option<f64>,
    has_log: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "status"
)]
enum Launchd {
    Loaded {
        running: bool,
        /// Since the user logged in.
        runs: Option<u64>,
        last_exit: Option<Exit>,
    },
    NotLoaded,
    NoAnswer,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Exit {
    Code(i32),
    /// `Killed: 9`
    Signal(String),
}

/// `None` when no list was written yet.
pub fn read() -> Result<Option<Automations>, String> {
    let Some(jobs) = jobs(&List::new(LIST))? else {
        return Ok(None);
    };
    let checked_at = now_ms();
    let deadline = Instant::now() + ASK_ALL;
    let jobs = jobs
        .into_iter()
        .map(|job| Automation {
            launchd: job.launchd_label.as_deref().map(|label| {
                if Instant::now() < deadline {
                    ask(label)
                } else {
                    Launchd::NoAnswer
                }
            }),
            has_success_file: job.success_file.is_some(),
            last_success: job.success_file.as_deref().and_then(changed_at),
            has_log: job.log_file.is_some(),
            id: job.id,
            title: job.title,
            schedule: job.schedule,
            max_age_hours: job.max_age_hours,
        })
        .collect();
    Ok(Some(Automations { checked_at, jobs }))
}

/// Open the log of a job in its app. The page names the job, not the file.
pub fn open_log(id: &str) -> Result<(), String> {
    let path = log_of(&List::new(LIST), id)?;
    match run_cmd("/usr/bin/open", &[&path], Duration::from_secs(10)) {
        Ok(out) if out.ok() => Ok(()),
        _ => Err("The log could not be opened.".into()),
    }
}

fn log_of(list: &List, id: &str) -> Result<String, String> {
    let jobs = jobs(list)?.unwrap_or_default();
    let path = jobs
        .iter()
        .find(|j| j.id == id)
        .and_then(|j| j.log_file.as_deref())
        .map(shellexpand_home)
        .ok_or("The list has no log for this job any more.")?;
    let file = fs::metadata(&path).map_err(|_| "There is no log file yet.")?;
    // Opening an app or a script would run it.
    if !file.is_file() || file.permissions().mode() & 0o111 != 0 {
        return Err("The log is not a plain file, so it was not opened.".into());
    }
    Ok(path)
}

fn jobs(list: &List) -> Result<Option<Vec<Job>>, String> {
    if fs::metadata(list.items_path()).is_ok_and(|m| m.len() > MAX_FILE) {
        return Err(format!("{LIST}.json is larger than {} KB", MAX_FILE / 1024));
    }
    let Some(jobs) = list.items::<Vec<Job>>()? else {
        return Ok(None);
    };
    if jobs.len() > MAX_JOBS {
        return Err(format!(
            "{LIST}.json has {} jobs, more than {MAX_JOBS}",
            jobs.len()
        ));
    }
    let mut ids = HashSet::new();
    for (i, job) in jobs.iter().enumerate() {
        let twice = || format!("the id \"{}\" is used twice", job.id);
        job.check()
            .and_then(|()| ids.insert(&job.id).then_some(()).ok_or_else(twice))
            .map_err(|e| {
                let title = ellipsize(&job.title, 40);
                format!("{LIST}.json, job {} \"{title}\": {e}", i + 1)
            })?;
    }
    Ok(Some(jobs))
}

impl Job {
    fn check(&self) -> Result<(), String> {
        one_line("id", &self.id, MAX_ID)?;
        one_line("title", &self.title, MAX_TITLE)?;
        one_line("schedule", &self.schedule, MAX_SCHEDULE)?;
        if let Some(label) = &self.launchd_label {
            if !is_label(label) {
                return Err("launchdLabel may have only letters, digits and . _ -".into());
            }
        }
        for (name, path) in [
            ("successFile", &self.success_file),
            ("logFile", &self.log_file),
        ] {
            let Some(path) = path else { continue };
            one_line(name, path, MAX_PATH)?;
            if !path.starts_with('/') && !path.starts_with("~/") {
                return Err(format!("{name} must start with / or ~/"));
            }
        }
        if let Some(hours) = self.max_age_hours {
            if !(hours > 0.0 && hours <= MAX_HOURS) {
                return Err(format!("maxAgeHours must be above 0, up to {MAX_HOURS}"));
            }
            if self.success_file.is_none() {
                return Err("maxAgeHours needs a successFile to measure from".into());
            }
        }
        Ok(())
    }
}

fn one_line(name: &str, text: &str, max: usize) -> Result<(), String> {
    let fits = !text.trim().is_empty() && text.chars().count() <= max;
    if !fits || text.chars().any(char::is_control) {
        return Err(format!("{name} must be one line of 1 to {max} characters"));
    }
    Ok(())
}

fn is_label(label: &str) -> bool {
    (1..=MAX_LABEL).contains(&label.len())
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn changed_at(path: &str) -> Option<f64> {
    let file = fs::metadata(shellexpand_home(path)).ok()?;
    let changed = file.is_file().then(|| file.modified().ok())??;
    Some(changed.duration_since(UNIX_EPOCH).ok()?.as_secs_f64())
}

fn ask(label: &str) -> Launchd {
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    let job = format!("gui/{uid}/{label}");
    run_cmd("/bin/launchctl", &["print", &job], ASK_TIMEOUT)
        .map_or(Launchd::NoAnswer, |out| understand(&out))
}

/// Keeps the job's own `state`, `runs` and last exit. They are indented by one
/// tab; what belongs to its endpoints and its environment, by more.
fn understand(out: &CmdOutput) -> Launchd {
    if !out.timed_out && out.status == Some(UNKNOWN_LABEL) {
        return Launchd::NotLoaded;
    }
    let field = |name: &str| {
        out.stdout.lines().find_map(|line| {
            line.strip_prefix('\t')?
                .strip_prefix(name)?
                .strip_prefix(" = ")
                .map(str::trim)
        })
    };
    let Some(state) = field("state").filter(|_| out.ok()) else {
        return Launchd::NoAnswer;
    };
    // `0`, `78: EX_CONFIG`, or words such as `(never exited)`. A job that a
    // signal ended has the other line instead.
    let code = field("last exit code").and_then(|v| v.split(':').next()?.parse().ok());
    let signal = field("last terminating signal");
    Launchd::Loaded {
        running: state == "running",
        runs: field("runs").and_then(|v| v.parse().ok()),
        last_exit: code
            .map(Exit::Code)
            .or_else(|| signal.map(|s| Exit::Signal(s.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    fn list(text: &str) -> (TempDir, List) {
        let dir = tempfile::tempdir().unwrap();
        let list = List::at(dir.path().into(), LIST);
        fs::write(list.items_path(), text).unwrap();
        (dir, list)
    }

    fn problem(entries: serde_json::Value) -> String {
        jobs(&list(&entries.to_string()).1).unwrap_err()
    }

    /// One entry, with `field` set to `value`.
    fn entry(field: &str, value: impl Into<serde_json::Value>) -> serde_json::Value {
        let mut entry = json!({"id": "a", "title": "Backup", "schedule": "Every day 02:00"});
        entry[field] = value.into();
        entry
    }

    fn printed(status: i32, stdout: &str) -> Launchd {
        understand(&CmdOutput {
            stdout: stdout.into(),
            stderr: String::new(),
            status: Some(status),
            timed_out: false,
        })
    }

    /// The shape of what `launchctl print` answers, with other names.
    fn print(top: &str) -> String {
        format!(
            "gui/501/com.example.backup = {{\n\tactive count = 0\n\ttype = LaunchAgent\n{top}\
             \n\tenvironment = {{\n\t\tAPI_TOKEN => do-not-show\n\t\tstate => running\n\t}}\n\
             \n\tendpoints = {{\n\t\t\"com.example.port\" = {{\n\t\t\tstate = active\n\t\t}}\n\
             \t\tstate = active\n\t\truns = 9\n\t\tlast exit code = 9\n\t}}\n\
             \n\tjob state = exited\n}}\n"
        )
    }

    fn loaded(running: bool, runs: u64, last_exit: Option<Exit>) -> Launchd {
        Launchd::Loaded {
            running,
            runs: Some(runs),
            last_exit,
        }
    }

    #[test]
    fn a_job_needs_only_an_id_a_title_and_a_schedule() {
        let (_dir, l) = list(
            r#"[{"id": "a", "title": "Backup", "schedule": "Every day 02:00"},
                {"id": "b", "title": "Mail", "schedule": "Hourly", "launchdLabel": "com.example.mail",
                 "successFile": "~/jobs/mail.ok", "logFile": "/tmp/mail.log", "maxAgeHours": 1.5}]"#,
        );
        let jobs = jobs(&l).unwrap().unwrap();
        assert_eq!(jobs[0].launchd_label, None);
        assert_eq!(jobs[1].max_age_hours, Some(1.5));
    }

    #[test]
    fn no_list_is_not_an_error_but_a_broken_one_is() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(jobs(&List::at(dir.path().into(), LIST)), Ok(None));
        for text in ["", "{", "{}", r#"[{"id": "a"}]"#] {
            let error = jobs(&list(text).1).unwrap_err();
            assert!(error.contains("automations.json is not valid"), "{error}");
        }
    }

    #[test]
    fn an_unknown_name_is_pointed_out() {
        let error = problem(json!([entry("lauchdLabel", "com.example.backup")]));
        assert!(error.contains("lauchdLabel"), "{error}");
    }

    #[test]
    fn only_plain_labels_are_passed_on() {
        assert!(is_label("com.example.Backup_2-a"));
        for label in ["", "a b", "a/b", "a;ls", "$(ls)", "../x", "백업", "a\n"] {
            assert!(!is_label(label), "{label:?}");
            assert!(problem(json!([entry("launchdLabel", label)])).contains("launchdLabel"));
        }
        assert!(!is_label(&"a".repeat(MAX_LABEL + 1)));
    }

    #[test]
    fn a_value_that_cannot_be_right_is_refused() {
        for (field, value) in [
            ("id", json!("")),
            ("title", json!("  ")),
            ("title", json!("two\nlines")),
            ("title", json!("a".repeat(MAX_TITLE + 1))),
            ("schedule", json!("a".repeat(MAX_SCHEDULE + 1))),
            ("successFile", json!("jobs/ok")),
            ("logFile", json!("-R")),
            ("logFile", json!("file:///tmp/a.log")),
        ] {
            let error = problem(json!([entry(field, value.clone())]));
            assert!(
                error.contains(field) && error.contains("job 1"),
                "{field} {value}: {error}"
            );
        }
        for hours in [0.0, -1.0, MAX_HOURS + 1.0] {
            let mut job = entry("maxAgeHours", hours);
            job["successFile"] = json!("/tmp/ok");
            assert!(problem(json!([job])).contains("maxAgeHours"));
        }
        assert!(problem(json!([entry("maxAgeHours", 26)])).contains("successFile"));
    }

    #[test]
    fn ids_are_unique_and_the_list_has_an_end() {
        let one = entry("title", "Backup");
        assert!(problem(json!([one, one])).contains("used twice"));
        let many: Vec<_> = (0..=MAX_JOBS).map(|i| entry("id", i.to_string())).collect();
        assert!(jobs(&list(&json!(many[1..]).to_string()).1).is_ok());
        assert!(problem(json!(many)).contains("51 jobs"));
        let padded = format!("[{}]", " ".repeat(MAX_FILE as usize));
        assert!(jobs(&list(&padded).1).unwrap_err().contains("256 KB"));
    }

    #[test]
    fn reads_whether_a_job_runs_and_how_it_ended() {
        let read = |top: &str| printed(0, &print(top));
        assert_eq!(
            read("\tstate = running\n\truns = 2\n\tpid = 7\n\tlast exit code = 1"),
            loaded(true, 2, Some(Exit::Code(1)))
        );
        assert_eq!(
            read("\tstate = not running\n\truns = 3\n\tlast exit code = 0"),
            loaded(false, 3, Some(Exit::Code(0)))
        );
        assert_eq!(
            read("\tstate = not running\n\truns = 1\n\tlast exit code = 78: EX_CONFIG"),
            loaded(false, 1, Some(Exit::Code(78)))
        );
        assert_eq!(
            read("\tstate = spawn scheduled\n\truns = 1\n\tlast terminating signal = Killed: 9"),
            loaded(false, 1, Some(Exit::Signal("Killed: 9".into())))
        );
    }

    #[test]
    fn a_job_that_waits_for_its_first_run_has_no_exit() {
        assert_eq!(
            printed(
                0,
                &print("\tstate = not running\n\truns = 0\n\tlast exit code = (never exited)")
            ),
            loaded(false, 0, None)
        );
    }

    #[test]
    fn lines_of_endpoints_and_the_environment_are_not_the_jobs_own() {
        assert_eq!(printed(0, &print("")), Launchd::NoAnswer);
        assert_eq!(
            printed(0, &print("\tstate = not running")),
            Launchd::Loaded {
                running: false,
                runs: None,
                last_exit: None
            }
        );
    }

    #[test]
    fn a_label_that_is_not_loaded_differs_from_no_answer() {
        assert_eq!(printed(113, "Bad request.\n"), Launchd::NotLoaded);
        assert_eq!(printed(1, ""), Launchd::NoAnswer);
        assert_eq!(printed(0, ""), Launchd::NoAnswer);
        let late = CmdOutput {
            stdout: print("\tstate = running"),
            stderr: String::new(),
            status: None,
            timed_out: true,
        };
        assert_eq!(understand(&late), Launchd::NoAnswer);
    }

    #[test]
    fn the_page_gets_no_paths_and_nothing_else_launchd_printed() {
        let job = Automation {
            id: "a".into(),
            title: "Backup".into(),
            schedule: "Every day 02:00".into(),
            launchd: Some(printed(
                0,
                &print("\tstate = not running\n\truns = 1\n\tlast exit code = 2"),
            )),
            has_success_file: true,
            last_success: None,
            max_age_hours: Some(26.0),
            has_log: true,
        };
        assert_eq!(
            serde_json::to_value(&job).unwrap(),
            json!({
                "id": "a", "title": "Backup", "schedule": "Every day 02:00",
                "launchd": {"status": "loaded", "running": false, "runs": 1,
                            "lastExit": {"code": 2}},
                "hasSuccessFile": true, "lastSuccess": null, "maxAgeHours": 26.0,
                "hasLog": true,
            })
        );
        assert_eq!(
            serde_json::to_value(Launchd::NotLoaded).unwrap(),
            json!({"status": "notLoaded"})
        );
    }

    #[test]
    fn the_last_success_is_the_date_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ok");
        let text = path.to_str().unwrap();
        assert_eq!(changed_at(text), None);
        let at = UNIX_EPOCH + Duration::from_secs(1_798_300_000);
        fs::File::create(&path).unwrap().set_modified(at).unwrap();
        assert_eq!(changed_at(text), Some(1_798_300_000.0));
        assert_eq!(changed_at(dir.path().to_str().unwrap()), None);
    }

    #[test]
    fn only_a_plain_log_of_the_list_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
        let job = |id: &str, log: &str| json!({"id": id, "title": "Backup", "schedule": "Daily", "logFile": log});
        fs::write(at("a.log"), "").unwrap();
        fs::write(at("run.sh"), "").unwrap();
        fs::set_permissions(at("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir(at("Some.app")).unwrap();
        let entries = json!([
            job("ok", &at("a.log")),
            job("none", &at("b.log")),
            job("script", &at("run.sh")),
            job("app", &at("Some.app")),
            {"id": "silent", "title": "Mail", "schedule": "Daily"},
        ]);
        let (_dir, l) = list(&entries.to_string());
        assert_eq!(log_of(&l, "ok"), Ok(at("a.log")));
        for (id, answer) in [
            ("none", "no log file yet"),
            ("script", "not a plain file"),
            ("app", "not a plain file"),
            ("silent", "no log for this job"),
            (&at("a.log"), "no log for this job"),
        ] {
            let error = log_of(&l, id).unwrap_err();
            assert!(error.contains(answer), "{id}: {error}");
        }
    }
}
