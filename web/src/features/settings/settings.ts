// The Settings screen's view model (UI-SPEC §11): a source's row, where an endpoint is, sizes in
// the units the fields show, and when something happened. Pure.

import type { AgentDestination, AgentTool, McpServerStatus, Settings, SourceRow } from "../../api/generated";
import { plural } from "../packages/packages";

/** A source's dot: the cache's gold, a folder's violet, dimmed while paused, red while away. */
export function sourceDot(source: Pick<SourceRow, "kind" | "state">): string {
  if (source.state === "unavailable") return "var(--ls-danger)";
  if (source.state === "paused") return "var(--ls-border-strong)";
  return source.kind === "folder" ? "var(--ls-violet)" : "var(--ls-gold)";
}

/** "3 assets · auto-detected" — what it holds and how it came to be a library. */
export function sourceMeta(source: Pick<SourceRow, "asset_count" | "kind" | "state">): string {
  const how = source.kind === "folder" ? "folder" : "auto-detected";
  return `${plural(source.asset_count, "asset")} · ${source.state === "unavailable" ? "unavailable" : how}`;
}

/**
 * A source's exclusions disclosure (UI-SPEC §11.1): `N excluded` in amber when its scans skip
 * anything (`SourceRow.excludes`), the plain `exclusions` otherwise — or when the count is not
 * answered (the field is optional on the wire).
 */
export function excludesChip(source: Pick<SourceRow, "excludes">): { label: string; caution: boolean } {
  const n = source.excludes ?? 0;
  return n > 0 ? { label: `${n} excluded`, caution: true } : { label: "exclusions", caution: false };
}

/**
 * Where an endpoint is, judged as the engine judges it (ADR-0020): by its text, loopback only for
 * the literals and the `localhost` name. Anything that does not parse is remote.
 */
export function endpointLocality(url: string | null | undefined): { local: boolean; host: string } | null {
  if (!url || !url.trim()) return null;
  let host: string;
  try {
    host = new URL(url.trim()).hostname.replace(/^\[|\]$/g, "").toLowerCase();
  } catch {
    return { local: false, host: url.trim() };
  }
  const local = host === "localhost" || host.endsWith(".localhost") || /^127(\.\d{1,3}){3}$/.test(host) || host === "::1";
  return { local, host };
}

/**
 * What **Test** sends to a remote endpoint, said before it is pressed (KANBAN R18): the engine's
 * `probe` posts a generated 256 px picture with the tagging prompt — not text alone. The picture is
 * never one of the person's files, so it goes whatever *Allow image bytes* says (ADR-0020 is about
 * their bytes).
 */
export function testTitle(host: string): string {
  return `Sends one request to ${host}: the tagging prompt and a generated 256 px sample picture (a red disc) — never one of your files, so it goes even with image bytes not allowed`;
}

/**
 * CLOUD TAGGING's Test, answered (designs 2 §16): `Answered from <host:port>: <reply>`, and — an
 * endpoint on this machine — that nothing needed a permission (ADR-0020); or the engine's error.
 */
export function taggerAnswer(test: { ok: boolean; endpoint?: string | null; reply?: string | null; error?: string | null }): string {
  if (!test.ok) return test.error ?? "No answer";
  let where = test.endpoint?.trim() ?? "";
  try {
    if (where) where = new URL(where).host;
  } catch {
    // not a URL: said as it was saved
  }
  const local = endpointLocality(test.endpoint)?.local ?? false;
  return `Answered${where ? ` from ${where}` : ""}: ${test.reply ?? ""}${local ? " — on this machine, so no permission is needed" : ""}`;
}

/** KB as the size fields show them: MB to one decimal. */
export const kbToMb = (kb: number): string => (kb / 1024).toFixed(1);

/** A typed MB back to KB, or null when it is not a number. */
export function mbToKb(typed: string): number | null {
  const n = Number(typed.trim());
  return Number.isFinite(n) && n > 0 ? Math.round(n * 1024) : null;
}

/** UI-SPEC §11.4's defaults: 1 / 4 / 8 MB, cap 10 MB. */
export const SIZE_DEFAULTS: Pick<Settings, "m_kb" | "l_kb" | "xl_kb" | "cap_kb"> = { m_kb: 1024, l_kb: 4096, xl_kb: 8192, cap_kb: 10240 };

/** "just now", "5 min ago", "3 h ago", "2 days ago". */
export function ago(unixSeconds: number, now = Date.now() / 1000): string {
  const s = Math.max(0, now - unixSeconds);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return `${plural(Math.floor(s / 86400), "day")} ago`;
}

/** What a write to `update_settings` must carry: everything read, the write-only fields left out. */
export function settingsWrite(current: Settings, patch: Partial<Settings>): Settings {
  const { api_key_configured: _read, api_key: _key, clear_api_key: _clear, ...kept } = current;
  return { ...kept, ...patch };
}

/** The MCP card's pill (UI-SPEC §11.5): the state in a glyph and words, and its tone. */
export function mcpPill(status: Pick<McpServerStatus, "state" | "port"> | null): { label: string; tone: "on" | "off" | "warning" | "danger" } {
  if (!status) return { label: "…", tone: "off" };
  switch (status.state) {
    case "listening":
      return { label: `● listening · 127.0.0.1:${status.port}`, tone: "on" };
    case "starting":
      return { label: `◌ starting · 127.0.0.1:${status.port}`, tone: "warning" };
    case "restarting":
      return { label: "↻ restarting", tone: "warning" };
    case "failed":
      return { label: "✕ stopped", tone: "danger" };
    case "unavailable":
      return { label: "— unavailable", tone: "off" };
    default:
      return { label: "○ offline", tone: "off" };
  }
}

/** The MCP card's status line: what it is doing, and why not when it is not. */
export function mcpLine(status: McpServerStatus | null): string {
  if (!status) return "Reading the MCP server's state…";
  switch (status.state) {
    case "listening":
      return `Listening on ${status.endpoint}. A host on this machine connects with the access token.`;
    case "starting":
      return `Starting on port ${status.port}…${mcpTry(status)}`;
    case "restarting": {
      const r = status.restart;
      const when = r?.in_ms != null ? ` in ${Math.max(1, Math.ceil(r.in_ms / 1000))} s` : "";
      return `Not running${status.error ? `: ${status.error}` : ""}. Starting it again${when}${mcpTry(status)}…`;
    }
    case "failed":
      return `Not running${status.error ? `: ${status.error}` : ""}. Switch it off and on, or choose another port, to try again.`;
    case "unavailable":
      return `Not available here${status.error ? `: ${status.error}` : ""}.`;
    default:
      return `Off — nothing listens on port ${status.port}.`;
  }
}

/** Which automatic restart this is, when one is under way: " (try 2 of 5)". */
const mcpTry = (status: McpServerStatus): string => (status.restart ? ` (try ${status.restart.attempt} of ${status.restart.max_attempts})` : "");

/** Where the token rests, said under it. */
export const mcpTokenHome = (kept: boolean): string =>
  kept ? "Kept in this computer's credential store until you regenerate it." : "Held for this run only — the next start makes a new one.";

/**
 * A host's registration command for `endpoint` — from `crates/lodestash-mcp/README.md` (checked
 * against the CLIs' `--help`). The token is never written into it: the command reads
 * `LODESTASH_MCP_TOKEN`, so the secret stays out of shell history and off the page.
 */
export function mcpHostCommands(endpoint: string): { host: string; command: string }[] {
  return [
    { host: "Claude Code", command: `claude mcp add --transport http lodestash ${endpoint} --header "Authorization: Bearer $LODESTASH_MCP_TOKEN"` },
    { host: "Codex", command: `codex mcp add lodestash --url ${endpoint} --bearer-token-env-var LODESTASH_MCP_TOKEN` },
  ];
}

/** A typed port, or null when it is not one the server may use (1024–65535, as the engine says). */
export function mcpPort(typed: string): number | null {
  const n = Number(typed.trim());
  return typed.trim() !== "" && Number.isInteger(n) && n >= 1024 && n <= 65535 ? n : null;
}

/** What a tool does to the library, in words — said after its summary in ALLOWED ACTIONS. */
const EFFECT_WORDS: Record<AgentTool["effect"], string> = {
  read: "reads only",
  write: "changes the library",
  job: "starts a job",
  gated: "waits for your approval",
};

/** An ALLOWED ACTIONS row's line: the tool's own description, then what it does to the library. */
export const agentToolLine = (tool: Pick<AgentTool, "summary" | "effect">): string => `${tool.summary} · ${EFFECT_WORDS[tool.effect]}`;

/** `mcp_vocabulary_policy` (ENGINE-API §8.5): how an agent's tag terms are admitted. */
export type VocabularyPolicy = "open" | "controlled" | "extend_with_approval";

/** The stops in the drawn order: from the most an agent may write to the least. */
export const VOCABULARY_POLICIES: { value: VocabularyPolicy; label: string; title: string }[] = [
  { value: "open", label: "Open", title: "Any in-schema tag" },
  { value: "extend_with_approval", label: "Extend with approval", title: "Your traits, plus proposals you approve" },
  { value: "controlled", label: "Controlled", title: "Your traits only" },
];

/** What each policy admits, in the card's words (the prototype's, UI-SPEC §11.5). */
export function vocabularyLine(policy: VocabularyPolicy): string {
  switch (policy) {
    case "open":
      return "An agent may write any in-schema tag, new words included. A trait scoped to another media type is still refused.";
    case "controlled":
      return "An agent tags only with your traits that apply to the asset. Proposals for new ones are refused.";
    case "extend_with_approval":
      return "An agent tags with your traits that apply to the asset; a new trait or category is a proposal you approve first. The default.";
  }
}

/** Longest agent producer the engine takes (`MAX_AGENT_PRODUCER_CHARS`, ENGINE-API §8.3). */
export const PRODUCER_MAX = 64;
/** Names the app's own taggers write as (ADR-0017): an agent is never credited as one of them. */
const RESERVED_PRODUCERS = ["legacy", "legacy-agent", "siglip-zeroshot", "clap-zeroshot", "filename"];
const RESERVED_PREFIXES = ["ollama@", "openai-compatible@"];

/**
 * Why a typed agent producer cannot be saved, or null when it can (blank clears it) — the
 * engine's rule (`agent_producer_problem`), said before the round trip; the engine checks again.
 */
export function producerProblem(typed: string): string | null {
  const id = typed.trim();
  if (id === "") return null;
  if ([...id].length > PRODUCER_MAX) return `At most ${PRODUCER_MAX} characters.`;
  const bad = [...id].find((c) => !/[A-Za-z0-9._@:+-]/.test(c));
  if (bad !== undefined) return `“${bad}” cannot be in a producer — use letters, digits and . _ @ : + -`;
  const lower = id.toLowerCase();
  if (RESERVED_PRODUCERS.includes(lower) || RESERVED_PREFIXES.some((p) => lower.startsWith(p))) return "That is a name Lodestash's own taggers write as — choose another.";
  return null;
}

/** The Agent producer well's line: what it is for, and what follows from its absence. */
export function producerLine(stored: string | null | undefined): string {
  return stored
    ? `An agent's tags, reviews and proposals are credited to ai:${stored}.`
    : "What an agent's tags are credited to, as ai:<name>. Until it is set, agents cannot write or review tags.";
}

/** The stored word as a policy; a word this UI does not know is the closed one, as the engine reads it. */
export const vocabularyPolicy = (stored: string | null | undefined): VocabularyPolicy | null =>
  stored == null ? null : stored === "open" || stored === "extend_with_approval" ? stored : "controlled";

/**
 * What FILE BYTES TO AGENTS comes to (ADR-0032), from the engine's own answer
 * (`agent_bytes_released`) — the card never works out the most restrictive consent itself. Named
 * for the one destination there is; with several, for every agent. `on`: something may be sent.
 */
export function bytesSummary(released: readonly string[] | null | undefined, master: boolean, destinations: readonly Pick<AgentDestination, "name" | "remote">[]): { text: string; on: boolean } {
  const got = master && destinations.length > 0 ? (released ?? []) : [];
  const words = [got.includes("visual") ? "images" : null, got.includes("audio") ? "audio" : null].filter(Boolean);
  if (words.length === 0) return { text: "Agents get metadata only — never a preview or a file.", on: false };
  const one = destinations.length === 1 ? destinations[0] : null;
  const where = (d: Pick<AgentDestination, "remote">) => (d.remote ? "remote" : "local");
  const who = !one ? "Every agent" : one.name?.trim() ? `${one.name.trim()} (${where(one)})` : `An unnamed ${where(one)} host`;
  return { text: `${who} may receive ${words.join(" and ")}.`, on: true };
}

/** A destination list with one entry changed — a remote destination never keeps sound consent. */
export function destinationEdit(list: readonly AgentDestination[], index: number, patch: Partial<AgentDestination>): AgentDestination[] {
  return list.map((d, i) => {
    if (i !== index) return d;
    const next = { ...d, ...patch };
    // Changing a carried-over destination is answering its notice.
    next.carried_over = false;
    if (next.remote) next.audio_bytes = false;
    return next;
  });
}

/** A new, unnamed local destination with no consent — the engine names its id. */
export const NEW_DESTINATION: AgentDestination = { id: "", name: "", remote: false, visual_bytes: false, audio_bytes: false, carried_over: false };

/** The list with a new destination at its end. */
export const destinationAdded = (list: readonly AgentDestination[]): AgentDestination[] => [...list, { ...NEW_DESTINATION }];

/**
 * ALLOWED ACTIONS' **Read-only** preset (R14; ADR-0039 §7): the switched-off list once every tool
 * that writes is off — a tool writes when its catalog effect is anything but `read` (it changes
 * the library, starts a job or waits for approval). Reads stay as they were: the preset never
 * switches a tool on. `before` is the list as the person sees it now (the rows' switches, and any
 * stored name the catalog no longer has), for Undo; `switched` how many it turns off. Null when
 * every tool that writes is already off.
 */
export function readOnlyPreset(tools: readonly Pick<AgentTool, "name" | "effect" | "enabled">[], stored: readonly string[]): { disabled: string[]; before: string[]; switched: number } | null {
  const names = new Set(tools.map((t) => t.name));
  const before = [...tools.filter((t) => !t.enabled).map((t) => t.name), ...stored.filter((n) => !names.has(n))];
  const turning = tools.filter((t) => t.enabled && t.effect !== "read").map((t) => t.name);
  if (turning.length === 0) return null;
  return { disabled: [...before, ...turning], before, switched: turning.length };
}

/** Why Read-only cannot act now, or undefined when it can. */
export const readOnlyUnavailable = (tools: readonly Pick<AgentTool, "name" | "effect" | "enabled">[]): string | undefined =>
  readOnlyPreset(tools, []) ? undefined : "Every tool that changes the library is already off";

/** The preset's toast: what it did, and that reads were left alone. */
export const readOnlyToast = (switched: number): string => `Read-only — switched off ${plural(switched, "tool")} that change the library; reads stay as they were`;

/** What the person asks of an agent destination's own token (ADR-0044). */
export type DestinationTokenAction = "create" | "reveal" | "hide" | "copy" | "regenerate" | "revoke";

/**
 * An agent destination's own access token (ADR-0044), in the card's words: none — its host uses
 * the server's token and gets what every destination allows — or one only its host holds.
 */
export function destinationTokenLine(own: boolean): string {
  return own
    ? "Only this host holds it, so it gets this destination's consent alone. Revoke it, or remove the destination, and the host is refused."
    : "Without one, this host uses the server's access token and gets only what every destination allows. With one, Lodestash knows it is this host.";
}

/** "· 25 of 27 on" — beside ALLOWED ACTIONS. */
export const agentToolsCount = (tools: Pick<AgentTool, "enabled">[]): string => `· ${tools.filter((t) => t.enabled).length} of ${tools.length} on`;

/**
 * The preview cache against its cap (UI-SPEC §11.6, designs 3 §3): how full it is (0–1), the bar's
 * tone — green, amber past 80 %, red over — and the headroom in words ("8.0 GB free", "over by 0.4 GB").
 */
export function previewCap(capGb: number, usedBytes: number): { share: number; tone: "success" | "warning" | "danger"; free: string } {
  const cap = Math.max(0, capGb) * 1024 ** 3;
  const share = cap > 0 ? usedBytes / cap : 1;
  const gb = (bytes: number) => (bytes / 1024 ** 3).toFixed(1);
  if (usedBytes > cap) return { share: 1, tone: "danger", free: `over by ${gb(usedBytes - cap)} GB` };
  return { share, tone: share > 0.8 ? "warning" : "success", free: `${gb(cap - usedBytes)} GB free` };
}
