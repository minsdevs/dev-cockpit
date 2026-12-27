//! Documents changed lately, so the widget can open what was just made.
//! Spotlight already knows them; only names and dates are read, not contents.

use std::collections::HashMap;
use std::path::{Component, Path};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::util::{home_dir, run_cmd};

const DAYS: u32 = 14;
const MAX_FILES: usize = 12;
/// A batch written into one folder must not push everything else out.
const MAX_PER_FOLDER: usize = 3;
const DATE: &str = "kMDItemFSContentChangeDate";
const EXTENSIONS: [&str; 12] = [
    "pdf", "docx", "doc", "hwpx", "hwp", "pptx", "ppt", "xlsx", "xls", "key", "pages", "numbers",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    path: String,
    name: String,
    changed_epoch_sec: i64,
}

/// The files offered last. Only these can be opened or shown in Finder.
#[derive(Default)]
pub struct RecentFiles(Mutex<Vec<RecentFile>>);

impl RecentFiles {
    pub fn refresh(&self) -> Result<Vec<RecentFile>, String> {
        let home = home_dir();
        let names: Vec<String> = EXTENSIONS
            .iter()
            .map(|e| format!("kMDItemFSName == \"*.{e}\"c"))
            .collect();
        let query = format!("{DATE} >= $time.today(-{DAYS}) && ({})", names.join(" || "));
        let out = run_cmd(
            "/usr/bin/mdfind",
            &["-onlyin", &home, "-attr", DATE, &query],
            Duration::from_secs(10),
        )
        .map_err(|e| e.to_string())?;
        if !out.ok() {
            return Err("Spotlight did not answer".into());
        }
        let files = pick(out.stdout.lines().filter_map(parse).collect(), &home);
        *self.0.lock().expect("recent files lock") = files.clone();
        Ok(files)
    }

    pub fn open(&self, path: &str) -> Result<(), String> {
        self.check(path)?;
        match run_cmd("/usr/bin/open", &[path], Duration::from_secs(10)) {
            Ok(out) if out.ok() => Ok(()),
            _ => Err("The file could not be opened.".into()),
        }
    }

    /// Show the file selected in its Finder window.
    pub fn reveal(&self, path: &str) -> Result<(), String> {
        self.check(path)?;
        match run_cmd("/usr/bin/open", &["-R", path], Duration::from_secs(10)) {
            Ok(out) if out.ok() => Ok(()),
            _ => Err("Finder could not show the file.".into()),
        }
    }

    /// The list is up to a minute old: a file in it may be gone by now.
    fn check(&self, path: &str) -> Result<(), String> {
        let offered = self.0.lock().expect("recent files lock");
        if !offered.iter().any(|f| f.path == path) {
            return Err("This file is not in the list any more.".into());
        }
        if matches!(Path::new(path).try_exists(), Ok(false)) {
            return Err("This file was moved or deleted.".into());
        }
        Ok(())
    }
}

/// `<path>   kMDItemFSContentChangeDate = 2026-12-26 10:33:05 +0000`
fn parse(line: &str) -> Option<RecentFile> {
    let (path, date) = line.rsplit_once(&format!("{DATE} = "))?;
    let path = path.trim_end();
    Some(RecentFile {
        path: path.to_string(),
        name: Path::new(path).file_name()?.to_str()?.to_string(),
        changed_epoch_sec: epoch(date)?,
    })
}

/// Spotlight always prints UTC.
fn epoch(date: &str) -> Option<i64> {
    let n: Vec<i64> = date
        .strip_suffix(" +0000")?
        .split(['-', ' ', ':'])
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let &[year, month, day, h, m, s] = n.as_slice() else {
        return None;
    };
    // Days since 1970-01-01, counting years from March.
    let y = if month <= 2 { year - 1 } else { year };
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + day_of_year - 719_468;
    Some(days * 86_400 + h * 3_600 + m * 60 + s)
}

fn pick(mut files: Vec<RecentFile>, home: &str) -> Vec<RecentFile> {
    files.sort_by(|a, b| (b.changed_epoch_sec, &a.path).cmp(&(a.changed_epoch_sec, &b.path)));
    let mut per_folder: HashMap<String, usize> = HashMap::new();
    files
        .into_iter()
        .filter(|f| is_a_users_document(Path::new(&f.path), home))
        .filter(|f| {
            let folder = Path::new(&f.path).parent().unwrap_or(Path::new("/"));
            let seen = per_folder
                .entry(folder.to_string_lossy().into_owned())
                .or_default();
            *seen += 1;
            *seen <= MAX_PER_FOLDER
        })
        .take(MAX_FILES)
        .collect()
}

/// Not app data, dependencies, or folders set aside with a leading `.` or `_`.
fn is_a_users_document(path: &Path, home: &str) -> bool {
    let Ok(inside) = path.strip_prefix(home) else {
        return false;
    };
    inside.components().all(|c| match c {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            !name.starts_with(['.', '_', '~']) && name != "Library" && name != "node_modules"
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, at: i64) -> RecentFile {
        RecentFile {
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or_default().into(),
            changed_epoch_sec: at,
        }
    }

    #[test]
    fn reads_spotlight_lines() {
        let line = "/Users/a/교재 1.pdf   kMDItemFSContentChangeDate = 2026-12-26 10:33:05 +0000";
        assert_eq!(
            parse(line),
            Some(file("/Users/a/교재 1.pdf", 1_798_281_185))
        );
        assert_eq!(
            parse("/Users/a/b.pdf   kMDItemFSContentChangeDate = (null)"),
            None
        );
        assert_eq!(epoch("1970-01-01 00:00:00 +0000"), Some(0));
        assert_eq!(epoch("2024-02-29 00:00:01 +0000"), Some(1_709_164_801));
    }

    #[test]
    fn keeps_the_newest_documents_without_app_data() {
        let files = vec![
            file("/Users/a/old.pdf", 1),
            file("/Users/a/new.pdf", 9),
            file("/Users/a/Library/Caches/x.pdf", 8),
            file("/Users/a/app/node_modules/m/x.pdf", 8),
            file("/Users/a/.cache/x.pdf", 8),
            file("/Users/a/work/_old/x.pdf", 8),
            file("/Users/a/~$draft.docx", 8),
            file("/Volumes/x.pdf", 8),
        ];
        let names: Vec<_> = pick(files, "/Users/a")
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["new.pdf", "old.pdf"]);
    }

    #[test]
    fn one_folder_cannot_fill_the_list() {
        let mut files: Vec<_> = (0..20)
            .map(|i| file(&format!("/Users/a/batch/{i}.pdf"), 100 + i))
            .collect();
        files.extend((0..20).map(|i| file(&format!("/Users/a/{i}/one.pdf"), i)));
        let picked = pick(files, "/Users/a");
        assert_eq!(picked.len(), MAX_FILES);
        assert_eq!(
            picked[..3].iter().map(|f| &f.name[..]).collect::<Vec<_>>(),
            ["19.pdf", "18.pdf", "17.pdf"]
        );
        assert_eq!(picked[3].path, "/Users/a/19/one.pdf");
    }

    #[test]
    fn opens_and_shows_only_what_was_offered() {
        // It exists, so only the list can be what refuses it.
        let there = tempfile::NamedTempFile::new().unwrap();
        let path = there.path().to_str().unwrap();
        let files = RecentFiles::default();
        for answer in [files.open(path), files.reveal(path)] {
            assert!(answer.unwrap_err().contains("not in the list"));
        }
    }

    #[test]
    fn a_file_that_is_gone_is_said_to_be_gone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gone.pdf").to_str().unwrap().to_string();
        let files = RecentFiles(Mutex::new(vec![file(&path, 1)]));
        for answer in [files.open(&path), files.reveal(&path)] {
            assert!(answer.unwrap_err().contains("moved or deleted"));
        }
    }
}
