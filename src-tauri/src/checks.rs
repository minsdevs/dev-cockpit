//! What the desktop lists (study plan, to-do) share: the file another tool
//! writes, the ticks the user sets on it, and opening its links.
//!
//! The ticks live in their own file, so writing the list again keeps them.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::config_dir;
use crate::util::{now_ms, run_cmd};

/// Ticks older than this belong to items that are long gone.
const KEEP_MS: u64 = 200 * 24 * 3600 * 1000;
const MAX_ID: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// Item id -> when it was ticked, in milliseconds since 1970.
pub type Checks = BTreeMap<String, u64>;

/// One list: `<name>.json` with the items, `<name>-done.json` with the ticks.
pub struct List {
    dir: PathBuf,
    name: &'static str,
}

static WRITING: Mutex<()> = Mutex::new(());

impl List {
    pub fn new(name: &'static str) -> Self {
        Self::at(config_dir(), name)
    }

    pub fn at(dir: PathBuf, name: &'static str) -> Self {
        Self { dir, name }
    }

    /// `None` when no list was written yet.
    pub fn items<T: DeserializeOwned>(&self) -> Result<Option<T>, String> {
        read_json(&self.items_path())
    }

    pub fn items_path(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.name))
    }

    pub fn checks(&self) -> Result<Checks, String> {
        Ok(read_json(&self.checks_path())?.unwrap_or_default())
    }

    pub fn set_done(&self, id: &str, done: bool) -> Result<(), String> {
        if id.is_empty() || id.len() > MAX_ID {
            return Err("not an item of this list".into());
        }
        let _one_at_a_time = WRITING.lock().expect("checks lock");
        let mut checks = self.checks()?;
        let now = now_ms();
        checks.retain(|_, at| now.saturating_sub(*at) < KEEP_MS);
        if done {
            checks.insert(id.to_string(), now);
        } else {
            checks.remove(id);
        }
        let path = self.checks_path();
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_string_pretty(&checks).map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&tmp, body))
            .and_then(|()| fs::rename(&tmp, &path))
            .map_err(|e| format!("the tick could not be saved: {e}"))
    }

    fn checks_path(&self) -> PathBuf {
        self.dir.join(format!("{}-done.json", self.name))
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{name} is not valid: {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name} could not be read: {e}")),
    }
}

/// Open a link of a list in its app. `offered` are the links the list has
/// now: the page can open those and nothing else.
pub fn open<'a>(url: &str, mut offered: impl Iterator<Item = &'a Link>) -> Result<(), String> {
    if !offered.any(|l| l.url == url) || !may_open(url) {
        return Err("This link is not part of the list".into());
    }
    match run_cmd("/usr/bin/open", &[url], Duration::from_secs(10)) {
        Ok(out) if out.ok() => Ok(()),
        _ => Err("The link could not be opened".into()),
    }
}

/// Web pages and links into apps (`myapp://...`), but no local files or scripts.
fn may_open(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let named = scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.'));
    named && !rest.is_empty() && !matches!(scheme, "file" | "javascript" | "data" | "smb" | "afp")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(test: &str) -> List {
        let dir = std::env::temp_dir().join(format!("dc-checks-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        List::at(dir, "todo")
    }

    #[test]
    fn a_tick_survives_a_new_list_and_can_be_taken_back() {
        let l = list("ticks");
        assert_eq!(l.items::<Vec<String>>(), Ok(None));
        l.set_done("a", true).unwrap();
        l.set_done("b", true).unwrap();
        fs::write(l.dir.join("todo.json"), r#"["b", "c"]"#).unwrap();
        assert_eq!(l.items::<Vec<String>>().unwrap().unwrap(), ["b", "c"]);
        assert!(l.checks().unwrap().contains_key("b"));
        l.set_done("b", false).unwrap();
        assert_eq!(l.checks().unwrap().into_keys().collect::<Vec<_>>(), ["a"]);
        fs::remove_dir_all(l.dir).unwrap();
    }

    #[test]
    fn a_broken_file_is_reported_and_kept() {
        let l = list("broken");
        fs::write(l.checks_path(), "{").unwrap();
        assert!(l.set_done("a", true).is_err());
        assert_eq!(fs::read_to_string(l.checks_path()).unwrap(), "{");
        fs::remove_dir_all(l.dir).unwrap();
    }

    #[test]
    fn only_offered_web_and_app_links_open() {
        assert!(may_open("https://example.com/a"));
        assert!(may_open("myapp://lesson/26"));
        for url in [
            "file:///etc/hosts",
            "javascript:alert(1)",
            "/bin/ls",
            "-a",
            "x://",
            "X y://a",
        ] {
            assert!(!may_open(url), "{url}");
        }
        let offered = [Link {
            label: "a".into(),
            url: "https://example.com/a".into(),
        }];
        assert!(open("https://example.com/b", offered.iter()).is_err());
    }
}
