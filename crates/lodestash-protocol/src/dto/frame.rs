//! The frame around every screen (v2 P7 API plan, slice 1): the jobs tray, the project switcher,
//! the window's view preferences and links that leave the app.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------------------------
// Jobs

/// One job, as the tray draws it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JobRow {
    /// The job's id — what `get_job_status` and `cancel_job` take.
    pub job_id: String,
    /// import | extract | unpack | identify | appraise | download | export | write_tags | …
    pub kind: String,
    /// One line saying what the job is.
    pub label: String,
    /// Who asked: user | agent | background.
    pub origin: String,
    /// awaiting_approval | queued | running | done | error | cancelled — `get_job_status`'s
    /// spelling.
    pub state: String,
    /// Units of work finished.
    pub done: u64,
    /// Units of work in all; `0` while that is not known (draw a spinner, not a bar).
    pub total: u64,
    /// Whether stopping it is offered (`cancel_job`).
    pub cancellable: bool,
    /// Why it failed; `null` unless `state` is `error`.
    pub error: Option<String>,
    /// What a finished job changed (rows, files); `null` while it runs.
    pub changed: Option<usize>,
    /// When it ended, Unix seconds; `null` while it runs.
    pub finished_at: Option<i64>,
    /// When it ended, Unix **milliseconds** — `finished_at` to the millisecond, so two jobs that
    /// end in one second are told apart; `null` while it runs. Optional in the schema; always
    /// sent.
    #[serde(default)]
    pub finished_at_ms: Option<i64>,
    /// When it was registered (asked for), Unix milliseconds. Optional in the schema; always
    /// sent.
    #[serde(default)]
    pub started_at_ms: Option<i64>,
    /// What an approval prompt shows beyond the label (`write_tags`: the tag and caption diff);
    /// `null` for a job with nothing more to show. (Optional in the schema; always sent.)
    #[serde(default)]
    pub detail: Option<serde_json::Value>,
}

/// `list_jobs` — the tray: every job that has not finished, in the order they started, and the
/// most recent that have, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Jobs {
    pub active: Vec<JobRow>,
    pub recent: Vec<JobRow>,
}

// ---------------------------------------------------------------------------------------------
// Projects

/// One registered project by id — `set_active_project`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectArgs {
    pub project_id: i64,
}

// ---------------------------------------------------------------------------------------------
// View preferences

/// How the Library's result is laid out — the view toggle's three stops: a grid of cards, a list
/// of rows, or the Folders view (the libraries' folder tree beside the chosen folder's assets).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiLayout {
    #[default]
    Grid,
    List,
    Folders,
}

/// Where the Folders view is: a library and a folder in it, or the top (`library_id` `null`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UiFolder {
    pub library_id: Option<i64>,
    /// `/`-separated, as `library_folders` answers it; `""` for the library's top.
    pub path: String,
}

/// The grid's card size: the stops of the zoom control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiGridSize {
    Compact,
    #[default]
    Cozy,
    Large,
}

/// The Library's sort — `query_assets`' `sort` keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiSort {
    #[default]
    Default,
    Name,
    SizeDesc,
    SizeAsc,
    Tris,
}

/// The search box's mode (ADR-0029): **Tags** filters by substring, **AI** searches by meaning.
/// Kept so the box opens in the mode last used (FEATURES §0.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiSearchMode {
    #[default]
    Tags,
    Ai,
}

/// The narrowest and widest the inspector is remembered at, and where it starts (UI-SPEC §13).
pub const INSPECTOR_WIDTH_MIN: u32 = 260;
pub const INSPECTOR_WIDTH_MAX: u32 = 520;
pub const INSPECTOR_WIDTH_DEFAULT: u32 = 300;

/// The pager's page size: the bounds of `query_assets`' `limit`, and what it is when never set
/// (that operation's own default).
pub const PAGE_SIZE_MIN: u32 = 1;
pub const PAGE_SIZE_MAX: u32 = 500;
pub const PAGE_SIZE_DEFAULT: u32 = 100;

fn page_size_default() -> u32 {
    PAGE_SIZE_DEFAULT
}

/// The window's view preferences, kept by the engine: the window's origin has a new port on
/// every launch, and browser storage is per origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UiPrefs {
    /// The inspector's width in CSS pixels, 260–520.
    pub inspector_width: u32,
    pub layout: UiLayout,
    pub grid_size: UiGridSize,
    pub sort: UiSort,
    /// The pager's page size — what the Library passes as `query_assets`' `limit`: 1–500,
    /// 100 until the person changes it. (Optional in the schema so a shape built before it
    /// existed still fits; always sent.)
    #[serde(default = "page_size_default")]
    pub page_size: u32,
    /// The Folders view's place. (Optional in the schema, like `page_size`; always sent.)
    #[serde(default)]
    pub folder: UiFolder,
    /// The search box's mode, last used. (Optional in the schema, like `page_size`; always sent.)
    #[serde(default)]
    pub search_mode: UiSearchMode,
    /// The inspector is folded to its edge tab while nothing is selected; otherwise its panel
    /// stays open, empty. A selection opens it either way. (Optional in the schema, like
    /// `page_size`; always sent.)
    #[serde(default)]
    pub inspector_hidden: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            inspector_width: INSPECTOR_WIDTH_DEFAULT,
            layout: UiLayout::default(),
            grid_size: UiGridSize::default(),
            sort: UiSort::default(),
            page_size: PAGE_SIZE_DEFAULT,
            folder: UiFolder::default(),
            search_mode: UiSearchMode::default(),
            inspector_hidden: false,
        }
    }
}

/// `update_ui_prefs` — the fields to change. One that is absent (or `null`) keeps its stored
/// value: a write never resets what it does not name. A field this type does not have is refused.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiPrefsPatch {
    /// CSS pixels; stored within 260–520 whatever is sent.
    pub inspector_width: Option<u32>,
    pub layout: Option<UiLayout>,
    pub grid_size: Option<UiGridSize>,
    pub sort: Option<UiSort>,
    /// Assets per page; stored within 1–500 whatever is sent.
    pub page_size: Option<u32>,
    /// The Folders view's place; `{library_id: null, path: ""}` is the top.
    pub folder: Option<UiFolder>,
    /// The search box's mode.
    pub search_mode: Option<UiSearchMode>,
    /// Fold the inspector to its edge tab while nothing is selected (Hide), or keep it open.
    pub inspector_hidden: Option<bool>,
}

// ---------------------------------------------------------------------------------------------
// Links

/// `open_external`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OpenUrlArgs {
    /// An absolute `http` or `https` URL. Anything else is refused and nothing is opened.
    pub url: String,
}
