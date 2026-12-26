//! Config persistence: JSON file under the app config dir, atomic writes.

use crate::models::AppConfig;
use crate::util::{home_dir, now_ms};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub fn config_dir() -> PathBuf {
    PathBuf::from(home_dir())
        .join("Library/Application Support")
        .join("com.min0504.devcockpit")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Load the config, plus a notice for the user when the stored file was
/// unreadable and defaults are in use.
pub fn load() -> (AppConfig, Option<String>) {
    let path = config_path();
    let (mut cfg, notice) = match fs::read_to_string(&path) {
        Ok(text) => parse_or_set_aside(&path, &text),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let fresh = AppConfig {
                roots: default_roots(),
                ..AppConfig::default()
            };
            let _ = save(&fresh);
            (fresh, None)
        }
        Err(e) => (
            AppConfig::default(),
            Some(format!("settings could not be read ({e}), using defaults")),
        ),
    };
    if cfg.roots.is_empty() {
        cfg.roots = default_roots();
    }
    cfg.sanitize();
    (cfg, notice)
}

/// Parse the stored settings. A broken file is copied next to the original
/// first, because the next save overwrites it.
fn parse_or_set_aside(path: &Path, text: &str) -> (AppConfig, Option<String>) {
    match serde_json::from_str(text) {
        Ok(cfg) => (cfg, None),
        Err(e) => {
            let copy = path.with_extension(format!("json.corrupt-{}", now_ms()));
            let kept = match fs::copy(path, &copy) {
                Ok(_) => format!(
                    "old file kept as {}",
                    copy.file_name().unwrap_or_default().to_string_lossy()
                ),
                Err(copy_error) => format!("old file could not be copied: {copy_error}"),
            };
            (
                AppConfig::default(),
                Some(format!(
                    "settings are damaged ({e}), using defaults; {kept}"
                )),
            )
        }
    }
}

pub fn save(cfg: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create config dir: {e}"))?;
    let tmp = dir.join("config.json.tmp");
    let body = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&tmp, body).map_err(|e| format!("write config: {e}"))?;
    fs::rename(&tmp, config_path()).map_err(|e| format!("commit config: {e}"))?;
    Ok(())
}

/// First-run default project roots: whichever common dev dirs exist.
pub fn default_roots() -> Vec<String> {
    let home = home_dir();
    ["Dev", "Developer", "Projects", "Code", "repos", "workspace"]
        .iter()
        .map(|d| format!("{home}/{d}"))
        .filter(|p| fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_settings_are_kept_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "{\"roots\": [").unwrap();
        let (cfg, notice) = parse_or_set_aside(&path, "{\"roots\": [");
        assert_eq!(cfg, AppConfig::default());
        assert!(notice.unwrap().contains("config.json.corrupt-"));
        let copies: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(
            fs::read_to_string(copies[0].path()).unwrap(),
            "{\"roots\": ["
        );
    }

    #[test]
    fn valid_settings_raise_no_notice() {
        let (cfg, notice) = parse_or_set_aside(Path::new("/unused"), r#"{"pollIntervalMs":5000}"#);
        assert_eq!(cfg.poll_interval_ms, 5000);
        assert!(notice.is_none());
    }
}
