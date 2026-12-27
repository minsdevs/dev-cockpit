//! How much of each AI plan is used, for the desktop widget.
//!
//! Dev Cockpit asks no AI service itself and holds no credentials: a command
//! of the user's, `~/.local/bin/ai-limits --widget`, prints the numbers.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::util::{home_dir, run_cmd};

/// The command may ask several services in turn.
const TIMEOUT: Duration = Duration::from_secs(90);
const ICON_PREFIX: &str = "data:image/png;base64,";
const MAX_ICON: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiLimits {
    services: Vec<AiService>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiService {
    name: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    plan: Option<String>,
    /// When the numbers were read, in seconds since 1970.
    #[serde(default)]
    updated_at: Option<f64>,
    /// The last try to read them did not work; the numbers are older ones.
    #[serde(default)]
    failed: bool,
    limits: Vec<AiLimit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiLimit {
    /// The models it covers, when a service counts them apart.
    #[serde(default)]
    group: String,
    /// Length of the period it covers.
    #[serde(default)]
    minutes: Option<u32>,
    used_percent: f64,
    #[serde(default)]
    resets_at: Option<f64>,
}

/// `None` when the command is not installed. `fresh` skips its cache.
pub fn read(fresh: bool) -> Result<Option<AiLimits>, String> {
    let program = format!("{}/.local/bin/ai-limits", home_dir());
    if !Path::new(&program).exists() {
        return Ok(None);
    }
    let args: &[&str] = if fresh {
        &["--widget", "--refresh"]
    } else {
        &["--widget"]
    };
    let out = run_cmd(&program, args, TIMEOUT).map_err(|e| e.to_string())?;
    if !out.ok() {
        return Err("ai-limits did not answer".into());
    }
    parse(&out.stdout).map(Some)
}

fn parse(json: &str) -> Result<AiLimits, String> {
    let mut limits: AiLimits =
        serde_json::from_str(json).map_err(|_| "ai-limits gave an unknown answer")?;
    for service in &mut limits.services {
        service.icon = service
            .icon
            .take()
            .filter(|i| i.starts_with(ICON_PREFIX) && i.len() <= MAX_ICON);
        for limit in &mut service.limits {
            limit.used_percent = limit.used_percent.clamp(0.0, 100.0);
        }
    }
    Ok(limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_command_prints() {
        let limits = parse(
            r#"{"services": [{"name": "Codex", "icon": "data:image/png;base64,AA==",
                "plan": "team", "updatedAt": 1798295454.04, "failed": false,
                "limits": [{"group": "", "minutes": 300, "usedPercent": 48.0,
                            "resetsAt": 1798313454}]}]}"#,
        )
        .unwrap();
        let codex = &limits.services[0];
        assert_eq!(codex.plan.as_deref(), Some("team"));
        assert!(codex.icon.is_some());
        assert_eq!(codex.limits[0].minutes, Some(300));
        assert_eq!(codex.limits[0].resets_at, Some(1_798_313_454.0));
    }

    #[test]
    fn only_a_name_and_a_percentage_are_required() {
        let limits =
            parse(r#"{"services": [{"name": "A", "limits": [{"usedPercent": 7}]}]}"#).unwrap();
        assert_eq!(limits.services[0].limits[0].minutes, None);
        assert_eq!(limits.services[0].updated_at, None);
    }

    #[test]
    fn a_percentage_stays_in_range_and_an_icon_is_a_picture() {
        let limits = parse(
            r#"{"services": [{"name": "A", "icon": "https://example.com/a.png",
                "limits": [{"usedPercent": 130}, {"usedPercent": -4}]}]}"#,
        )
        .unwrap();
        let used: Vec<f64> = limits.services[0]
            .limits
            .iter()
            .map(|l| l.used_percent)
            .collect();
        assert_eq!(used, [100.0, 0.0]);
        assert_eq!(limits.services[0].icon, None);
    }

    #[test]
    fn anything_else_is_an_error() {
        assert!(parse("").is_err());
        assert!(parse(r#"{"claude": {}}"#).is_err());
        assert!(parse(r#"{"services": [{"name": "A"}]}"#).is_err());
    }
}
