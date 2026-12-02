//! The app's own UI, served by the app (v2 spec §6, plan Task 3.5): everything that is not `/v1`
//! or `/session` is a file of the built web UI (`web/dist`).
//!
//! - **Where the files come from** ([`UiSource`]). A release build embeds `web/dist`
//!   (`build.rs`) — the app's files, not the specimen gallery or the source maps (`embed.rs`); a
//!   debug build reads it from disk, so the UI can be rebuilt without rebuilding the app.
//!   `LODESTASH_WEB_DIST` names another directory in either — a test's fixture, the web gate.
//! - **Outside `/v1` authentication, inside the request checks.** A page needs no credential to
//!   load — the session cookie is what it then uses — but every request still passes the `Host`
//!   and `Origin` checks (`auth::request_checks`), so a rebinding page cannot read the UI either.
//! - **A client-side route is `index.html`.** A GET for a path with no file and no extension in
//!   its last segment (`/library`, `/settings/agents`) answers `index.html`, the standard
//!   single-page fallback; a missing *file* (`/assets/x.js`) is `404`, so a stale chunk fails
//!   loudly instead of parsing HTML as script.
//! - **The CSP** ([`UI_CSP`]): scripts only from this origin, never inline; no remote source of
//!   anything — the offline invariant, enforced by the browser.
//! - **Paths are names, not filesystem paths.** A request path is percent-decoded and must be
//!   plain segments — no `..`, `.`, empty, backslash, drive or NUL — or it is `404`; it can only
//!   ever name a file under the UI's root.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));
}

/// The directory to serve the UI from instead of the built-in one.
pub const WEB_DIST_ENV: &str = "LODESTASH_WEB_DIST";

/// What the UI's pages may load: their own origin only, no inline script, nothing remote. Styles
/// may be inline (Svelte sets them); scripts may not.
pub const UI_CSP: &str =
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                          img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; \
                          connect-src 'self'; worker-src 'self' blob:; object-src 'none'; \
                          base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// Where the UI's files come from.
#[derive(Debug, Clone)]
pub enum UiSource {
    /// A directory on disk — `web/dist` in a debug build, or `LODESTASH_WEB_DIST`.
    Dir(PathBuf),
    /// The files built into this binary (a release build).
    Embedded(&'static [(&'static str, &'static [u8])]),
}

impl UiSource {
    /// This build's: `LODESTASH_WEB_DIST` when set; else a release build's embedded files, or a
    /// debug build's `web/dist` beside the crate.
    pub fn for_build() -> Self {
        if let Some(dir) = std::env::var_os(WEB_DIST_ENV).filter(|v| !v.is_empty()) {
            return Self::Dir(PathBuf::from(dir));
        }
        if cfg!(debug_assertions) {
            Self::Dir(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("..")
                    .join("web")
                    .join("dist"),
            )
        } else {
            Self::Embedded(embedded::FILES)
        }
    }

    /// Does this source hold the page every route falls back to?
    pub fn has_index(&self) -> bool {
        match self {
            Self::Dir(root) => root.join("index.html").is_file(),
            Self::Embedded(files) => files.iter().any(|(name, _)| *name == "index.html"),
        }
    }

    fn read(&self, name: &str) -> Option<Body> {
        match self {
            Self::Dir(root) => {
                let path = name.split('/').fold(root.clone(), |p, seg| p.join(seg));
                std::fs::read(path).ok().map(Body::from)
            }
            Self::Embedded(files) => files
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, bytes)| Body::from(*bytes)),
        }
    }
}

/// `path` (as the request carries it) as the name of a file under the UI's root, or `None` when it
/// could name anything else. `/` is `index.html`.
pub fn file_name(path: &str) -> Option<String> {
    let decoded = percent_decode(path)?;
    // A client-side route may be written with a trailing slash (`/library/`).
    let trimmed = decoded.trim_start_matches('/').trim_end_matches('/');
    if trimmed.is_empty() {
        return Some("index.html".into());
    }
    let ok = trimmed.split('/').all(|seg| {
        !seg.is_empty() && seg != "." && seg != ".." && !seg.contains(['\\', ':', '\0'])
    });
    ok.then(|| trimmed.to_string())
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn content_type(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Answer a GET or HEAD for the UI file at `path` (already past the request checks).
pub fn serve(source: &UiSource, method: &Method, path: &str) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return crate::routes::envelope(lodestash_protocol::ApiError::new(
            lodestash_protocol::codes::NOT_FOUND,
            "No such route.",
        ));
    }
    let not_found = || {
        crate::routes::envelope(lodestash_protocol::ApiError::new(
            lodestash_protocol::codes::NOT_FOUND,
            "No such file.",
        ))
    };
    let Some(name) = file_name(path) else {
        return not_found();
    };
    let (name, body) = match source.read(&name) {
        Some(body) => (name, body),
        // A client-side route: no file, and no extension to say it meant one.
        None if !name.rsplit('/').next().unwrap_or("").contains('.') => {
            match source.read("index.html") {
                Some(body) => ("index.html".to_string(), body),
                None => return ui_not_built(),
            }
        }
        None if name == "index.html" => return ui_not_built(),
        None => return not_found(),
    };
    // Vite fingerprints what it puts under `assets/`; the page itself must be asked for again.
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut res = (StatusCode::OK, body).into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&name)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(UI_CSP),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    res
}

/// There is no built UI to serve: said, with what to do, rather than a blank page.
fn ui_not_built() -> Response {
    crate::routes::envelope(
        lodestash_protocol::ApiError::new(
            lodestash_protocol::codes::UNAVAILABLE,
            "This build has no web UI.",
        )
        .with_detail(serde_json::json!(
            "Run `bun run web:build`, or point LODESTASH_WEB_DIST at a built UI."
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_has_a_ui_when_it_has_the_index_page() {
        let dir = tempfile::tempdir().unwrap();
        let source = UiSource::Dir(dir.path().to_path_buf());
        assert!(!source.has_index(), "an empty directory is no UI");
        std::fs::write(dir.path().join("index.html"), "<!doctype html>").unwrap();
        assert!(source.has_index());
        assert!(!UiSource::Embedded(&[("assets/app.js", b"")]).has_index());
        assert!(UiSource::Embedded(&[("index.html", b"")]).has_index());
    }

    /// What this binary carries is the app: no specimen gallery, no source map. A debug build
    /// embeds nothing, so there this holds of an empty list; `cargo test --release` reads the
    /// list a release ships, and `embed.rs`'s tests hold the walk that fills it in every profile.
    #[test]
    fn the_embedded_ui_holds_no_gallery_file_and_no_source_map() {
        for (name, _) in embedded::FILES {
            assert!(crate::embed::is_shipped(name), "embedded: {name}");
        }
        if !embedded::FILES.is_empty() {
            assert!(UiSource::Embedded(embedded::FILES).has_index());
        }
    }

    #[test]
    fn a_request_path_names_only_files_under_the_root() {
        assert_eq!(file_name("/").as_deref(), Some("index.html"));
        assert_eq!(
            file_name("/assets/app.js").as_deref(),
            Some("assets/app.js")
        );
        assert_eq!(file_name("/a%20b.css").as_deref(), Some("a b.css"));
        for hostile in [
            "/../secret",
            "/assets/../../x",
            "/%2e%2e/x",
            "/a/./b",
            "/a//b",
            "/a%5cb",
            "/C:/x",
            "/a%00b",
            "/%zz",
        ] {
            assert_eq!(file_name(hostile), None, "{hostile}");
        }
    }
}
