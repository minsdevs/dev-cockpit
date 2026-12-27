//! Code Intelligence integration: hand a project over through its web UI,
//! which owns login and allowed-root checks.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::control::is_loopback_url;
use crate::scan::health::tcp_check;
use crate::util::run_cmd;

/// Vite dev server of the Code Intelligence frontend.
const CODE_INTELLIGENCE_URL: &str = "http://localhost:5173";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolLaunchResult {
    pub success: bool,
    /// The URL that was (or would be) opened.
    pub value: Option<String>,
    /// Human-readable detail on what happened.
    pub detail: String,
}

/// Open a project in Code Intelligence via browser URL.
pub fn open_code_intelligence(project_path: &str, base_url: Option<&str>) -> ToolLaunchResult {
    let base = base_url.unwrap_or(CODE_INTELLIGENCE_URL);
    let failure = |value: Option<String>, detail: String| ToolLaunchResult {
        success: false,
        value,
        detail,
    };
    let url = match import_url(project_path, base) {
        Ok(url) => url,
        Err(detail) => return failure(None, detail),
    };
    if !tcp_check(port_of(base)) {
        return failure(
            Some(url),
            format!("Code Intelligence is not running at {base}. Start it first."),
        );
    }
    match run_cmd("open", &[&url], Duration::from_secs(6)) {
        Ok(out) if out.ok() => ToolLaunchResult {
            success: true,
            value: Some(url),
            detail: format!("Opened {project_path} in Code Intelligence"),
        },
        Ok(_) => failure(Some(url), "The browser could not be opened".into()),
        Err(e) => failure(Some(url), format!("The browser could not be opened: {e}")),
    }
}

/// Import page address for a project. Only loopback servers are accepted
/// because the project path is part of the URL.
fn import_url(project_path: &str, base: &str) -> Result<String, String> {
    if !Path::new(project_path).is_dir() {
        return Err(format!("Project directory does not exist: {project_path}"));
    }
    let base = base.trim_end_matches('/');
    if !is_loopback_url(base) {
        return Err(format!(
            "Code Intelligence URL must be localhost. Got: {base}"
        ));
    }
    Ok(format!("{base}/import?path={}", url_encode(project_path)))
}

/// Port of a URL that already passed `is_loopback_url`.
fn port_of(base: &str) -> u16 {
    let default = if base.starts_with("https://") {
        443
    } else {
        80
    };
    base.trim_end_matches('/')
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
        .unwrap_or(default)
}

/// Minimal percent-encoding for URL path/query values.
/// Encodes all non-unreserved characters per RFC 3986.
pub fn url_encode(input: &str) -> String {
    let mut result = String::with_capacity(input.len() * 3);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(byte as char);
            }
            _ => result.push_str(&format!("%{byte:02X}")),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_keeps_only_unreserved_characters() {
        assert_eq!(url_encode("a-b_c.d~e/F1"), "a-b_c.d~e%2FF1");
        assert_eq!(url_encode("with space!@#$%"), "with%20space%21%40%23%24%25");
        assert_eq!(url_encode("경"), "%EA%B2%BD");
    }

    #[test]
    fn import_url_points_at_the_project() {
        assert_eq!(
            import_url("/tmp", CODE_INTELLIGENCE_URL).unwrap(),
            "http://localhost:5173/import?path=%2Ftmp"
        );
        assert_eq!(
            import_url("/tmp", "http://127.0.0.1:8080/").unwrap(),
            "http://127.0.0.1:8080/import?path=%2Ftmp"
        );
    }

    #[test]
    fn import_url_rejects_missing_projects_and_remote_hosts() {
        assert!(import_url("/nonexistent/xyz123", CODE_INTELLIGENCE_URL)
            .unwrap_err()
            .contains("does not exist"));
        for base in [
            "https://evil.com",
            "http://localhost.evil.com",
            "http://localhost@evil.com",
            "http://192.168.1.100:3000",
        ] {
            let err = import_url("/tmp", base).unwrap_err();
            assert!(err.contains("must be localhost"), "{base}: {err}");
        }
    }

    #[test]
    fn port_falls_back_to_the_scheme_default() {
        assert_eq!(port_of("http://localhost:5173"), 5173);
        assert_eq!(port_of("http://[::1]:8080/"), 8080);
        assert_eq!(port_of("https://localhost"), 443);
        assert_eq!(port_of("http://[::1]"), 80);
    }

    #[test]
    fn stopped_server_is_reported_without_opening_a_browser() {
        // Port 1 is never open, so this returns before `open` runs.
        let result = open_code_intelligence("/tmp", Some("http://localhost:1"));
        assert!(!result.success);
        assert!(result.detail.contains("not running"));
    }
}
