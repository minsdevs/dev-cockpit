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
    private_key_end: Regex,
    url_password: Regex,
    webhook: Regex,
    signed_query: Regex,
    header: Regex,
    passphrase: Regex,
    key_value: Regex,
    short_key: Regex,
    spaced_value: Regex,
    cli_password: Regex,
    port_mapping: Regex,
    test_counts: Regex,
    one_time_code: Regex,
    bearer: Regex,
    known_token: Regex,
}

fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        let re = |pattern: &str| Regex::new(pattern).expect("valid masking pattern");
        // Quotes around keys and values may be escaped (JSON inside a log line).
        let value = r#"(?:\\?"(?:[^"\\]|\\[^"])*\\?"|'[^']*'|[^\s,;&}\]]+)"#;
        let name = r"(?:password|passwd|passphrase|pwd|secret|token|(?:api|access|private|account|signing|encryption|master|auth|session)[_-]?key|credential|비밀번호|암호)";
        Rules {
            private_key: re(
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
            ),
            private_key_end: re(r"-----END [A-Z ]*PRIVATE KEY-----"),
            // Up to the last `@`: a password may itself hold `@` or `/`.
            url_password: re(r#"(?i)([a-z][a-z0-9+.-]*://[^\s:/@\["'<>]*):([^\s"'<>]+)@"#),
            // The path of an incoming webhook is its only credential.
            webhook: re(concat!(
                r"(?i)(https?://(?:hooks\.slack(?:-gov)?\.com/(?:services|workflows|triggers)/",
                r"|(?:[a-z]+\.)?discord(?:app)?\.com/api/(?:v\d+/)?webhooks/",
                r"|[a-z0-9.-]+\.webhook\.office\.com/",
                r"|api\.telegram\.org/(?:file/)?bot))",
                r#"[^\s"'<>\\)\]]+"#,
            )),
            signed_query: re(
                r#"(?i)([?&](?:sig|signature|x-(?:amz|goog)-(?:signature|credential))=)[^\s&"'<>#]+"#,
            ),
            // Cookies run to the end of the line; an auth header is one
            // scheme plus one credential.
            header: re(&format!(
                r#"(?im)\b((?:set-)?cookie["'\\]*\s*[:=]\s*)(?:\\?"[^"]*"|[^\r\n]+)|\b((?:proxy-)?authorization["'\\]*\s*[:=]\s*)(?:(?:bearer|basic|digest|token)\s+\S+|{value})"#
            )),
            // Unquoted passphrases may hold spaces: `password: correct horse`.
            passphrase: re(
                r#"(?i)([a-z0-9_.-]*(?:password|passwd|passphrase|pwd|비밀번호|암호)["'\\]*\s*[:=][ \t]+)([^\s"'\\][^\r\n]*)"#,
            ),
            key_value: re(&format!(
                r#"(?i)([a-z0-9_.-]*{name}[a-z0-9_.-]*)(["'\\]*\s*[:=]\s*)({value})"#
            )),
            // Short names only count as a whole word, so `bypass=` stays.
            short_key: re(&format!(
                r#"(?i)((?:^|[^a-z0-9_.-])(?:[a-z0-9]+[_.-])*(?:pass|auth|sid|sess(?:ion)?[_-]?id|[a-z]+sessid|jsessionid))(["'\\]*\s*[:=]\s*)({value})"#
            )),
            spaced_value: re(&format!(r"(?i)(-{{0,2}}[a-z0-9_-]*{name})(\s+)(\S+)")),
            cli_password: re(concat!(
                r"(\b(?:mysql|mariadb)[a-z-]*\b[^\r\n|;&]*?\s-p",
                r"|\bsshpass\b[^\r\n|;&]*?\s-p\s*",
                r"|\b(?:docker|podman) login\b[^\r\n|;&]*?\s-p\s*",
                r"|\bredis-cli\b[^\r\n|;&]*?\s-a\s*",
                r#"|\bcurl\b[^\r\n|;]*?\s(?:-u|--user)[\s=]*["']?[^\s:"']+:)"#,
                r"(\S+)",
            )),
            port_mapping: re(
                r"^(?:[\d.]+:|\[[0-9a-fA-F:]+\]:)?[\d-]*:[\d-]+(?:/(?:tcp|udp|sctp))?$",
            ),
            test_counts: re(r"(?i)\b(?:fail(?:ed|ures?)?|skip(?:ped)?|total)\b"),
            one_time_code: re(
                r#"(?i)((?:\b(?:verification|one[ -]?time|2fa|mfa|security|login|auth(?:entication)?|sms)[ _-]?(?:code|pin|passcode)|\b(?:otp|passcode)|인증\s?(?:번호|코드))["'\\]*\s*(?:is\b|은|는|[:=])?[\s"'\\]*)(?:[a-z]-)?\d{3}(?:[ -]\d{3,4}|\d{1,5})\b"#,
            ),
            bearer: re(r"(?i)\b(bearer\s+)[a-z0-9._~+/=-]+"),
            known_token: re(concat!(
                r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}",
                r"|glpat-[A-Za-z0-9_-]{16,}|sk-[A-Za-z0-9_-]{16,}",
                r"|[srp]k_(?:live|test)_[A-Za-z0-9]{10,}|whsec_[A-Za-z0-9]{16,}",
                r"|xox[abeoprs]-[A-Za-z0-9-]{10,}|AIza[A-Za-z0-9_-]{30,}",
                r"|hf_[A-Za-z0-9]{20,}|npm_[A-Za-z0-9]{30,}|(?:AKIA|ASIA)[A-Z0-9]{16}",
                r"|ya29\.[A-Za-z0-9_-]{10,}|GOCSPX-[A-Za-z0-9_-]{10,}|1//0[A-Za-z0-9_-]{20,}",
                r"|SG\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|xapp-[A-Za-z0-9-]{10,}",
                r"|dckr_pat_[A-Za-z0-9_-]{16,}|pypi-[A-Za-z0-9_-]{16,}|shp(?:at|ss|pa|ca)_[A-Za-z0-9]{16,}",
                r"|apify_api_[A-Za-z0-9]{16,}|lin_api_[A-Za-z0-9]{16,}|sbp_[a-z0-9]{20,}|sb_secret_[A-Za-z0-9_-]{16,}",
                r"|(?:bot)?\d{8,12}:[A-Za-z0-9_-]{30,}",
                r"|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?)",
            )),
        }
    })
}

/// Long, or medium with a digit: more likely a credential than a word.
fn looks_secret(value: &str) -> bool {
    value.len() >= 8 && value.bytes().any(|b| b.is_ascii_digit()) || value.len() >= 20
}

/// Values that show a state or a count (`auth=true`, `pass: 12`).
fn is_plain_state(value: &str) -> bool {
    let value = value.trim_matches(['"', '\'', '\\']).to_ascii_lowercase();
    value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit())
        || matches!(
            value.as_str(),
            "true"
                | "false"
                | "null"
                | "none"
                | "undefined"
                | "ok"
                | "yes"
                | "no"
                | "on"
                | "off"
                | "enabled"
                | "disabled"
                | "required"
                | "optional"
                | "failed"
                | "success"
        )
}

/// `GET /callback?auth=github` names who signs the user in.
fn is_auth_provider(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "github"
            | "gitlab"
            | "google"
            | "apple"
            | "microsoft"
            | "facebook"
            | "twitter"
            | "discord"
            | "kakao"
            | "naver"
            | "oauth"
            | "oauth2"
            | "oidc"
            | "saml"
            | "sso"
            | "basic"
            | "bearer"
            | "jwt"
    )
}

/// Bytes of an unquoted passphrase at the start of `rest`. It ends at a
/// separator, at the next `key=value` pair, or with the line.
fn passphrase_len(rest: &str) -> usize {
    if rest.starts_with(REDACTED) {
        return 0;
    }
    let mut end = 0;
    for word in rest.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        if end > 0 && bare.contains(['=', ':']) {
            break;
        }
        let kept = bare.trim_end_matches([',', ';', '&', '}', ']', ')']);
        if kept.len() < bare.len() {
            return end + kept.len();
        }
        end += word.len();
    }
    rest[..end].trim_end().len()
}

/// Masks a log that arrives line by line, where a private key spans many.
#[derive(Debug, Clone, Default)]
pub struct LineMasker {
    /// Lines left in which the end of an open key block may still come.
    key_lines_left: usize,
}

impl LineMasker {
    /// A 16384-bit key has about 200 lines. A log that merely mentions the
    /// start of a key must not stay hidden forever.
    const MAX_KEY_LINES: usize = 250;

    pub fn mask(&mut self, line: &str) -> String {
        if self.key_lines_left > 0 {
            let Some(end) = key_end(line) else {
                self.key_lines_left -= 1;
                return REDACTED.to_string();
            };
            self.key_lines_left = 0;
            return format!("{REDACTED}{}", self.mask(&line[end..]));
        }
        let open = rules()
            .private_key
            .find_iter(line)
            .last()
            .is_some_and(|m| key_end(m.as_str()).is_none());
        if open {
            self.key_lines_left = Self::MAX_KEY_LINES;
        }
        mask_secrets(line)
    }
}

/// Where the closing line of a private key ends.
fn key_end(text: &str) -> Option<usize> {
    rules().private_key_end.find(text).map(|m| m.end())
}

/// Replace every recognizable secret in `input` with `<redacted>`.
pub fn mask_secrets(input: &str) -> String {
    let r = rules();
    let text = r.private_key.replace_all(input, REDACTED);
    let text = r.url_password.replace_all(&text, |c: &Captures| {
        // `localhost:5173/users/@me` is a port and a path, not a password.
        let digits = c[2].bytes().take_while(u8::is_ascii_digit).count();
        let after = c[2].as_bytes().get(digits);
        if (1..=5).contains(&digits) && matches!(after, Some(b'/' | b'?' | b'#')) {
            return c[0].to_string();
        }
        format!("{}:{REDACTED}@", &c[1])
    });
    let text = r.webhook.replace_all(&text, format!("${{1}}{REDACTED}"));
    let text = r
        .signed_query
        .replace_all(&text, format!("${{1}}{REDACTED}"));
    let text = r
        .header
        .replace_all(&text, format!("${{1}}${{2}}{REDACTED}"));
    let text = r.passphrase.replace_all(&text, |c: &Captures| {
        let len = passphrase_len(&c[2]);
        if len == 0 {
            return c[0].to_string();
        }
        format!("{}{REDACTED}{}", &c[1], &c[2][len..])
    });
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
        if c[1].starts_with('-') || looks_secret(&c[3]) {
            format!("{}{}{REDACTED}", &c[1], &c[2])
        } else {
            c[0].to_string()
        }
    });
    let has_test_counts = r.test_counts.is_match(&text);
    let text = r.short_key.replace_all(&text, |c: &Captures| {
        // `auth: signing in` is a log prefix; `DB_PASS=x` and `"auth":"x"` are not.
        let is_prefix = c[2].starts_with(':') && c[2].len() > 1;
        let is_auth = c[1].to_ascii_lowercase().ends_with("auth");
        let is_bare = !c[1].trim_start().contains(['_', '.', '-']);
        if is_plain_state(&c[3]) || is_prefix && (is_auth || is_bare) && !looks_secret(&c[3]) {
            return c[0].to_string();
        }
        // `test pass=1200 fail=0` counts tests.
        let is_count = !is_auth && has_test_counts && c[3].bytes().all(|b| b.is_ascii_digit());
        if is_bare && (is_count || is_auth && is_auth_provider(&c[3])) {
            return c[0].to_string();
        }
        format!("{}{}{REDACTED}", &c[1], &c[2])
    });
    let text = r.cli_password.replace_all(&text, |c: &Captures| {
        // `docker run --name mysql -p3306:3306` maps a port.
        if r.port_mapping.is_match(&c[2]) {
            return c[0].to_string();
        }
        format!("{}{REDACTED}", &c[1])
    });
    let text = r
        .one_time_code
        .replace_all(&text, format!("${{1}}{REDACTED}"));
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
    fn masks_a_key_that_arrives_line_by_line() {
        let mut masker = LineMasker::default();
        let body = "QUJD".repeat(16);
        let log = [
            "loading".to_string(),
            "web | -----BEGIN RSA PRIVATE KEY-----".to_string(),
            format!("web | {body}"),
            format!("web | {body}"),
            "web | -----END RSA PRIVATE KEY----- TOKEN=abcd".to_string(),
            "listening on 3000".to_string(),
        ];
        let masked: Vec<String> = log.iter().map(|l| masker.mask(l)).collect();
        assert_eq!(masked[0], log[0]);
        assert_eq!(masked[5], log[5]);
        let hidden = masked[1..5].join("\n");
        for secret in ["QUJD", "PRIVATE KEY", "abcd"] {
            assert!(!hidden.contains(secret), "{secret} leaked: {hidden}");
        }

        // A whole key on one line leaves nothing open.
        let mut masker = LineMasker::default();
        masker.mask("-----BEGIN PRIVATE KEY-----\\nabc\\n-----END PRIVATE KEY-----");
        assert_eq!(masker.mask("ready"), "ready");

        // A mere mention hides what follows for a while only.
        masker.mask("no -----BEGIN PRIVATE KEY----- in file");
        for _ in 0..LineMasker::MAX_KEY_LINES {
            assert_eq!(masker.mask("ready"), REDACTED);
        }
        assert_eq!(masker.mask("ready"), "ready");
    }

    #[test]
    fn masks_short_key_names() {
        // A number is a count only next to other counts.
        hides("pass=482913", &["482913"]);
        hides("DB_PASS=482913 total", &["482913"]);
        hides("REDIS_AUTH=github", &["github"]);
        for (line, secret) in [
            ("DB_PASS=hunter2", "hunter2"),
            ("db.pass: hunter", "hunter"),
            ("REDIS_AUTH=qwerty", "qwerty"),
            (r#"{"pass":"qwerty","ok":true}"#, "qwerty"),
            ("GET /cb?session_id=9f8e7d6c", "9f8e7d6c"),
            ("connect.sid=s%3Aabcdef", "abcdef"),
            ("PHPSESSID=abcdef", "abcdef"),
            (
                "AccountName=x;AccountKey=Zm9vYmFy/abc+==;EndpointSuffix=core",
                "Zm9vYmFy",
            ),
        ] {
            hides(line, &[secret]);
        }
        assert!(hides("a DB_PASS=x1y2 PORT=5432", &["x1y2"]).ends_with("PORT=5432"));
    }

    #[test]
    fn masks_webhooks_signed_urls_and_one_time_codes() {
        // Assembled at run time so no scanner mistakes these for real keys.
        let body = "a1B2".repeat(9);
        for prefix in [
            "https://hooks.slack.com/services/T000/B000/",
            "https://discord.com/api/webhooks/1234/",
            "https://discordapp.com/api/v10/webhooks/1234/",
            "https://api.telegram.org/bot123456789:",
            "https://acct.blob.core.windows.net/c/f?sv=2024&sig=",
            "https://b.s3.amazonaws.com/k?X-Amz-Signature=",
            "ya29.",
            "GOCSPX-",
            "123456789:",
        ] {
            hides(&format!("POST {prefix}{body} 200"), &[&body]);
        }
        hides(&format!("key SG.{body}.{body}"), &[&body]);
        hides("Your verification code: 482913", &["482913"]);
        hides("otp=482913 sent", &["482913"]);
        hides("인증번호는 482913 입니다", &["482913"]);
    }

    #[test]
    fn masks_passwords_with_separators_inside() {
        assert_eq!(
            hides(
                "url postgres://u:p@ss/w0rd@db:5432/app",
                &["ss/w0rd", "p@ss"]
            ),
            "url postgres://u:<redacted>@db:5432/app"
        );
        assert_eq!(
            hides(
                "password: correct horse battery user=kim",
                &["correct", "horse", "battery"]
            ),
            "password: <redacted> user=kim"
        );
        assert_eq!(
            hides("{password: hunter, port: 80}", &["hunter"]),
            "{password: <redacted>, port: 80}"
        );
    }

    #[test]
    fn masks_command_line_passwords() {
        for line in [
            "mysql -u root -phunter app",
            "mysqldump -phunter app > x.sql",
            "sshpass -p hunter ssh host",
            "docker login -u kim -p hunter ghcr.io",
            "redis-cli -h db -a hunter ping",
            "curl -s -u kim:hunter https://example.com",
        ] {
            hides(line, &["hunter"]);
        }
    }

    #[test]
    fn leaves_ordinary_logs_untouched() {
        for line in [
            "auth: signing in user kim",
            "auth=true bypass=1 compass: north",
            "Tests pass: 12, fail: 0",
            "docker run --name mysql -p3306:3306 mysql:8",
            "docker run --name mysql -p127.0.0.1:3306:3306 mysql:8",
            "docker run --name mysql -p[::1]:3306:3306/tcp mysql:8",
            "test pass=1200 fail=0",
            "GET /callback?auth=github&next=/projects",
            "docker run -p 8080:80 nginx",
            "http://localhost:5173/@vite/client",
            "http://[::1]:5173/@fs/app/main.ts",
            "10:42:07 status code 404 for /login",
            "security: 3 packages updated",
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
