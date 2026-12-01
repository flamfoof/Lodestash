//! The Settings screen's state (UI-SPEC §11, v2 spec §4.5), one type for reading and writing it.
//!
//! **Sections in Rust, one flat object on the wire.** Each section is its own struct, so the engine
//! reads and applies them independently; every section is `#[serde(flatten)]`ed, so the JSON is
//! the flat object the old shell's `get_settings`/`set_settings` already exchange. A write sends
//! the whole object.
//!
//! **The cloud API key is write-only** (review U8). A read never carries it: `api_key` is absent
//! and `api_key_configured` says whether one is stored. On a write, an absent, `null`, empty or
//! blank `api_key` leaves the stored key alone and any other value replaces it; only
//! `clear_api_key: true` removes it (ADR-0024). `api_key_configured` is ignored.
//!
//! **What a write leaves out must not open anything** (ADR-0024). Most fields are required. The
//! ones a write may omit either turn something *off* when absent (`api_tagging_enabled`,
//! `remote_image_bytes`, `mcp_bytes_enabled`, the model ids) or change nothing (`api_key`,
//! `api_max_per_run`, `api_base_url`, `agent_destinations`). None has a default of its own that
//! could disagree with the config's — an omitted cap used to read as `0`, uncapped. `tests/dto_wire.rs` lists every
//! optional field and what its absence means; a new one fails that test until it is listed.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Everything the Settings screen edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Settings {
    #[serde(flatten)]
    pub appearance: AppearanceSettings,
    #[serde(flatten)]
    pub library: LibrarySettings,
    #[serde(flatten)]
    pub identify: IdentifySettings,
    #[serde(flatten)]
    pub cloud: CloudSettings,
    #[serde(flatten)]
    pub agents: AgentSettings,
    #[serde(flatten)]
    pub storage: StorageSettings,
}

/// Grid-only preview render quality (UI-SPEC §11.3). Quick Look always renders full detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreviewQuality {
    Low,
    Medium,
    High,
}

/// ON-SCREEN QUALITY and FILE-SIZE LABELS (UI-SPEC §11.3, §11.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppearanceSettings {
    /// Size-tier boundaries in KB: S < m < l < xl < cap, 128 KB minimum gap. A write is normalised
    /// to that invariant, so what is read back can differ from what was sent.
    pub m_kb: u32,
    pub l_kb: u32,
    pub xl_kb: u32,
    pub cap_kb: u32,
    pub preview_quality: PreviewQuality,
}

/// WATCHED SOURCES and the shell's own switches (UI-SPEC §11.1, §11.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibrarySettings {
    /// Rescan the watched sources when their files change (DATA-MODEL §6).
    pub watch_sources: bool,
    /// Ask before moving assets to Trash.
    pub confirm_before_trash: bool,
    /// Skip the first-run onboarding panel (the UI shows the inverse, "Show first-run setup").
    pub skip_onboarding: bool,
}

/// IDENTIFY PROFILE (UI-SPEC §11.2, AI-PIPELINE §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct IdentifySettings {
    /// Appraise new and changed assets in the background.
    pub auto_identify: bool,
    /// Ollama text model for local tagging; `null` = no local LLM.
    #[serde(default)]
    pub tagger_model: Option<String>,
    /// Ollama vision model that captions the preview first; `null` = tag from the name alone.
    #[serde(default)]
    pub tagger_vision_model: Option<String>,
}

/// Opt-in cloud tagging over an OpenAI-compatible endpoint (AI-PIPELINE §5) and the consent it
/// needs to send pixels anywhere remote (ADR-0020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CloudSettings {
    #[serde(default)]
    pub api_tagging_enabled: bool,
    /// The OpenAI-compatible endpoint. Always present on a read. On a write, absent (or `null`)
    /// keeps the stored endpoint — it is never swapped for another the stored key would then be
    /// sent to.
    #[serde(default)]
    pub api_base_url: Option<String>,
    /// The vision model id at that endpoint; `null` = not configured.
    #[serde(default)]
    pub api_model: Option<String>,
    /// Write-only: never present on a read. A value replaces the stored key; absent, `null`,
    /// empty or blank leaves it as it is. To remove the key, send `clear_api_key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Write-only: `true` removes the stored key — the only thing that does. It wins over an
    /// `api_key` sent in the same write. Never present on a read.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clear_api_key: bool,
    /// Read-only: whether a key is stored. Ignored on a write.
    #[serde(default)]
    pub api_key_configured: bool,
    /// Hard per-run cap on cloud-tagged assets (AI-PIPELINE §5.1); `0` = uncapped. Always present
    /// on a read. On a write, absent (or `null`) keeps the stored cap: leaving it out never
    /// uncaps a run.
    #[serde(default)]
    pub api_max_per_run: Option<u32>,
    /// May image bytes, and pixels rendered from models, materials and sprites, go to a remote
    /// endpoint? Off by default; a loopback endpoint never needs it.
    #[serde(default)]
    pub remote_image_bytes: bool,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// MODEL CONTEXT PROTOCOL (UI-SPEC §11.5): what an agent plane may call and receive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentSettings {
    /// Agent tools switched off — the disabled half of the allow-list. Empty = every tool live.
    pub mcp_disabled_tools: Vec<String>,
    /// The master switch over asset bytes (previews, originals) to agents: off, an agent receives
    /// metadata and links only, whatever `agent_destinations` consents to. On, it receives the
    /// modalities every destination consents to (ADR-0032) — this switch alone releases nothing.
    #[serde(default)]
    pub mcp_bytes_enabled: bool,
    /// The agent destinations — the hosts the person names — and each one's byte consent, per
    /// modality (ADR-0032; ENGINE-API §8.2). Always present on a read. On a write, absent (or
    /// `null`) keeps the stored list; a list replaces it. Added 2026-11-23.
    #[serde(default)]
    pub agent_destinations: Option<Vec<AgentDestination>>,
    /// Read-only: what an agent receives now — `visual`, `audio`, both or neither — after the
    /// master switch and the most restrictive consent among the destinations; absent is neither.
    /// Ignored on a write. Added 2026-11-23.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_bytes_released: Vec<String>,
    /// **Enable MCP server** (UI-SPEC §11.5): the app runs `lodestash-mcp --http <port>` as its
    /// child. Absent on a write is off.
    #[serde(default)]
    pub mcp_http_enabled: bool,
    /// The MCP server's loopback port — stable, so a host's configured URL keeps working (default
    /// 4319; 1024–65535). Always present on a read. On a write, absent (or `null`) keeps the
    /// stored port. The access token is never here: see `reveal_mcp_token`.
    #[serde(default)]
    pub mcp_http_port: Option<u16>,
    /// How an agent's tag terms are admitted (ENGINE-API §8.5): `open` | `controlled` |
    /// `extend_with_approval` (the default). Always present on a read. On a write, absent (or
    /// `null`) keeps the stored policy; any other value is `400 invalid_argument`.
    #[serde(default)]
    pub mcp_vocabulary_policy: Option<String>,
    /// **Agent producer** (UI-SPEC §11.5; ENGINE-API §8.3): the name an agent's tag writes,
    /// reviews and vocabulary proposals are credited to, as `ai:<id>` — e.g. `codex@this-pc`.
    /// Without one, `write_tags`, `review_tags` and `propose_vocabulary_changes` answer
    /// `producer_not_configured`. `null` on a read when none is set. On a write, absent (or `null`)
    /// keeps the stored id, `""` (or blank) clears it, and any other value is trimmed and must be
    /// 1–64 of `A–Z a–z 0–9 . _ @ : + -`, and not a name Lodestash's own taggers write as
    /// (`legacy`, `legacy-agent`, `siglip-zeroshot`, `clap-zeroshot`, `filename`, `ollama@…`,
    /// `openai-compatible@…`) — otherwise `400 invalid_argument`. Added 2026-12-01 (R9).
    #[serde(default)]
    pub agent_producer_id: Option<String>,
}

/// One agent destination (ADR-0032): an agent host the person names, and what it may receive.
///
/// **Which destination a request comes from is not known.** Every agent caller presents the same
/// bearer token and a host's name in the MCP handshake is its own say-so, so the engine applies the
/// most restrictive consent among all destinations to every agent request; with none, nothing is
/// released. **`remote` is a label the person sets**, not a fact the engine measured: a local host
/// may still forward bytes to a cloud model. A destination marked remote never receives audio.
///
/// Every field a write leaves out is the closed answer: no consent, not carried over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentDestination {
    /// Stable id, assigned by the engine. On a write, empty (or one the list already used) is a
    /// new destination.
    #[serde(default)]
    pub id: String,
    /// The host as the person calls it (`Codex on this PC`); empty = unnamed.
    #[serde(default)]
    pub name: String,
    /// The person says this host sends what it receives off this machine. Audio is never released
    /// while any destination is marked remote.
    #[serde(default)]
    pub remote: bool,
    /// May it receive pictures: images, textures, sprites, fonts, and the pixels drawn from models
    /// and materials?
    #[serde(default)]
    pub visual_bytes: bool,
    /// May it receive sound, and pixels drawn from sound (a waveform)? Always `false` on a
    /// destination marked remote.
    #[serde(default)]
    pub audio_bytes: bool,
    /// Carried over from a config that had only the one switch (`mcp_bytes_enabled: true`), and
    /// not yet reviewed: the UI shows a notice until the person answers. On a write, `false`
    /// clears it; `true` keeps it only on a destination that already had it.
    #[serde(default)]
    pub carried_over: bool,
    /// The destination has its own access token (ADR-0043): a host configured with it is told
    /// apart from every other, and gets this destination's consent alone. Kept by the engine — a
    /// Settings write neither raises nor clears it; `regenerate_destination_token` and
    /// `revoke_destination_token` do. The token itself is never here: see
    /// `reveal_destination_token`.
    #[serde(default)]
    pub own_token: bool,
}

/// The default port of the MCP server's Streamable HTTP transport (MCP-AND-ENGINES §2).
pub const MCP_HTTP_PORT_DEFAULT: u16 = 4319;

/// What the app's MCP server child is doing — `mcp_server_status` (UI-SPEC §11.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum McpServerState {
    /// Switched off, or stopped.
    Off,
    /// Started; it has not said it is listening yet.
    Starting,
    /// Listening on `endpoint`.
    Listening,
    /// It stopped by itself and is started again after a wait (`restart` says which try and
    /// when; `error` why it stopped). Added 2026-11-23.
    Restarting,
    /// It could not start, or it stopped by itself and its automatic restarts are used up;
    /// `error` says why. Switching it off and on, a new port or a new token tries again.
    Failed,
    /// This app cannot run it: no `lodestash-mcp` binary beside it, or a profile that is not the
    /// person's own (`error` says which).
    Unavailable,
}

/// `mcp_server_status`: the MCP card's status line. The access token is never in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpServerStatus {
    /// The toggle, as stored.
    pub enabled: bool,
    /// The port it serves (or would serve) on.
    pub port: u16,
    pub state: McpServerState,
    /// `http://127.0.0.1:<port>/mcp` — what a host is configured with.
    pub endpoint: String,
    /// Why it is `failed` or `unavailable`, or why it stopped while `restarting`.
    pub error: Option<String>,
    /// The access token is kept in the OS credential store and stays until ↻ Regenerate. `false`:
    /// it is held in memory for this run only (a profile that is not the person's own, or no
    /// credential store on this OS) and the next start makes a new one.
    pub token_kept: bool,
    /// The automatic restart under way, after the server stopped by itself: waited for
    /// (`restarting`), or the child it started (`starting` / `listening`, until it has stayed up
    /// long enough to count as recovered). Absent otherwise.
    #[serde(default)]
    pub restart: Option<McpRestart>,
}

/// An automatic restart of the MCP server (`McpServerStatus::restart`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpRestart {
    /// Which try this is, from 1.
    pub attempt: u32,
    /// How many tries it gets; after the last, it stays `failed` until the person changes a
    /// setting.
    pub max_attempts: u32,
    /// While `restarting`: how long until this try, in milliseconds. Absent once it is started.
    #[serde(default)]
    pub in_ms: Option<u64>,
}

/// `reveal_mcp_token`: the MCP server's access token, for the person to copy into a host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct McpToken {
    pub token: String,
}

/// `reveal_destination_token`, `regenerate_destination_token`, `revoke_destination_token`: one
/// agent destination, by the id the engine gave it (ADR-0043).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DestinationArgs {
    /// The destination's `id`, exactly as `get_settings` lists it.
    pub destination_id: String,
}

/// What an agent tool does when called — its operation's effect (ENGINE-API §2), so the person
/// can tell a tool that reads from one that changes the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolEffect {
    /// Changes nothing.
    Read,
    /// Changes the catalog before it answers.
    Write,
    /// Starts a job.
    Job,
    /// Waits for the person's approval before anything happens.
    Gated,
}

/// One row of ALLOWED ACTIONS (UI-SPEC §11.5): an agent tool and its switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTool {
    /// The tool's name — the MCP tool and its operation (`search_assets`).
    pub name: String,
    /// What it does: the MCP tool description an agent reads.
    pub summary: String,
    pub effect: AgentToolEffect,
    /// Switched on: an agent caller may call it, over any transport.
    pub enabled: bool,
}

/// `list_agent_tools` / `set_agent_tool`: every agent tool, in the catalog's order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AgentTools {
    pub tools: Vec<AgentTool>,
}

/// `set_agent_tool`: switch one agent tool on or off. Both fields are required — a write that
/// leaves one out changes nothing (ADR-0024).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetAgentToolArgs {
    /// The tool, exactly as `list_agent_tools` names it.
    pub name: String,
    pub enabled: bool,
}

/// PREVIEW CACHE and EXTRACTED PACKS (UI-SPEC §11.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StorageSettings {
    /// Keep every extracted pack cached.
    pub cache_extracted: bool,
    pub preview_cache_cap_gb: u32,
    pub auto_purge_preview_cache: bool,
}
