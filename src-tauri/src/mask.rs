//! Secret masking for logs, timeline events and diagnostic bundles.
//!
//! Text only ever leaves the app (clipboard, diagnostic file) after passing
//! through here, so the rules lean towards hiding too much. Everything that
//! is not a secret keeps its exact spacing.

use std::sync::OnceLock;

use regex::{Captures, Regex};

const REDACTED: &str = "<redacted>";

struct Rules {
    private_key: Regex,
    url_password: Regex,
    header: Regex,
    key_value: Regex,
    spaced_value: Regex,
    bearer: Regex,
    known_token: Regex,
}

fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        let re = |pattern: &str| Regex::new(pattern).expect("valid masking pattern");
        // Quotes around keys and values may be escaped (JSON inside a log line).
        let value = r#"(?:\\?"(?:[^"\\]|\\[^"])*\\?"|'[^']*'|[^\s,;&}\]]+)"#;
        let name = r"(?:password|passwd|passphrase|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credential|비밀번호|암호)";
        Rules {
            private_key: re(
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
            ),
            url_password: re(r"(?i)([a-z][a-z0-9+.-]*://[^\s:/@]*):[^\s/@]+@"),
            // Cookies run to the end of the line; an auth header is one
            // scheme plus one credential.
            header: re(&format!(
                r#"(?im)\b((?:set-)?cookie["'\\]*\s*[:=]\s*)(?:\\?"[^"]*"|[^\r\n]+)|\b((?:proxy-)?authorization["'\\]*\s*[:=]\s*)(?:(?:bearer|basic|digest|token)\s+\S+|{value})"#
            )),
            key_value: re(&format!(
                r#"(?i)([a-z0-9_.-]*{name}[a-z0-9_.-]*)(["'\\]*\s*[:=]\s*)({value})"#
            )),
            spaced_value: re(&format!(r"(?i)(-{{0,2}}[a-z0-9_-]*{name})(\s+)(\S+)")),
            bearer: re(r"(?i)\b(bearer\s+)[a-z0-9._~+/=-]+"),
            known_token: re(concat!(
                r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}",
                r"|glpat-[A-Za-z0-9_-]{16,}|sk-[A-Za-z0-9_-]{16,}",
                r"|[srp]k_(?:live|test)_[A-Za-z0-9]{10,}|whsec_[A-Za-z0-9]{16,}",
                r"|xox[abeoprs]-[A-Za-z0-9-]{10,}|AIza[A-Za-z0-9_-]{30,}",
                r"|hf_[A-Za-z0-9]{20,}|npm_[A-Za-z0-9]{30,}|(?:AKIA|ASIA)[A-Z0-9]{16}",
                r"|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?)",
            )),
        }
    })
}

/// Replace every recognizable secret in `input` with `<redacted>`.
pub fn mask_secrets(input: &str) -> String {
    let r = rules();
    let text = r.private_key.replace_all(input, REDACTED);
    let text = r
        .url_password
        .replace_all(&text, format!("${{1}}:{REDACTED}@"));
    let text = r
        .header
        .replace_all(&text, format!("${{1}}${{2}}{REDACTED}"));
    let text = r.key_value.replace_all(&text, |c: &Captures| {
        // `max_tokens=4096` is a count, not a credential.
        if c[1].to_ascii_lowercase().ends_with("tokens") && c[3].bytes().all(|b| b.is_ascii_digit())
        {
            return c[0].to_string();
        }
        format!("{}{}{REDACTED}", &c[1], &c[2])
    });
    let text = r.spaced_value.replace_all(&text, |c: &Captures| {
        // `--password hunter2` always; in prose ("token expired") only when
        // the next word looks like a credential.
        let value = &c[3];
        let looks_secret =
            value.len() >= 8 && value.bytes().any(|b| b.is_ascii_digit()) || value.len() >= 20;
        if c[1].starts_with('-') || looks_secret {
            format!("{}{}{REDACTED}", &c[1], &c[2])
        } else {
            c[0].to_string()
        }
    });
    let text = r.bearer.replace_all(&text, format!("${{1}}{REDACTED}"));
    r.known_token.replace_all(&text, REDACTED).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hides(input: &str, secrets: &[&str]) -> String {
        let masked = mask_secrets(input);
        for secret in secrets {
            assert!(!masked.contains(secret), "{secret} leaked: {masked}");
        }
        assert_eq!(mask_secrets(&masked), masked, "masking must be stable");
        masked
    }

    #[test]
    fn masks_common_secret_shapes() {
        let masked = hides(
            "TOKEN=abc password:xyz Authorization: Bearer qwerty SAFE=value",
            &["abc", "xyz", "qwerty"],
        );
        assert!(masked.contains("SAFE=value"));
    }

    #[test]
    fn masks_json_and_escaped_json() {
        let masked = hides(
            r#"{"user":"kim","password": "hunter two","port":5432}"#,
            &["hunter", "two"],
        );
        assert!(masked.contains(r#""user":"kim""#));
        assert!(masked.contains(r#""port":5432"#));
        hides(r#"body={\"password\":\"s3cr3t\",\"ok\":true}"#, &["s3cr3t"]);
        hides(r#"{'api_key': 'fake-value'}"#, &["fake-value"]);
    }

    #[test]
    fn masks_url_passwords_but_keeps_the_rest() {
        assert_eq!(
            hides("DATABASE_URL=postgres://user:pa55@db:5432/app", &["pa55"]),
            "DATABASE_URL=postgres://user:<redacted>@db:5432/app"
        );
        hides("connecting redis://:pa55@localhost:6379", &["pa55"]);
        let plain = "GET http://localhost:5173/users/@me 200";
        assert_eq!(mask_secrets(plain), plain);
    }

    #[test]
    fn masks_headers_to_the_end_of_the_credential() {
        let masked = hides("Cookie: a=1; session=zzz\nnext line", &["a=1", "zzz"]);
        assert!(masked.ends_with("\nnext line"));
        hides("set-cookie: sid=zzz; HttpOnly", &["zzz"]);
        hides("authorization: Basic dXNlcjpwYXNz", &["dXNlcjpwYXNz"]);
        hides(r#""Authorization": "Bearer zzz.yyy""#, &["zzz", "yyy"]);
    }

    #[test]
    fn masks_known_token_formats_anywhere() {
        // Assembled at run time so no scanner mistakes these for real keys.
        let body = "a1B2".repeat(10);
        for prefix in [
            "ghp_",
            "github_pat_",
            "glpat-",
            "sk-",
            "sk_live_",
            "xoxb-",
            "AIza",
            "hf_",
            "npm_",
        ] {
            hides(&format!("using {prefix}{body} now"), &[&body]);
        }
        hides(
            &format!("id {}{}", "AKIA", "ABCD1234".repeat(2)),
            &["ABCD1234"],
        );
        hides(&format!("jwt eyJ{body}.{body}.{body}"), &[&body]);
    }

    #[test]
    fn masks_flags_korean_keys_and_private_keys() {
        hides("psql --password hunter --host db", &["hunter"]);
        hides("비밀번호: 가나다라", &["가나다라"]);
        let masked = hides(
            "x\n-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----\ny",
            &["MIIabc"],
        );
        assert_eq!(masked, "x\n<redacted>\ny");
    }

    #[test]
    fn leaves_ordinary_logs_untouched() {
        for line in [
            "  VITE v7.0.4  ready in 312 ms",
            "max_tokens=4096 temperature=0.2",
            "token expired, please sign in",
            "Started pid 4242: npm run dev",
            "\tat main (src/index.ts:10:5)",
        ] {
            assert_eq!(mask_secrets(line), line);
        }
    }
}
