//! Lodestash's log files (release review M8): where each binary keeps one, what never goes in one,
//! and the record a panic leaves.
//!
//! A release build of the app has no console, so `stderr` goes nowhere and a crash used to leave
//! nothing behind. Both binaries now also write a daily file — `lodestash-app.<date>.log` and
//! `lodestash-mcp.<date>.log` — and keep the last [`KEEP_FILES`] of each. The date is UTC's, as
//! are the times on the lines: `tracing-appender` rotates at UTC midnight.
//!
//! - **Where** ([`logs_dir_from`]): `%LOCALAPPDATA%\Lodestash\logs` for the person's own app; a
//!   process under a `LODESTASH_*` profile override keeps its logs inside that profile, or keeps
//!   none — never in the person's folder.
//! - **What never goes in** ([`redact`]): tokens, API keys, the session cookie, the sign-in code,
//!   the handshake's token. The code does not log them (`lodestash-api/tests/no_secret_in_logs.rs`
//!   proves it at the most verbose level); every line is scrubbed again on its way to the file and
//!   to `stderr`, so a secret that reaches a log line by accident still does not reach the disk.
//! - **A panic** ([`install_panic_hook`]): its message, thread, location and backtrace are written
//!   to the log before the default hook runs, so a crash leaves its reason in the file.
//! - **`stdout` is never written** — it is `lodestash-mcp`'s MCP channel.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Once;

use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// A folder to keep the log files in instead of the one [`logs_dir_from`] would choose.
pub const LOGS_DIR_ENV: &str = "LODESTASH_LOGS_DIR";
/// How many daily files of each binary are kept: a week.
pub const KEEP_FILES: usize = 7;
/// Every log file's extension.
pub const FILE_SUFFIX: &str = "log";
/// What stands where a secret was.
pub const REDACTED: &str = "[redacted]";

/// The overrides that make a process another profile than the person's app — the same four the
/// desktop's `boot::Profile` reads (a test, the web gate, a fixture catalog).
const PROFILE_OVERRIDES: [&str; 4] = [
    "LODESTASH_CATALOG",
    "LODESTASH_CONFIG_DIR",
    "LODESTASH_CACHE_DIR",
    "LODESTASH_ENGINE_JSON",
];

/// Which binary is logging: each has its own files in the one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// `lodestash-desktop`: the window, `--serve`, `--background`.
    App,
    /// `lodestash-mcp`.
    Mcp,
}

impl Process {
    /// The file name before the date. Neither is a prefix of the other, so one binary's pruning
    /// never counts — or removes — the other's files.
    pub fn file_prefix(self) -> &'static str {
        match self {
            Self::App => "lodestash-app",
            Self::Mcp => "lodestash-mcp",
        }
    }
}

/// Where this process keeps its log files, decided from the environment `var` reads, the OS's
/// local data folder and the person's own handshake file (`LODESTASH_ENGINE_JSON` naming it is
/// not an override: `lodestash-mcp` names it to every app it launches).
///
/// 1. `LODESTASH_LOGS_DIR`, when set.
/// 2. Under an overridden profile, inside it: `<LODESTASH_CONFIG_DIR>/logs`, else
///    `<LODESTASH_CACHE_DIR>/logs`; with only the catalog or the handshake overridden there is no
///    such place, and **no file** (`None`) — never the person's folder.
/// 3. Otherwise the person's own: `<local data>/Lodestash/logs` (`%LOCALAPPDATA%` on Windows,
///    which the uninstaller's "Delete the application data" removes).
pub fn logs_dir_from(
    var: impl Fn(&str) -> Option<OsString>,
    local_data: Option<PathBuf>,
    platform_handshake: Option<&Path>,
) -> Option<PathBuf> {
    let set = |name: &str| {
        var(name)
            .filter(|v| !v.is_empty())
            .filter(|v| name != "LODESTASH_ENGINE_JSON" || platform_handshake != Some(Path::new(v)))
    };
    if let Some(dir) = set(LOGS_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = set("LODESTASH_CONFIG_DIR").or_else(|| set("LODESTASH_CACHE_DIR")) {
        return Some(PathBuf::from(dir).join("logs"));
    }
    if PROFILE_OVERRIDES.iter().any(|name| set(name).is_some()) {
        return None;
    }
    Some(local_data?.join("Lodestash").join("logs"))
}

/// [`logs_dir_from`] for this process.
pub fn logs_dir(platform_handshake: Option<&Path>) -> Option<PathBuf> {
    logs_dir_from(
        |name| std::env::var_os(name),
        dirs::data_local_dir(),
        platform_handshake,
    )
}

// ── What never goes in a log ────────────────────────────────────────────────────────────────────

/// Names whose value is a secret wherever they appear as `name=value`, `name: value` or
/// `"name":"value"` — a token of any kind (`token`, `mcp_token`, `x-lodestash-token`), an API key,
/// the session cookie, an `Authorization` or `Cookie` header.
const SECRET_KEYS: [&str; 8] = [
    "token",
    "api_key",
    "apikey",
    "secret",
    "password",
    "lodestash_session",
    "authorization",
    "cookie",
];

/// Names whose value is a secret only as a URL query parameter (`?code=` / `&code=`: the UI's
/// one-time sign-in code). Elsewhere `code` is an error code and stays readable.
const QUERY_KEYS: [&str; 1] = ["code"];

/// The shortest run after `sk-` read as an API key (OpenAI-style keys are far longer).
const SK_MIN: usize = 16;

/// The prefixes of the app's own tokens: the MCP server's access token and an agent
/// destination's own token (64 hex digits after each).
const APP_TOKEN_PREFIXES: [&str; 2] = ["lode-mcp-", "lode-dst-"];
/// The shortest run after one read as a token.
const APP_TOKEN_MIN: usize = 16;

fn starts_with_ci(hay: &[u8], needle: &str) -> bool {
    hay.len() >= needle.len() && hay[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

fn ends_value(b: u8) -> bool {
    b.is_ascii_whitespace() || b"\"'&;,})]>".contains(&b)
}

/// Where the value that starts at `at` ends.
fn value_end(b: &[u8], at: usize) -> usize {
    b[at..]
        .iter()
        .position(|&c| ends_value(c))
        .map_or(b.len(), |n| at + n)
}

/// After a secret's name at `at`: the separator (`=` or `:`, a closing quote and spaces allowed
/// around it), then an opening quote or Rust's `Some(` — where the value starts. `None` when what
/// follows the name is not a separator (`token_set`, `tokens`, "the secret store").
fn value_start(b: &[u8], mut at: usize) -> Option<usize> {
    if at < b.len() && (b[at] == b'"' || b[at] == b'\'') {
        at += 1;
    }
    while at < b.len() && b[at] == b' ' {
        at += 1;
    }
    if at >= b.len() || (b[at] != b'=' && b[at] != b':') {
        return None;
    }
    at += 1;
    while at < b.len() && b[at] == b' ' {
        at += 1;
    }
    if starts_with_ci(&b[at..], "some(") {
        at += 5;
    }
    if at < b.len() && (b[at] == b'"' || b[at] == b'\'') {
        at += 1;
    }
    Some(at)
}

/// `text` with every secret's value replaced by [`REDACTED`] — borrowed when there was none.
///
/// Recognised: a value after a [`SECRET_KEYS`] name and `=` or `:` (quoted or not, Rust's Debug
/// and JSON forms alike); `Bearer <value>`; `?code=` / `&code=` in a URL; an `sk-…` key; the
/// app's own `lode-mcp-…` and `lode-dst-…` tokens, named or not (ADR-0044). A value
/// ends at whitespace or `"` `'` `&` `;` `,` `}` `)` `]` `>`. It reads names, not values, so a
/// secret that appears with no name in front of it is not recognised — which is why nothing
/// logs one in the first place.
pub fn redact(text: &str) -> Cow<'_, str> {
    let b = text.as_bytes();
    let mut out: Option<String> = None;
    let (mut copied, mut i) = (0usize, 0usize);
    let replace = |out: &mut Option<String>, copied: &mut usize, from: usize, to: usize| {
        let o = out.get_or_insert_with(|| String::with_capacity(text.len()));
        o.push_str(&text[*copied..from]);
        o.push_str(REDACTED);
        *copied = to;
    };
    while i < b.len() {
        let rest = &b[i..];
        let after_word = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        // `Bearer <value>` — an Authorization header, however it is printed.
        if after_word && starts_with_ci(rest, "bearer ") {
            let mut at = i + 7;
            while at < b.len() && b[at] == b' ' {
                at += 1;
            }
            let end = value_end(b, at);
            if end > at && !text[at..].starts_with(REDACTED) {
                replace(&mut out, &mut copied, at, end);
            }
            i = end.max(i + 1);
            continue;
        }
        // An `sk-…` API key, named or not.
        if after_word && starts_with_ci(rest, "sk-") {
            let run = rest[3..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-' || **c == b'_')
                .count();
            if run >= SK_MIN {
                replace(&mut out, &mut copied, i, i + 3 + run);
                i += 3 + run;
                continue;
            }
        }
        // The app's own tokens, named or not: the MCP server's (`lode-mcp-…`) and an agent
        // destination's (`lode-dst-…`, ADR-0044).
        if after_word {
            if let Some(prefix) = APP_TOKEN_PREFIXES.iter().find(|p| starts_with_ci(rest, p)) {
                let run = rest[prefix.len()..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .count();
                if run >= APP_TOKEN_MIN {
                    replace(&mut out, &mut copied, i, i + prefix.len() + run);
                    i += prefix.len() + run;
                    continue;
                }
            }
        }
        let query = i > 0 && (b[i - 1] == b'?' || b[i - 1] == b'&');
        let key = SECRET_KEYS
            .iter()
            .chain(QUERY_KEYS.iter().filter(|_| query))
            .find(|k| starts_with_ci(rest, k));
        if let Some(key) = key {
            if let Some(at) = value_start(b, i + key.len()) {
                // `Authorization: Bearer x`: the scheme stays, the credential is the next turn's.
                if starts_with_ci(&b[at..], "bearer ") || starts_with_ci(&b[at..], "basic ") {
                    let scheme = if starts_with_ci(&b[at..], "basic ") {
                        6
                    } else {
                        0
                    };
                    if scheme > 0 {
                        let end = value_end(b, at + scheme);
                        if end > at + scheme {
                            replace(&mut out, &mut copied, at + scheme, end);
                        }
                        i = end;
                    } else {
                        i = at;
                    }
                    continue;
                }
                let end = value_end(b, at);
                if end > at && !text[at..].starts_with(REDACTED) {
                    replace(&mut out, &mut copied, at, end);
                }
                i = end.max(i + 1);
                continue;
            }
        }
        i += 1;
    }
    match out {
        None => Cow::Borrowed(text),
        Some(mut o) => {
            o.push_str(&text[copied..]);
            Cow::Owned(o)
        }
    }
}

/// A writer that passes each write through [`redact`]. The formatter writes one whole event per
/// call, so a secret is never split across two writes.
pub struct Redacting<W>(pub W);

impl<W: Write> Write for Redacting<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.write_all(redact(&text).as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// [`Redacting`] for every writer `M` makes.
pub struct Redact<M>(pub M);

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Redact<M> {
    type Writer = Redacting<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        Redacting(self.0.make_writer())
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> Self::Writer {
        Redacting(self.0.make_writer_for(meta))
    }
}

// ── The file ────────────────────────────────────────────────────────────────────────────────────

/// `process`'s daily file in `dir` — created with the folder when missing, each event written
/// straight through (no buffer, no background thread: what was logged before a crash is on disk),
/// scrubbed by [`redact`]. The appender removes this binary's oldest files past [`KEEP_FILES`]
/// when it opens (every start, so an app opened for an hour a day is pruned too) and at each
/// day's rollover; the other binary's files and anything else in the folder are left alone.
pub fn file_writer(process: Process, dir: &Path) -> Result<Redact<RollingFileAppender>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(process.file_prefix())
        .filename_suffix(FILE_SUFFIX)
        .max_log_files(KEEP_FILES)
        .build(dir)
        .map(Redact)
        .map_err(|e| format!("{}: {e}", dir.display()))
}

/// Is `name` one of `process`'s daily files — `<prefix>.<YYYY-MM-DD>.log`?
pub fn is_log_file(process: Process, name: &str) -> bool {
    let Some(date) = name
        .strip_prefix(process.file_prefix())
        .and_then(|r| r.strip_prefix('.'))
        .and_then(|r| r.strip_suffix(FILE_SUFFIX))
        .and_then(|r| r.strip_suffix('.'))
    else {
        return false;
    };
    date.len() == 10
        && date.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

/// What [`init`] set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logging {
    /// The folder the file is in; `None` when this process keeps no file (an override with
    /// nowhere to put one, or the folder could not be made — then `problem` says why).
    pub dir: Option<PathBuf>,
    /// Why the file could not be opened.
    pub problem: Option<String>,
}

/// Install this process's logging: `stderr` and, where `dir` is given and can be opened, the
/// daily file — both through [`redact`], filtered by `RUST_LOG` or else `default_filter` — and the
/// panic record ([`install_panic_hook`]). Never `stdout`. A second call (a test) keeps the first
/// subscriber.
pub fn init(process: Process, default_filter: &str, dir: Option<PathBuf>) -> Logging {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    let stderr = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Redact(std::io::stderr));
    let opened = dir.map(|d| file_writer(process, &d).map(|w| (w, d)));
    let (file, logging) = match opened {
        Some(Ok((writer, dir))) => (
            Some(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(writer),
            ),
            Logging {
                dir: Some(dir),
                problem: None,
            },
        ),
        Some(Err(why)) => (
            None,
            Logging {
                dir: None,
                problem: Some(why),
            },
        ),
        None => (
            None,
            Logging {
                dir: None,
                problem: None,
            },
        ),
    };
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(stderr)
        .with(file)
        .try_init();
    install_panic_hook();
    match (&logging.dir, &logging.problem) {
        (Some(dir), _) => tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            "{} started; logging to {}",
            process.file_prefix(),
            dir.display()
        ),
        (None, Some(why)) => tracing::warn!(%why, "no log file: it could not be opened"),
        (None, None) => tracing::info!(
            "{} started; no log file under this LODESTASH_* profile override",
            process.file_prefix()
        ),
    }
    logging
}

// ── The panic record ────────────────────────────────────────────────────────────────────────────

/// A panic's message, as far as its payload says.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(a panic with no message)")
}

/// Write every panic to the log — message, thread, `file:line:column` and the backtrace — then run
/// the hook that was there before (the default one prints to `stderr`). Installed once per process.
///
/// A panic some code catches (`catch_unwind`, as the ONNX loaders do) is recorded too: the hook
/// cannot tell, and the record is what support needs either way. The release build strips its
/// symbols, so its backtrace is frame addresses; a debug build's names the functions.
pub fn install_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current();
            let location = info.location().map_or_else(
                || "unknown".to_string(),
                |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
            );
            let backtrace = std::backtrace::Backtrace::force_capture();
            tracing::error!(
                target: "lodestash::panic",
                thread = thread.name().unwrap_or("unnamed"),
                %location,
                "panic: {}\nbacktrace:\n{backtrace}",
                panic_message(info.payload())
            );
            previous(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| {
            owned
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn the_persons_app_logs_under_local_data() {
        let local = Some(PathBuf::from("L"));
        assert_eq!(
            logs_dir_from(vars(&[]), local.clone(), None),
            Some(PathBuf::from("L").join("Lodestash").join("logs"))
        );
        // The platform handshake named back (an app lodestash-mcp launched) is still the person's.
        let hs = Path::new("L/Lodestash/engine.json");
        assert_eq!(
            logs_dir_from(
                vars(&[("LODESTASH_ENGINE_JSON", "L/Lodestash/engine.json")]),
                local.clone(),
                Some(hs)
            ),
            Some(PathBuf::from("L").join("Lodestash").join("logs"))
        );
        // An empty override is no override.
        assert_eq!(
            logs_dir_from(vars(&[("LODESTASH_CATALOG", "")]), local, None),
            Some(PathBuf::from("L").join("Lodestash").join("logs"))
        );
        assert_eq!(logs_dir_from(vars(&[]), None, None), None);
    }

    #[test]
    fn an_overridden_profile_keeps_its_logs_inside_it_or_keeps_none() {
        let local = || Some(PathBuf::from("L"));
        let at = |pairs: &[(&str, &str)]| logs_dir_from(vars(pairs), local(), None);
        assert_eq!(
            at(&[("LODESTASH_LOGS_DIR", "X"), ("LODESTASH_CONFIG_DIR", "C")]),
            Some(PathBuf::from("X"))
        );
        assert_eq!(
            at(&[("LODESTASH_CONFIG_DIR", "C"), ("LODESTASH_CACHE_DIR", "K")]),
            Some(PathBuf::from("C").join("logs"))
        );
        assert_eq!(
            at(&[("LODESTASH_CACHE_DIR", "K")]),
            Some(PathBuf::from("K").join("logs"))
        );
        // Nowhere of its own to put them: no file at all, never the person's folder.
        assert_eq!(at(&[("LODESTASH_CATALOG", "a.db")]), None);
        assert_eq!(at(&[("LODESTASH_ENGINE_JSON", "t/engine.json")]), None);
    }

    #[test]
    fn redact_takes_the_value_out_and_keeps_the_rest() {
        let cases = [
            ("token=abc123 port=5", "token=[redacted] port=5"),
            ("mcp_token: \"abc\" kept", "mcp_token: \"[redacted]\" kept"),
            (
                "Handshake { port: 5, token: \"abc\", pid: 7 }",
                "Handshake { port: 5, token: \"[redacted]\", pid: 7 }",
            ),
            (
                "{\"version\":1,\"token\":\"abc\",\"pid\":2}",
                "{\"version\":1,\"token\":\"[redacted]\",\"pid\":2}",
            ),
            ("token: Some(\"abc\")", "token: Some(\"[redacted]\")"),
            (
                "authorization: Bearer abc.def",
                "authorization: Bearer [redacted]",
            ),
            (
                "Authorization: Basic dXNlcg==",
                "Authorization: Basic [redacted]",
            ),
            (
                "cookie: lodestash_session=abc; x=1",
                "cookie: [redacted]; x=1",
            ),
            (
                "Set-Cookie: lodestash_session=abc; HttpOnly",
                "Set-Cookie: [redacted]; HttpOnly",
            ),
            (
                "GET /session?code=XYZ HTTP/1.1",
                "GET /session?code=[redacted] HTTP/1.1",
            ),
            ("uri=/a?b=1&code=XYZ&c=2", "uri=/a?b=1&code=[redacted]&c=2"),
            ("api_key=sk-x", "api_key=[redacted]"),
            (
                "Incorrect API key provided: sk-proj-ABCDEFGHIJKLMNOP1234",
                "Incorrect API key provided: [redacted]",
            ),
            ("x-lodestash-token=abc", "x-lodestash-token=[redacted]"),
            (
                "x-lodestash-destination-token: lode-dst-0123456789abcdef0123",
                "x-lodestash-destination-token: [redacted]",
            ),
            (
                "admitted lode-dst-0123456789abcdef0123456789abcdef for d1",
                "admitted [redacted] for d1",
            ),
            (
                "env LODESTASH_MCP_DESTINATION_TOKENS=lode-dst-0123456789abcdef0123,lode-dst-fedcba98765432100123",
                "env LODESTASH_MCP_DESTINATION_TOKENS=[redacted],[redacted]",
            ),
            (
                "started with lode-mcp-0123456789abcdef0123456789abcdef",
                "started with [redacted]",
            ),
        ];
        for (raw, want) in cases {
            assert_eq!(redact(raw), want, "{raw}");
        }
    }

    #[test]
    fn redact_leaves_what_only_looks_like_a_secret() {
        for raw in [
            "token_set=true tokens=5 token_kept: false",
            "code=not_found message=\"no such asset\"",
            "the secret store is the OS credential manager",
            "sk-short",
            "lode-dst-short lodestash-mcp.2026-11-30.log lode-mcp-",
            "Lodestash 1.0.0 started; logging to C:\\Users\\a\\logs",
            "token=[redacted]",
        ] {
            assert!(matches!(redact(raw), Cow::Borrowed(_)), "{raw}");
        }
    }

    #[test]
    fn only_this_binarys_dated_files_are_its_logs() {
        assert!(is_log_file(Process::App, "lodestash-app.2026-11-30.log"));
        assert!(is_log_file(Process::Mcp, "lodestash-mcp.2026-11-30.log"));
        assert!(!is_log_file(Process::App, "lodestash-mcp.2026-11-30.log"));
        assert!(!is_log_file(Process::App, "lodestash-app.log"));
        assert!(!is_log_file(Process::App, "lodestash-app.2026-11-30.txt"));
        assert!(!is_log_file(Process::App, "lodestash-app.20261130xx.log"));
    }

    #[test]
    fn a_start_keeps_a_week_of_this_binarys_files_and_touches_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        for day in 1..=9 {
            for p in [Process::App, Process::Mcp] {
                let name = format!("{}.2026-10-{day:02}.log", p.file_prefix());
                std::fs::write(dir.path().join(name), b"x").unwrap();
            }
        }
        std::fs::write(dir.path().join("notes.txt"), b"keep").unwrap();
        let _writer = file_writer(Process::App, dir.path()).unwrap();
        let left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        let count = |p: Process| left.iter().filter(|n| is_log_file(p, n)).count();
        // Six old ones and today's.
        assert_eq!(count(Process::App), KEEP_FILES, "{left:?}");
        assert_eq!(count(Process::Mcp), 9, "{left:?}");
        assert!(left.contains(&"notes.txt".to_string()));
    }

    #[test]
    fn the_file_gets_each_event_at_once_and_scrubbed() {
        let dir = tempfile::tempdir().unwrap();
        let writer = file_writer(Process::App, &dir.path().join("logs")).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(writer)
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(token = "s3cr3t-value", "handshake written");
        });
        let files: Vec<PathBuf> = std::fs::read_dir(dir.path().join("logs"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        let name = files[0].file_name().unwrap().to_str().unwrap();
        assert!(is_log_file(Process::App, name), "{name}");
        // Written through, not buffered: readable while the writer is still alive.
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(text.contains("handshake written"), "{text}");
        assert!(text.contains("token=\"[redacted]\""), "{text}");
        assert!(!text.contains("s3cr3t-value"), "{text}");
    }

    /// Today's date in UTC, `YYYY-MM-DD` (Howard Hinnant's `civil_from_days`).
    fn utc_today() -> String {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let z = secs.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}")
    }

    /// The docs say the file's day is UTC's (R12 found it on a machine west of Greenwich, in the
    /// evening: the file was already dated tomorrow). This holds them to it.
    #[test]
    fn the_files_date_is_utcs() {
        let dir = tempfile::tempdir().unwrap();
        let before = utc_today();
        let _writer = file_writer(Process::App, dir.path()).unwrap();
        let after = utc_today();
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        let dated = |d: &str| format!("{}.{d}.{FILE_SUFFIX}", Process::App.file_prefix());
        assert!(
            names.contains(&dated(&before)) || names.contains(&dated(&after)),
            "{names:?}, UTC today {before}"
        );
    }
}
