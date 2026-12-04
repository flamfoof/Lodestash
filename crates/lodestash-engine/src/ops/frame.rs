//! The frame's operations (v2 P7 API plan, slice 1) — `Ui` audience: the jobs tray, the active
//! project, unstage and clear, the window's view preferences, and links that leave the app.

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, invalid};
use crate::config::WebPrefs;
use crate::writer::Op;
use crate::Engine;

/// The longest link the app will hand to the system.
const MAX_URL: usize = 2048;

/// `raw` as a link the app may open in the person's browser, or why not.
///
/// Fails closed (ADR-0024): an absolute `http` or `https` URL with a host and nothing else. No
/// other scheme (`file:`, `javascript:`, a custom protocol handler), no credentials in the
/// authority, and no whitespace, control character, quote or backslash anywhere — so what passes
/// is one argument to the program that opens it, and names the host a person reading it expects.
pub fn external_url(raw: &str) -> Result<String, ApiError> {
    let refuse =
        |why: &str| ApiError::new(codes::INVALID, format!("the link was not opened: {why}"));
    if raw.is_empty() || raw.len() > MAX_URL {
        return Err(refuse("it is empty or longer than 2048 characters"));
    }
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\' | '\'' | '`'))
    {
        return Err(refuse(
            "it contains a space, a quote, a backslash or a control character",
        ));
    }
    let Some((scheme, rest)) = raw.split_once("://") else {
        return Err(refuse("it is not an absolute http or https address"));
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return Err(refuse("only http and https links are opened"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(refuse("it carries a user name or password"));
    }
    match lodestash_ai::endpoint::host_of(raw) {
        Some(host) if !host.is_empty() => Ok(raw.to_string()),
        _ => Err(refuse("it names no host")),
    }
}

/// A stored preference as its type, or the default when this build does not know the value.
fn stored<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_value(serde_json::json!(text)).unwrap_or_default()
}

/// A preference as the text the config stores.
fn text<T: serde::Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The view toggle's stop: the Folders view is the browse view the config has always named
/// (`browse`); the grid and the list are the flat view's two row styles.
fn layout_of(web: &WebPrefs) -> UiLayout {
    if web.browse == "folders" {
        return UiLayout::Folders;
    }
    match stored(&web.row_style) {
        UiLayout::Folders => UiLayout::Grid,
        flat => flat,
    }
}

/// The longest folder path the view preferences keep — far beyond any real one; a longer one is
/// kept as the library's top.
const MAX_FOLDER_PATH: usize = 4096;

/// A folder place as the config keeps it: `/`-separated, with no `/` at either end; the top when
/// it names no library.
pub(crate) fn folder_place(folder: &UiFolder) -> UiFolder {
    let path = folder.path.replace('\\', "/");
    let path = path.trim_matches('/');
    match folder.library_id {
        Some(id) => UiFolder {
            library_id: Some(id),
            path: if path.chars().count() <= MAX_FOLDER_PATH {
                path.to_string()
            } else {
                String::new()
            },
        },
        None => UiFolder::default(),
    }
}

fn prefs_of(web: &WebPrefs) -> UiPrefs {
    UiPrefs {
        inspector_width: web
            .inspector_width
            .clamp(INSPECTOR_WIDTH_MIN, INSPECTOR_WIDTH_MAX),
        layout: layout_of(web),
        grid_size: stored(&web.density),
        sort: stored(&web.sort),
        page_size: web.page_size.clamp(PAGE_SIZE_MIN, PAGE_SIZE_MAX),
        folder: folder_place(&UiFolder {
            library_id: web.folder_library,
            path: web.folder_path.clone(),
        }),
        search_mode: stored(&web.search_mode),
        inspector_hidden: web.inspector_hidden,
    }
}

impl Engine {
    /// `list_jobs`.
    pub(crate) fn jobs_tray(&self) -> Jobs {
        // The wire has always said `error` for a failed job (ENGINE-API §3).
        let state = |s: &str| if s == "failed" { "error" } else { s }.to_string();
        let view = self.jobs().snapshot();
        Jobs {
            active: view
                .active
                .into_iter()
                .map(|j| {
                    let (done, total) = j.progress.unwrap_or((0, 0));
                    JobRow {
                        job_id: j.job_id,
                        kind: j.kind,
                        label: j.label,
                        origin: j.origin.to_string(),
                        state: state(j.state),
                        done,
                        total,
                        cancellable: j.cancellable,
                        error: None,
                        changed: None,
                        finished_at: None,
                        finished_at_ms: None,
                        started_at_ms: Some(j.started_ms),
                        detail: j.detail,
                    }
                })
                .collect(),
            recent: view
                .recent
                .into_iter()
                .map(|j| JobRow {
                    job_id: j.job_id,
                    kind: j.kind,
                    label: j.label,
                    origin: j.origin.to_string(),
                    state: state(j.state),
                    done: j.progress.0,
                    total: j.progress.1,
                    cancellable: false,
                    error: j.error,
                    changed: Some(j.changed),
                    finished_at: Some(j.at_unix),
                    finished_at_ms: Some(j.at_ms),
                    started_at_ms: Some(j.started_ms),
                    detail: None,
                })
                .collect(),
        }
    }

    /// `set_active_project` — which project is active, and nothing else about it.
    pub(crate) fn activate_project(&self, project_id: i64) -> Result<WriteAnswer, ApiError> {
        let known = self.with_reader(|cat| {
            Ok(cat
                .list_projects()
                .map_err(core_err)?
                .iter()
                .any(|p| p.id == project_id))
        })?;
        if !known {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no project has id {project_id}"),
            ));
        }
        self.person(
            Op::SetActiveProject { project_id },
            ("write_failed", "The active project was not changed."),
        )
    }

    /// `stage_assets` — a set in one write (`stage_asset` is the one-asset agent operation).
    pub(crate) fn stage(&self, asset_ids: Vec<i64>) -> Result<WriteAnswer, ApiError> {
        if asset_ids.is_empty() {
            return Err(invalid("asset_ids must name at least one asset"));
        }
        self.person(
            Op::StageAssets { asset_ids },
            ("stage_failed", "Staging refused."),
        )
    }

    /// `unstage_assets`. An empty list is refused: it must never read as "everything".
    pub(crate) fn unstage(&self, asset_ids: Vec<i64>) -> Result<WriteAnswer, ApiError> {
        if asset_ids.is_empty() {
            return Err(invalid(
                "asset_ids must name at least one asset — clear_stage empties the tray",
            ));
        }
        self.person(
            Op::UnstageAssets { asset_ids },
            ("stage_failed", "The tray was not changed."),
        )
    }

    /// `clear_stage`.
    pub(crate) fn clear_tray(&self) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::ClearStaged,
            ("stage_failed", "The tray was not cleared."),
        )
    }

    /// `get_ui_prefs`.
    pub(crate) fn ui_prefs(&self) -> UiPrefs {
        self.config_store().read(|c| prefs_of(&c.web))
    }

    /// `update_ui_prefs` — only the fields the patch names.
    pub(crate) fn save_ui_prefs(&self, patch: UiPrefsPatch) -> Result<UiPrefs, ApiError> {
        self.config_store()
            .update(|c| {
                if let Some(width) = patch.inspector_width {
                    c.web.inspector_width = width.clamp(INSPECTOR_WIDTH_MIN, INSPECTOR_WIDTH_MAX);
                }
                if let Some(layout) = patch.layout {
                    if layout == UiLayout::Folders {
                        c.web.browse = "folders".into();
                    } else {
                        c.web.browse = "flat".into();
                        c.web.row_style = text(layout);
                    }
                }
                if let Some(folder) = &patch.folder {
                    let place = folder_place(folder);
                    c.web.folder_library = place.library_id;
                    c.web.folder_path = place.path;
                }
                if let Some(size) = patch.grid_size {
                    c.web.density = text(size);
                }
                if let Some(sort) = patch.sort {
                    c.web.sort = text(sort);
                }
                if let Some(size) = patch.page_size {
                    c.web.page_size = size.clamp(PAGE_SIZE_MIN, PAGE_SIZE_MAX);
                }
                if let Some(mode) = patch.search_mode {
                    c.web.search_mode = text(mode);
                }
                if let Some(hidden) = patch.inspector_hidden {
                    c.web.inspector_hidden = hidden;
                }
                prefs_of(&c.web)
            })
            .map_err(|e| {
                ApiError::new(
                    codes::UNAVAILABLE,
                    format!("the preferences were not saved: {e}"),
                )
            })
    }

    /// `open_external` — checked here, opened by the shell.
    pub(crate) fn open_link(&self, url: &str) -> Result<Done, ApiError> {
        let url = external_url(url)?;
        self.desktop()?
            .open_url(&url)
            .map(|_| Done {})
            .map_err(|why| ApiError::new(codes::UNAVAILABLE, why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_http_and_https_links_pass() {
        for ok in [
            "https://example.com",
            "http://example.com/a?b=1&c=2#d",
            "HTTPS://Example.com/x,y",
            "https://[::1]:8080/",
            "https://unity.com/legal/as-terms",
        ] {
            assert_eq!(external_url(ok).as_deref(), Ok(ok), "{ok}");
        }
        for bad in [
            "",
            "example.com",
            "//example.com",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings://x",
            "ftp://example.com",
            "https://",
            "https:///path",
            "https://user:pw@example.com",
            "https://good.example\\@evil.example",
            "https://example.com/a b",
            "https://example.com/\"& calc",
            " https://example.com",
            "https://example.com\n",
            "http://@example.com",
        ] {
            let e = external_url(bad).expect_err(bad);
            assert_eq!(e.code, codes::INVALID, "{bad}");
        }
        assert!(external_url(&format!("https://e.com/{}", "a".repeat(MAX_URL))).is_err());
    }

    #[test]
    fn a_stored_value_this_build_does_not_know_reads_as_the_default() {
        let web = WebPrefs {
            row_style: "mosaic".into(),
            density: "large".into(),
            sort: "rating".into(),
            inspector_width: 9000,
            page_size: 9000,
            search_mode: "meaning".into(),
            ..Default::default()
        };
        assert_eq!(
            prefs_of(&web),
            UiPrefs {
                inspector_width: INSPECTOR_WIDTH_MAX,
                layout: UiLayout::Grid,
                grid_size: UiGridSize::Large,
                sort: UiSort::Default,
                page_size: PAGE_SIZE_MAX,
                folder: UiFolder::default(),
                search_mode: UiSearchMode::Tags,
                inspector_hidden: false,
            }
        );
        assert_eq!(prefs_of(&WebPrefs::default()), UiPrefs::default());
        assert_eq!(text(UiSort::SizeDesc), "size_desc");
        assert_eq!(text(UiSearchMode::Ai), "ai");
        let ai = WebPrefs {
            search_mode: "ai".into(),
            ..Default::default()
        };
        assert_eq!(prefs_of(&ai).search_mode, UiSearchMode::Ai);
    }

    #[test]
    fn the_folders_view_is_the_browse_view_and_its_place_is_kept_tidy() {
        let folders = WebPrefs {
            browse: "folders".into(),
            row_style: "list".into(),
            folder_library: Some(3),
            folder_path: "\\Props/Small/".into(),
            ..Default::default()
        };
        let read = prefs_of(&folders);
        assert_eq!(read.layout, UiLayout::Folders);
        assert_eq!(
            read.folder,
            UiFolder {
                library_id: Some(3),
                path: "Props/Small".into()
            },
            "a place reads back /-separated, with no / at either end"
        );
        let nowhere = WebPrefs {
            folder_library: None,
            folder_path: "Props".into(),
            row_style: "folders".into(),
            ..Default::default()
        };
        assert_eq!(prefs_of(&nowhere).folder, UiFolder::default());
        assert_eq!(
            prefs_of(&nowhere).layout,
            UiLayout::Grid,
            "the Folders view is the browse view, never a row style"
        );
        let long = UiFolder {
            library_id: Some(1),
            path: "a/".repeat(MAX_FOLDER_PATH),
        };
        assert_eq!(
            folder_place(&long).path,
            "",
            "an unreasonable path is the top"
        );
    }
}
