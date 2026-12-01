<script lang="ts">
  import { ApiError } from "../api/client";
  import type { AgentDestination, AppPlace, ExportBatch, ImportBatch, JobRow, MatchCount, ModelRow, Settings, SourceExcludeRow, SourceRow, TaggerTest } from "../api/generated";
  import { frameResources } from "../data/frame";
  import { opMutation } from "../data/mutations";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { formatBytes } from "../features/asset/present";
  import { FolderLocator } from "../features/relink/folder.svelte";
  import { Locator } from "../features/relink/locate.svelte";
  import { plural } from "../features/packages/packages";
  import { keptPart } from "../features/projects/projects";
  import { readOnlyPreset, readOnlyToast, settingsWrite, type DestinationTokenAction } from "../features/settings/settings";
  import SettingsScreen from "../screens/SettingsScreen.svelte";
  import { ConfirmDialog } from "../ui";
  import { approvals } from "./approvals.svelte";
  import RetargetFlow from "./RetargetFlow.svelte";
  import type { Services } from "./services.svelte";

  /**
   * Settings on the engine (UI-SPEC §11, §19). Sources: `list_sources`, `add_source` (after the
   * folder dialog; a job), `set_source_watch`, the exclusions, `rescan_source` (a job), and a
   * relink — `pick_folder` (or, where the app has none, the folder typed under the library), then
   * `relink_preview`'s count shown before `relink_source` moves anything; one missing file's
   * **Locate…** (`features/relink/locate.svelte.ts`, shared with Quick Look), and a folder's
   * **Locate folder…** — `relink_folder_preview`'s verdict before `relink_folder` relinks its files
   * in one step (`features/relink/folder.svelte.ts`). Models: `models_status`, `download_model` (a job; refused by a profile with no models
   * folder, and the refusal is what is said), `remove_models`. Settings: `get_settings` /
   * `update_settings`, `api_presets`, `test_tagger`. MCP: `mcp_server_status` (re-read on the feed's
   * config generation, which the server's own state changes move too), `reveal_mcp_token` — asked
   * only when the person presses Show or Copy, never cached, forgotten on Hide and on a regenerate —
   * and `regenerate_mcp_token`; ALLOWED ACTIONS: `list_agent_tools`, `set_agent_tool` (one switch
   * per write, so two flipped at once both land) and the **Read-only** preset — one `update_settings`
   * write of the switched-off list, every tool whose catalog effect is not a read added to it, with
   * the list as it was kept for the toast's **Undo** (R14). A destination's own token (ADR-0044):
   * `regenerate_destination_token` (made, or replaced), `revoke_destination_token`, and
   * `reveal_destination_token` asked only on Show or Copy, held while shown and forgotten on Hide,
   * a regenerate, a revoke and leaving the screen. Storage: `storage_usage`, `reclaim_workspace`,
   * `clear_preview_cache`, and a cached pack's **Retarget…** — Packages' own flow (`RetargetFlow`). The bridge: `bridge_status`. Requests: `list_jobs`' waiting rows,
   * `approve_job` / `deny_job`. History: `recent_imports` / `recent_exports` and their undo.
   * ABOUT: `app_info`, `open_app_place` (a folder, or the notices file), and the guide's and the
   * release page's links through `open_external`.
   */
  let { services, jump = null }: { services: Services; /** A Settings card to bring into view (the command palette's jumps). */ jump?: { section: string; n: number } | null } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const catalog = ["catalog"] as const;
  const config = ["config"] as const;
  const writes = {
    addSource: opMutation(client, "add_source", ["jobs", "catalog"]),
    watch: opMutation(client, "set_source_watch", catalog),
    exclude: opMutation(client, "add_source_exclude", catalog),
    unexclude: opMutation(client, "remove_source_exclude", catalog),
    rescan: opMutation(client, "rescan_source", ["jobs", "catalog"]),
    relink: opMutation(client, "relink_source", catalog),
    relinkAsset: opMutation(client, "relink_asset", catalog),
    relinkFolder: opMutation(client, "relink_folder", catalog),
    download: opMutation(client, "download_model", ["jobs", "config"]),
    removeModels: opMutation(client, "remove_models", config),
    settings: opMutation(client, "update_settings", config),
    regenerate: opMutation(client, "regenerate_mcp_token", config),
    tool: opMutation(client, "set_agent_tool", config),
    regenerateDestination: opMutation(client, "regenerate_destination_token", config),
    revokeDestination: opMutation(client, "revoke_destination_token", config),
    reclaim: opMutation(client, "reclaim_workspace", catalog),
    clearPreviews: opMutation(client, "clear_preview_cache", catalog),
    approve: opMutation(client, "approve_job", ["jobs"]),
    deny: opMutation(client, "deny_job", ["jobs"]),
    undoImport: opMutation(client, "undo_import", catalog),
    undoExport: opMutation(client, "undo_export", catalog),
  };

  const sources = useResource(cache, () => opResource(client, "list_sources", {}, catalog));
  let openId = $state<number | null>(null);
  const excludeRows = useResource(cache, () => (openId === null ? null : opResource(client, "list_source_excludes", { source_id: openId }, catalog)));
  // With the catalog too: a re-index's count (`ModelRow.reindexing`, R15) moves as the lane works.
  const models = useResource(cache, () => opResource(client, "models_status", {}, ["config", "jobs", "catalog"]));
  const settings = useResource(cache, () => opResource(client, "get_settings", {}, config));
  const presets = useResource(cache, () => opResource(client, "api_presets", {}, config));
  const storage = useResource(cache, () => opResource(client, "storage_usage", {}, catalog));
  const bridge = useResource(cache, () => opResource(client, "bridge_status", {}, ["config", "catalog"]));
  const mcp = useResource(cache, () => opResource(client, "mcp_server_status", {}, config));
  const tools = useResource(cache, () => opResource(client, "list_agent_tools", {}, config));
  const jobs = useResource(cache, () => frameResources(client).jobs());
  const imports = useResource(cache, () => opResource(client, "recent_imports", {}, catalog));
  const exports = useResource(cache, () => opResource(client, "recent_exports", {}, catalog));
  // A model download makes the models folder: re-read with the jobs, as `models_status` is.
  const about = useResource(cache, () => opResource(client, "app_info", {}, ["config", "jobs"]));

  let busy = $state<string[]>([]);
  let retargeting = $state<ReturnType<typeof RetargetFlow>>();
  /** The cached packs with a retarget request out (their Retarget… waits). */
  let retargetBusy = $state<number[]>([]);
  let sourceBusy = $state<number[]>([]);
  let tagger = $state<TaggerTest | null>(null);
  /** The MCP access token while the person has asked to see it; never in the resource cache. */
  let mcpToken = $state<string | null>(null);
  /** Destinations' own tokens while the person has asked to see them, by id; never cached. */
  let destinationTokens = $state<Record<string, string>>({});
  /** A relink awaiting the person's yes: the folder chosen and what it accounts for. */
  let relinking = $state<{ source: SourceRow; path: string; match: MatchCount } | null>(null);

  // ---- missing files (UI-SPEC §11.1 "Missing files") ----
  /** The source whose missing files are open. */
  let missingId = $state<number | null>(null);
  const missingRows = useResource(cache, () => (missingId === null ? null : opResource(client, "missing_files", { source_id: missingId, limit: 50 }, catalog)));
  /** Locate… — the file dialog or a typed path, the verdict, then Relink. */
  const locator = new Locator({ client, mutations, relink: writes.relinkAsset, toasts, report: (e) => services.report(e) });
  /** Locate folder… — a folder of missing files: the folder dialog or a typed path, the verdict, then Relink N files. */
  const folders = new FolderLocator({ client, mutations, relink: writes.relinkFolder, toasts, report: (e) => services.report(e) });

  function openMissing(source: SourceRow | null) {
    missingId = source?.id ?? null;
    locator.reset();
    folders.reset();
  }

  /** The library whose new folder is typed: the app has no folder dialog (503). */
  let relinkTypingFor = $state<number | null>(null);

  const signal = () => new AbortController().signal;

  /** Run a write under `key`; a refusal with nowhere else to be said is a toast. The answer, or null. */
  async function run<T>(key: string, work: () => Promise<T>): Promise<T | null> {
    busy = [...busy, key];
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    } finally {
      busy = busy.filter((k) => k !== key);
    }
  }

  async function forSource<T>(source: SourceRow, work: () => Promise<T>): Promise<T | null> {
    sourceBusy = [...sourceBusy, source.id];
    try {
      return await run(`source:${source.id}`, work);
    } finally {
      sourceBusy = sourceBusy.filter((id) => id !== source.id);
    }
  }

  /** The folder dialog, asked of the app; null when cancelled or refused (the refusal is said). */
  async function pickFolder(title: string): Promise<string | null> {
    const { path, none } = await askFolder(title);
    if (none) services.report(none);
    return path;
  }

  /**
   * The folder dialog: what was chosen, or — when the app has no dialog at all (`503`) — that
   * refusal, for the caller to say or to answer with a typed path. Any other refusal is said here.
   */
  async function askFolder(title: string): Promise<{ path: string | null; none: ApiError | null }> {
    try {
      return { path: (await client.call("pick_folder", { title }, { signal: signal() })).data.path ?? null, none: null };
    } catch (e) {
      if (e instanceof ApiError && (e.code === "unavailable" || e.status === 503)) return { path: null, none: e };
      services.report(e as ApiError);
      return { path: null, none: null };
    }
  }

  async function addSource() {
    const path = await pickFolder("Add a folder of assets");
    if (path && (await run("add", () => mutations.run(writes.addSource, { path })))) toasts.show(`Adding ${path} — the tray shows the scan`);
  }

  async function watch(source: SourceRow, on: boolean) {
    if (await forSource(source, () => mutations.run(writes.watch, { source_id: source.id, watch: on }))) toasts.show(on ? `Watching ${source.name} again` : `${source.name} is paused — it stays in the catalog, and is not scanned`, { tone: on ? "gold" : "muted" });
  }

  async function exclude(source: SourceRow, kind: "folder" | "asset", value: string) {
    if (await forSource(source, () => mutations.run(writes.exclude, { source_id: source.id, kind, value }))) toasts.show(`${source.name}: the next scan skips ${value}`, { tone: "muted" });
  }

  async function unexclude(source: SourceRow, row: SourceExcludeRow) {
    if (await forSource(source, () => mutations.run(writes.unexclude, { source_id: source.id, kind: row.kind, value: row.value }))) toasts.show(`${source.name}: ${row.value} is scanned again`, { tone: "muted" });
  }

  async function rescan(source: SourceRow) {
    if (await forSource(source, () => mutations.run(writes.rescan, { source_id: source.id }))) toasts.show(`Rescanning ${source.name} — the tray shows it`);
  }

  /** **Relink…**: the folder dialog — or, where the app has none, a typed folder under the row. */
  async function relink(source: SourceRow) {
    relinkTypingFor = null;
    const { path, none } = await askFolder(`Where is ${source.name} now?`);
    if (none) relinkTypingFor = source.id;
    if (path) await relinkTo(source, path);
  }

  /** `relink_preview`'s count for `path`, shown before `relink_source` moves anything. */
  async function relinkTo(source: SourceRow, path: string) {
    const preview = await forSource(source, () => client.call("relink_preview", { source_id: source.id, path }, { signal: signal() }));
    if (preview) relinking = { source, path, match: preview.data };
  }

  async function applyRelink() {
    const r = relinking;
    relinking = null;
    if (r && (await forSource(r.source, () => mutations.run(writes.relink, { source_id: r.source.id, path: r.path })))) {
      relinkTypingFor = null;
      toasts.show(`${r.source.name} now points at ${r.path}`);
    }
  }

  async function download(model: ModelRow) {
    if (await run(`download:${model.id}`, () => mutations.run(writes.download, { model: model.id }))) toasts.show(`Downloading ${model.label} — the tray shows how far it got`);
  }

  async function saveSettings(patch: Partial<Settings>) {
    const current = settings.data;
    if (!current) return;
    if (await run("settings", () => mutations.run(writes.settings, settingsWrite(current, patch)))) toasts.show("Settings saved", { tone: "muted" });
  }

  /** The MCP access token, asked of the app now (the person's session only). */
  async function mcpTokenNow(): Promise<string | null> {
    const answer = await run("mcp", () => client.call("reveal_mcp_token", {}, { signal: signal() }));
    return answer?.data.token ?? null;
  }

  async function copy(text: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      toasts.show(`Copied ${what}`, { tone: "muted" });
    } catch {
      toasts.show("The clipboard is not available to this window", { tone: "warning" });
    }
  }

  async function regenerate() {
    mcpToken = null;
    if (await run("mcp", () => mutations.run(writes.regenerate, {}))) toasts.show("↻ New MCP access token — give it to every host that uses this server", { tone: "gold" });
  }

  async function tool(name: string, on: boolean) {
    if (await run(`tool:${name}`, () => mutations.run(writes.tool, { name, enabled: on }))) toasts.show(on ? `${name} is allowed again` : `${name} is switched off — an agent calling it is refused`, { tone: on ? "gold" : "muted" });
  }

  /** **Read-only** (R14): every tool that writes off in one write; Undo puts the list back. */
  async function readOnly() {
    const current = settings.data;
    const list = tools.data?.tools;
    if (!current || !list) return;
    const preset = readOnlyPreset(list, current.mcp_disabled_tools);
    if (!preset) return;
    const done = await run("tools", () => mutations.run(writes.settings, settingsWrite(current, { mcp_disabled_tools: preset.disabled })));
    if (done) toasts.show(readOnlyToast(preset.switched), { tone: "muted", action: { label: "Undo", run: () => void undoReadOnly(preset.before) } });
  }

  async function undoReadOnly(before: string[]) {
    const current = settings.data;
    if (current && (await run("tools", () => mutations.run(writes.settings, settingsWrite(current, { mcp_disabled_tools: before }))))) toasts.show("The tool switches are back as they were", { tone: "muted" });
  }

  const forgetToken = (id: string) => {
    const { [id]: _gone, ...rest } = destinationTokens;
    destinationTokens = rest;
  };

  /** Destination `id`'s own token, asked of the app now (the person's session only). */
  async function destinationTokenNow(id: string): Promise<string | null> {
    const answer = await run(`token:${id}`, () => client.call("reveal_destination_token", { destination_id: id }, { signal: signal() }));
    return answer?.data.token ?? null;
  }

  async function destinationToken(d: AgentDestination, action: DestinationTokenAction) {
    const id = d.id;
    if (!id) return; // not stored yet: it has no token to make
    const who = d.name || "This destination";
    if (action === "reveal") {
      const token = await destinationTokenNow(id);
      if (token) destinationTokens = { ...destinationTokens, [id]: token };
    } else if (action === "hide") {
      forgetToken(id);
    } else if (action === "copy") {
      const token = await destinationTokenNow(id);
      if (token) await copy(token, `${who}'s access token — give it to that host only`);
    } else if (action === "revoke") {
      forgetToken(id);
      if (await run(`token:${id}`, () => mutations.run(writes.revokeDestination, { destination_id: id }))) toasts.show(`${who} has no token of its own — the host that held it is refused`, { tone: "muted" });
    } else {
      forgetToken(id);
      if (await run(`token:${id}`, () => mutations.run(writes.regenerateDestination, { destination_id: id })))
        toasts.show(action === "create" ? `✓ ${who} has its own token — Show or Copy it into that host` : `↻ New token for ${who} — the old one is refused`, { tone: action === "create" ? "success" : "gold" });
    }
  }

  async function test() {
    const answer = await run("test", () => client.call("test_tagger", {}, { signal: signal() }));
    if (answer) tagger = answer.data;
  }

  async function reclaim() {
    const done = await run("reclaim", () => mutations.run(writes.reclaim, {}));
    if (done) toasts.show(`Reclaimed ${formatBytes(done.data.freed_bytes)} — ${plural(done.data.removed, "folder")}${done.data.log ? `, listed in ${done.data.log}` : ""}`);
  }

  async function clearPreviews() {
    const done = await run("previews", () => mutations.run(writes.clearPreviews, {}));
    if (done) toasts.show(`Cleared the preview cache — ${plural(done.data.removed, "file")}; previews are drawn again as they are needed`, { tone: "muted" });
  }

  async function decide(job: JobRow, yes: boolean) {
    if (await run(`job:${job.job_id}`, () => mutations.run(yes ? writes.approve : writes.deny, { job_id: job.job_id }))) toasts.show(yes ? `Approved: ${job.label}` : `Denied: ${job.label}`, { tone: yes ? "success" : "muted" });
  }

  /** ABOUT's Open folder / View third-party notices: the place is named, the app finds it. */
  async function openPlace(place: AppPlace) {
    await run(`place:${place}`, () => client.call("open_app_place", { place }, { signal: signal() }));
  }

  /** ABOUT's User guide ↗ / Release notes ↗, in the person's browser. */
  async function openLink(url: string) {
    await run("link", () => client.call("open_external", { url }, { signal: signal() }));
  }

  async function undo(kind: "import" | "export", batch: ImportBatch | ExportBatch) {
    const done = await run(`undo:${batch.batch_id}`, () => mutations.run(kind === "import" ? writes.undoImport : writes.undoExport, { batch_id: batch.batch_id }));
    if (!done) return;
    const { changed, refused, failed } = done.data;
    toasts.show(`Undone: ${plural(changed, "file")} removed to the Recycle Bin${refused ? ` · ${refused} left alone (gone already, or outside the run's folder)` : ""}${keptPart(done.data)}${failed ? ` · ${failed} could not be removed` : ""}`, { tone: failed ? "warning" : "gold" });
  }
</script>

<SettingsScreen
  {jump}
  sources={sources.data?.sources ?? []}
  sourcesLoading={sources.data === undefined && sources.error === null}
  sourcesFailure={sources.data === undefined ? (sources.error?.message ?? null) : null}
  excludes={openId === null ? null : { id: openId, rows: excludeRows.data?.excludes ?? null }}
  {sourceBusy}
  models={models.data ?? null}
  settings={settings.data ?? null}
  presets={presets.data?.presets ?? []}
  storage={storage.data ?? null}
  storageFailure={storage.data === undefined ? (storage.error?.message ?? null) : null}
  bridge={bridge.data ?? null}
  mcp={mcp.data ?? null}
  {mcpToken}
  mcpTools={tools.data?.tools ?? null}
  {destinationTokens}
  requests={(jobs.data?.active ?? []).filter((j) => j.state === "awaiting_approval")}
  imports={imports.data?.batches ?? []}
  exports={exports.data?.batches ?? []}
  {tagger}
  busy={[...busy, ...retargetBusy.map((id) => `retarget:${id}`)]}
  onaddsource={() => void addSource()}
  onwatch={(s, on) => void watch(s, on)}
  onexcludes={(s) => (openId = s?.id ?? null)}
  onexclude={(s, kind, value) => void exclude(s, kind, value)}
  onunexclude={(s, row) => void unexclude(s, row)}
  onrescan={(s) => void rescan(s)}
  onrelink={(s) => void relink(s)}
  {relinkTypingFor}
  onrelinkpath={(s, path) => void relinkTo(s, path)}
  missing={missingId === null
    ? null
    : { id: missingId, rows: missingRows.data?.files ?? null, total: missingRows.data?.total ?? 0, judged: locator.judged, typingFor: locator.typingFor, waiting: locator.waiting, folder: { judged: folders.judged, typingFor: folders.typingFor, waiting: folders.waiting }, busy: locator.busy || folders.busy }}
  onmissing={openMissing}
  missingActions={{
    onlocate: (row) => {
      folders.reset();
      void locator.locate(row);
    },
    onpath: (row, path) => void locator.judge(row, path),
    onrelink: (row, verdict) => void locator.relink(row, verdict),
    oncancel: () => (locator.judged = null),
    onlocatefolder: (from) => {
      locator.reset();
      if (missingId !== null) void folders.locate({ source_id: missingId, from });
    },
    onfolderpath: (from, path) => missingId !== null && void folders.judge({ source_id: missingId, from }, path),
    onrelinkfolder: (from) => missingId !== null && void folders.relink({ source_id: missingId, from }),
    onfoldercancel: () => folders.reset(),
  }}
  ondownload={(m) => void download(m)}
  onremovemodels={() => void run("models", () => mutations.run(writes.removeModels, {})).then((d) => d && toasts.show("Removed the local models", { tone: "muted" }))}
  onsettings={(p) => void saveSettings(p)}
  ontest={() => void test()}
  onreclaim={() => void reclaim()}
  onclearpreviews={() => void clearPreviews()}
  onretarget={(pack) => void retargeting?.retarget(pack)}
  onapprove={(j) => void decide(j, true)}
  ondeny={(j) => void decide(j, false)}
  onreview={(j) => approvals.show(j.job_id)}
  onundoimport={(b) => void undo("import", b)}
  onundoexport={(b) => void undo("export", b)}
  onmcpreveal={() => void mcpTokenNow().then((t) => (mcpToken = t))}
  onmcphide={() => (mcpToken = null)}
  onmcpcopy={(text, what) => void copy(text, what)}
  onmcpcopytoken={() => void mcpTokenNow().then((t) => (t ? copy(t, "the MCP access token") : undefined))}
  onmcpregenerate={() => void regenerate()}
  onmcptool={(name, on) => void tool(name, on)}
  onmcpreadonly={() => void readOnly()}
  ondestinationtoken={(d, action) => void destinationToken(d, action)}
  about={about.data ?? null}
  aboutFailure={about.data === undefined ? (about.error?.message ?? null) : null}
  onopenplace={(place) => void openPlace(place)}
  onlink={(url) => void openLink(url)}
/>

<ConfirmDialog
  open={relinking !== null}
  title="Point the library at this folder?"
  message={relinking ? `◆ ${relinking.match.matched.toLocaleString("en-US")} of ${relinking.match.total.toLocaleString("en-US")} files found by their path in ${relinking.path}${relinking.match.total - relinking.match.matched > 0 ? ` — ${(relinking.match.total - relinking.match.matched).toLocaleString("en-US")} would stay unavailable` : ""}. A relink renames, it does not re-scan: every asset keeps its tags, stars and history.` : ""}
  confirmLabel={relinking ? `Relink ${relinking.match.total.toLocaleString("en-US")} assets` : "Relink"}
  onconfirm={() => void applyRelink()}
  oncancel={() => (relinking = null)}
/>

<RetargetFlow bind:this={retargeting} bind:busy={retargetBusy} {services} />
