//! Where the window goes, and where it may go (v2 spec §8). No I/O: the URLs the shell opens, the
//! words it shows while there is no UI to show them, and the rule every navigation passes.
//!
//! - **The UI** is opened at `<origin>/session?code=<one-time code>` ([`session_url`]): the server
//!   spends the code for the session cookie and redirects to `/` (ENGINE-API §1).
//! - **A [`Notice`]** is the shell's own page (`shell/index.html`, a Tauri asset) for the times the
//!   server cannot speak for itself: the engine is still starting or migrating, another instance
//!   holds the catalog, the start failed, the API could not bind, the build has no UI.
//! - **[`Gate`]** is the navigation rule: the shell's own page and the origins the shell opened —
//!   nothing else. A link or a script that points the window anywhere else is refused.

use std::sync::Mutex;

use lodestash_engine::EngineStatus;
use tauri::Url;

/// The shell page a [`Notice`] is shown on, relative to the Tauri asset root.
const SHELL_PAGE: &str = "index.html";

/// What the window says while it is not showing the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// `starting`, `migrating` or `failed` — the page styles by it.
    pub state: &'static str,
    pub title: String,
    pub message: String,
    /// The stable code of a failure (`catalog_locked`, …), shown small for a bug report.
    pub code: Option<String>,
}

impl Notice {
    pub fn starting() -> Self {
        Self {
            state: "starting",
            title: "Lodestash is starting".into(),
            message: "Opening your library.".into(),
            code: None,
        }
    }

    pub fn failed(code: &str, message: &str) -> Self {
        let title = match code {
            "catalog_locked" => "Lodestash is already open",
            "ui_missing" => "This build has no interface",
            "api_unavailable" => "Lodestash could not start its local server",
            "catalog_damaged" => "Your library’s catalog is damaged",
            _ => "Lodestash could not open your library",
        };
        let message = match code {
            // The engine's sentence names the catalog; this adds the case a person cannot see.
            // A background instance of the person's own app opens its window instead of this
            // (`background.rs`); what is left holding the catalog with no window is a `--serve`,
            // or a background one where no window could open (a Linux session with no display).
            "catalog_locked" => format!(
                "{message}. If no window is open, a Lodestash without one has it — started with \
                 --serve, or in the background by an agent; a background one closes by itself 30 \
                 minutes after its last request."
            ),
            _ => message.to_string(),
        };
        Self {
            state: "failed",
            title: title.into(),
            message,
            code: Some(code.into()),
        }
    }

    /// The notice for an engine in `status`; `None` once it is ready — the UI takes over.
    pub fn for_status(status: &EngineStatus) -> Option<Self> {
        match status {
            EngineStatus::Starting => Some(Self::starting()),
            EngineStatus::Migrating { from, to } => Some(Self {
                state: "migrating",
                title: "Updating your library".into(),
                message: format!(
                    "Upgrading the catalog from version {from} to {to}. A large library can take \
                     a few minutes; keep Lodestash open."
                ),
                code: None,
            }),
            EngineStatus::Ready => None,
            EngineStatus::Failed { code, message } => Some(Self::failed(code, message)),
        }
    }

    fn query(&self) -> String {
        let mut url = Url::parse("tauri://localhost/").expect("a constant URL");
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("state", self.state)
                .append_pair("title", &self.title)
                .append_pair("message", &self.message);
            if let Some(code) = &self.code {
                q.append_pair("code", code);
            }
        }
        url.query().unwrap_or_default().to_string()
    }

    /// The page to open the window on, as a path under the shell's assets.
    pub fn page(&self) -> String {
        format!("{SHELL_PAGE}?{}", self.query())
    }

    /// The same page as a full URL, for taking a window that is already open to it.
    pub fn url(&self) -> Url {
        let mut url = Url::parse(SHELL_ORIGIN).expect("a constant URL");
        url.set_path(SHELL_PAGE);
        url.set_query(Some(&self.query()));
        url
    }
}

/// Where Tauri serves the shell's assets: `http://tauri.localhost` on Windows and Android,
/// `tauri://localhost` elsewhere. Stated, not read back from the window — a window asked for its
/// URL before its first navigation answers `about:blank`.
const SHELL_ORIGIN: &str = if cfg!(any(windows, target_os = "android")) {
    "http://tauri.localhost/"
} else {
    "tauri://localhost/"
};

/// `http://127.0.0.1:<port>` — the engine's origin as the window addresses it. The numeric host,
/// never `localhost`: the two are different origins to the server's `Origin` rule and to the
/// cookie's page.
pub fn engine_origin(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// The sign-in URL on `origin` for a one-time `code`.
pub fn session_url(origin: &str, code: &str) -> Option<Url> {
    let mut url = Url::parse(origin).ok()?;
    url.set_path("/session");
    url.query_pairs_mut().append_pair("code", code);
    Some(url)
}

/// `url` without what must not be logged: the one-time code is in the query.
pub fn loggable(url: &Url) -> String {
    let mut shown = url.clone();
    shown.set_query(None);
    shown.set_fragment(None);
    let _ = shown.set_username("");
    let _ = shown.set_password(None);
    shown.to_string()
}

/// Is `url` the shell's own page? Tauri serves its assets at `tauri://localhost` (macOS, Linux)
/// or `http(s)://tauri.localhost` (Windows).
fn is_shell_page(url: &Url) -> bool {
    matches!(
        (url.scheme(), url.host_str(), url.port()),
        ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None)
    )
}

/// `scheme`, host and port of an `http` URL — its origin, compared exactly.
fn http_origin(url: &Url) -> Option<(String, u16)> {
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    Some((url.host_str()?.to_string(), url.port_or_known_default()?))
}

/// The navigation rule: the shell's own page, and the origins the shell itself opened.
#[derive(Debug, Default)]
pub struct Gate {
    opened: Mutex<Vec<(String, u16)>>,
}

impl Gate {
    /// The shell is about to open `origin` (the engine's, or in a debug build the dev server's).
    /// Returns `false` for something that is not an `http` origin on this machine.
    pub fn open(&self, origin: &str) -> bool {
        let Some(origin) = Url::parse(origin)
            .ok()
            .as_ref()
            .and_then(http_origin)
            .filter(|(host, _)| host == "127.0.0.1" || host == "localhost")
        else {
            return false;
        };
        let mut opened = self.opened.lock().unwrap_or_else(|p| p.into_inner());
        if !opened.contains(&origin) {
            opened.push(origin);
        }
        true
    }

    /// May the window go to `url`?
    pub fn may_navigate(&self, url: &Url) -> bool {
        if is_shell_page(url) {
            return true;
        }
        let Some(origin) = http_origin(url) else {
            return false;
        };
        self.opened
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(&origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_session_url_is_the_origin_the_code_and_nothing_else() {
        let u = session_url(&engine_origin(51731), "c0de").unwrap();
        assert_eq!(u.as_str(), "http://127.0.0.1:51731/session?code=c0de");
        // In a debug build the same route is reached through the dev server.
        let dev = session_url("http://localhost:5180", "c0de").unwrap();
        assert_eq!(dev.as_str(), "http://localhost:5180/session?code=c0de");
        assert_eq!(session_url("not a url", "c"), None);
    }

    #[test]
    fn a_logged_url_never_carries_the_code() {
        let u = session_url(&engine_origin(51731), "s3cret").unwrap();
        let shown = loggable(&u);
        assert_eq!(shown, "http://127.0.0.1:51731/session");
        assert!(!shown.contains("s3cret"));
    }

    #[test]
    fn the_window_goes_only_to_its_own_page_and_the_origins_the_shell_opened() {
        let gate = Gate::default();
        // The shell's page, on every platform's asset origin — allowed before any server exists.
        for own in [
            "tauri://localhost/index.html?state=starting",
            "http://tauri.localhost/index.html?state=failed&code=catalog_locked",
            "https://tauri.localhost/",
        ] {
            assert!(gate.may_navigate(&url(own)), "{own}");
        }
        // Nothing is open yet: not even the loopback.
        assert!(!gate.may_navigate(&url("http://127.0.0.1:51731/")));

        assert!(gate.open(&engine_origin(51731)));
        for ours in [
            "http://127.0.0.1:51731/session?code=x",
            "http://127.0.0.1:51731/",
            "http://127.0.0.1:51731/library#a",
        ] {
            assert!(gate.may_navigate(&url(ours)), "{ours}");
        }
        for elsewhere in [
            "https://example.com/",
            "http://example.com/",
            // Another port, another name for the same machine, another scheme: other origins.
            "http://127.0.0.1:51732/",
            "http://localhost:51731/",
            "https://127.0.0.1:51731/",
            // The origin as a user name on someone else's host.
            "http://127.0.0.1:51731@example.com/",
            "http://user@127.0.0.1:51731/",
            // A name that only looks like the shell's page.
            "http://tauri.localhost.example.com/",
            "http://tauri.localhost:8080/",
            "tauri://example.com/",
            "file:///C:/Windows/win.ini",
            "data:text/html,<script>1</script>",
            "javascript:alert(1)",
            "about:blank",
        ] {
            assert!(!gate.may_navigate(&url(elsewhere)), "{elsewhere}");
        }
    }

    #[test]
    fn only_a_loopback_http_origin_can_be_opened() {
        let gate = Gate::default();
        assert!(gate.open("http://localhost:5180"));
        assert!(gate.may_navigate(&url("http://localhost:5180/session?code=x")));
        for refused in [
            "https://example.com",
            "http://example.com:80",
            "http://192.168.1.4:5180",
            "tauri://localhost",
            "nonsense",
        ] {
            assert!(!gate.open(refused), "{refused}");
        }
        assert!(!gate.may_navigate(&url("http://example.com/")));
    }

    #[test]
    fn every_state_that_is_not_ready_has_words_and_ready_has_none() {
        assert_eq!(Notice::for_status(&EngineStatus::Ready), None);

        let starting = Notice::for_status(&EngineStatus::Starting).unwrap();
        assert_eq!(
            (starting.state, starting.code.as_deref()),
            ("starting", None)
        );

        let migrating = Notice::for_status(&EngineStatus::Migrating { from: 31, to: 33 }).unwrap();
        assert_eq!(migrating.state, "migrating");
        assert!(migrating.message.contains("31") && migrating.message.contains("33"));

        let locked = Notice::for_status(&EngineStatus::Failed {
            code: "catalog_locked".into(),
            message: "another Lodestash is already using the catalog at C:\\x\\catalog.db".into(),
        })
        .unwrap();
        assert_eq!(locked.state, "failed");
        assert_eq!(locked.title, "Lodestash is already open");
        assert_eq!(locked.code.as_deref(), Some("catalog_locked"));
        assert!(
            locked.message.contains("C:\\x\\catalog.db"),
            "the engine's reason is kept"
        );
        assert!(locked.message.contains("background"));

        let newer = Notice::for_status(&EngineStatus::Failed {
            code: "schema_too_new".into(),
            message: "this catalog was written by a newer Lodestash".into(),
        })
        .unwrap();
        assert_eq!(newer.title, "Lodestash could not open your library");
        assert_eq!(
            newer.message,
            "this catalog was written by a newer Lodestash"
        );
    }

    #[test]
    fn a_notice_travels_in_the_query_of_the_shells_own_page() {
        let notice = Notice::failed(
            "catalog_open_failed",
            "could not open C:\\a b\\x.db: é & <b>",
        );
        let page = notice.page();
        assert!(page.starts_with("index.html?state=failed&"), "{page}");

        // The full URL is the same page on the shell's asset origin — one the gate lets through.
        let to = notice.url();
        assert!(to.as_str().starts_with(SHELL_ORIGIN), "{to}");
        assert_eq!(to.path(), "/index.html");
        assert_eq!(to.fragment(), None);
        let read: std::collections::HashMap<String, String> = to
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(read["state"], "failed");
        assert_eq!(read["title"], notice.title);
        assert_eq!(read["message"], "could not open C:\\a b\\x.db: é & <b>");
        assert_eq!(read["code"], "catalog_open_failed");
        assert!(Gate::default().may_navigate(&to));
        assert_eq!(format!("index.html?{}", to.query().unwrap()), page);
    }
}
