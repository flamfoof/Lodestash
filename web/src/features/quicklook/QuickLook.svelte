<script lang="ts">
  import { isControl, type KeyHandler } from "../../app/keymap.svelte";
  import type { Playback } from "../../state/playback";
  import { AudioTransport, Button, Dialog, IconButton, PanelTitle, StatList, StatusLine, Text, TextLink, Thumb, TraitChip, TypeMark, Waveform } from "../../ui";
  import { intentFor, whyNot, type AssetActionId, type AssetIntent } from "../asset/actions";
  import type { AssetSummary, ProjectRef, TraitDef } from "../asset/model";
  import { chipOf, formatClock, importedState, peekLabel, statRows, typeTone, userStatus } from "../asset/present";
  import type { Locator } from "../relink/locate.svelte";
  import type { MaterialMaps } from "../../api/generated";
  import { mapLines } from "../viewer3d/maps";
  import type { MeshSource, ViewerStatus } from "../viewer3d/source";
  import Unreachable from "./Unreachable.svelte";

  /**
   * Quick Look (UI-SPEC §14, FEATURES §7.3): a closer look at one asset without leaving where you
   * were. A `Dialog`, so the scrim, the focus trap, the inert page behind it and the return of
   * focus are the dialog's; what is here is what it shows and which keys it adds.
   *
   * **Left**, what is being looked at, by type: a picture whole (never cropped, always at full
   * detail); an identified model — or a material on its shader ball, wearing its albedo, every map
   * it declares named over it (`asset_material_maps`) — in the orbit viewport (`features/viewer3d`), its pre-render showing
   * while the mesh loads and staying, with the reason in its caption, when there is no 3D view; a
   * sound's waveform over the transport; an asset whose file cannot be reached (UI-SPEC §11.1), the
   * honest panel instead (`Unreachable`: why, the declared path, Locate… / Relink library… / Copy
   * path). **Right**, what it is: name, status,
   * the stat block, its traits (read-only here), and **Stage / Import** for an identified asset,
   * through `actions.ts` like every other place that offers them.
   *
   * **Keys**, bound in the dialog's scope so nothing global answers behind it: `Esc` closes (the
   * dialog's own), `Space` closes — Space is the toggle that opened it — and `←` `→` step. Each is
   * left to a control that uses it: Space to a focused button, the arrows to the scrubber and to
   * the focused viewport (which orbits with them). `F` fits the model back in view.
   *
   * It holds nothing: `asset` is what to show (null: closed), `playback` and `peaks` come from
   * whoever owns playback, `meshes` is where a model's bytes are read, and stepping, seeking and
   * closing are reported. The owner decides what "next" is.
   */
  let {
    asset,
    project,
    traits = [],
    playback = null,
    peaks = null,
    meshes = null,
    locator = null,
    onrelinklibrary,
    onretarget,
    retargeting = [],
    oncopypath,
    onintent,
    onstep,
    onseek,
    onclose,
  }: {
    /** The asset shown; null when Quick Look is closed. */
    asset: AssetSummary | null;
    project: ProjectRef | null;
    traits?: readonly TraitDef[];
    /** What is playing, if anything. Only its state for this asset is shown. */
    playback?: Playback | null;
    /** This sound's waveform, as shares of the band's height; null while not known. */
    peaks?: readonly number[] | null;
    /** Where a model's mesh and slot textures are read; null draws the pre-render alone. */
    meshes?: MeshSource | null;
    /** The one-file relink, for an unreachable asset's **Locate…**; null offers none. */
    locator?: Locator | null;
    /** An unreachable library's **Relink library…** — Settings → WATCHED SOURCES. */
    onrelinklibrary?: () => void;
    /** An asset whose pack's archive is gone: its pack's **Retarget…** (UI-SPEC §15's flow). */
    onretarget?: (pack: { id: number; name: string }) => void;
    /** The packs a retarget is under way for. */
    retargeting?: readonly number[];
    /** An unreachable asset's **Copy path**: the path the catalog has. */
    oncopypath?: (path: string) => void;
    onintent?: (intent: AssetIntent) => void;
    /** Show the previous (-1) or the next (1) asset of the visible set. */
    onstep?: (dir: 1 | -1) => void;
    /** Move playback of this sound to `seconds`. */
    onseek?: (seconds: number) => void;
    onclose?: () => void;
  } = $props();

  const status = $derived(asset ? userStatus(asset.status) : "unidentified");
  const unidentified = $derived(status === "unidentified");
  /** Its file cannot be reached: the panel says so, and nothing reads the file. */
  const unreachable = $derived(asset?.unreachable ?? null);
  const sound = $derived(asset?.media_type === "audio" && !unreachable);
  const ctx = $derived({ targets: asset ? [asset] : [], project });
  const imported = $derived(asset ? importedState(asset, project) : null);
  /** This asset's playback: someone else's sound playing is not this one's state. */
  const mine = $derived(asset && playback?.id === asset.id ? playback : null);
  const duration = $derived(asset?.stats.duration_s ?? 0);
  /** A material: shown on its shader ball, wearing its albedo, its maps named (designs 11). */
  const material = $derived(asset?.media_type === "material");
  /** An identified model or material with somewhere to read it from: shown in the orbit viewport. */
  const orbitable = $derived((asset?.media_type === "model_3d" || material) && !unidentified && meshes !== null && !unreachable);
  /** What the viewport last reported, and for which asset — a report about the last one is stale. */
  let reported = $state<{ id: number; status: ViewerStatus } | null>(null);
  /** The viewport's chunk failed to load (the app was replaced under the window, say). */
  let unloadable = $state(false);
  const view: ViewerStatus = $derived(
    unloadable ? { state: "failed", why: "the 3D view could not be loaded" } : reported && reported.id === asset?.id ? reported.status : { state: "loading" },
  );
  /**
   * The viewport — renderer, camera, parser — is its own chunk, fetched the first time a model is
   * shown, so the Library's bundle does not carry it.
   */
  let Viewer3D = $state.raw<typeof import("../viewer3d/Viewer3D.svelte").default | null>(null);
  let fetching = false;
  $effect(() => {
    if (!orbitable || Viewer3D || fetching) return;
    fetching = true;
    import("../viewer3d/Viewer3D.svelte").then(
      (m) => (Viewer3D = m.default),
      () => (unloadable = true),
    );
  });
  let viewer = $state<{ fit(): boolean }>();
  const caption = $derived.by(() => {
    const still = material ? "shader-ball picture" : "low-res pre-render";
    if (!orbitable) return still;
    if (view.state === "ready") return "drag to orbit · right-drag pans · scroll zooms · F fits";
    if (view.state === "failed") return `${still} · no 3D view: ${view.why}`;
    return `${still} · loading the 3D view`;
  });

  /** The shown material's maps (`asset_material_maps`), and for which asset — another's are stale. */
  let maps = $state.raw<{ id: number; maps: MaterialMaps } | null>(null);
  $effect(() => {
    const id = asset?.id;
    const read = meshes?.maps;
    if (id == null || !material || unidentified || unreachable || !read) return;
    const stop = new AbortController();
    read(id, stop.signal).then(
      (answer) => {
        if (!stop.signal.aborted) maps = { id, maps: answer };
      },
      () => {
        /* no maps named: the ball is drawn all the same */
      },
    );
    return () => stop.abort();
  });
  const mapRows = $derived.by(() => {
    if (!asset || !material || maps?.id !== asset.id) return [];
    const painted = view.state === "ready" && view.settled ? view.painted > 0 : null;
    return mapLines(maps.maps.maps, painted);
  });
  const firstMissing = $derived(mapRows.findIndex((r) => r.missing));

  function run(id: AssetActionId) {
    const intent = intentFor(id, ctx);
    if (intent) onintent?.(intent);
  }

  // The scrubber keeps the arrows, and so does a typed path (the unreachable panel's Locate…).
  const scrubbing = (event: KeyboardEvent) => event.target instanceof HTMLInputElement;
  const step =
    (dir: 1 | -1): KeyHandler =>
    (event) =>
      scrubbing(event) ? false : onstep?.(dir);
  const keys: Record<string, KeyHandler> = {
    Space: (event) => (isControl(event.target) ? false : onclose?.()),
    ArrowLeft: step(-1),
    ArrowRight: step(1),
    f: () => (viewer?.fit() ? undefined : false),
  };
</script>

<Dialog
  open={asset !== null}
  title={asset ? `Quick Look: ${asset.name}` : "Quick Look"}
  size="wide"
  bare
  {keys}
  onclose={() => onclose?.()}
  scrimAttrs={{ "data-anchor": "quicklook.scrim" }}
  panelAttrs={{ "data-anchor": "quicklook" }}
>
  {#if asset}
    <Thumb size="quicklook" src={sound || unreachable || (orbitable && view.state === "ready") ? null : asset.preview_url} unknown={unidentified && !unreachable} data-anchor="quicklook.preview" data-media={asset.media_type}>
      {#if unreachable}
        {@const held = asset.package}
        <Unreachable
          name={asset.name}
          assetId={asset.id}
          pack={held?.name ?? null}
          {unreachable}
          {locator}
          {onrelinklibrary}
          onretarget={held && onretarget ? () => onretarget({ id: held.id, name: held.name }) : undefined}
          retargeting={!!held && retargeting.includes(held.id)}
          oncopy={(path) => oncopypath?.(path)}
        />
      {:else if sound}
        <div class="sound">
          <Waveform
            peaks={peaks ?? []}
            played={mine && duration > 0 ? mine.position / duration : undefined}
            data-anchor="quicklook.wave"
            barAttrs={{ first: { "data-anchor": "quicklook.wave.bar" }, last: { "data-anchor": "quicklook.wave.bar.last" } }}
          />
          <AudioTransport
            name={asset.name}
            playing={mine?.playing ?? false}
            position={mine?.position ?? 0}
            {duration}
            time={formatClock}
            anchors={{ play: "quicklook.play", scrub: "quicklook.scrub", time: "quicklook.time" }}
            ontoggle={() => run("play")}
            onseek={(seconds) => onseek?.(seconds)}
            data-anchor="quicklook.transport"
          />
        </div>
      {:else if (asset.media_type === "model_3d" || material) && !unidentified}
        {#if orbitable && meshes && Viewer3D}
          <Viewer3D bind:this={viewer} assetId={asset.id} source={meshes} label={asset.name} onstatus={(status) => (reported = { id: asset.id, status })} />
        {/if}
        {#if mapRows.length}
          <div class="maps" role="list" aria-label="Texture maps of {asset.name}" data-anchor="quicklook.maps">
            {#each mapRows as row, i (i)}
              <span role="listitem"
                ><Text variant="caption" data-map-missing={row.missing ? "" : undefined} data-anchor={i === 0 ? "quicklook.map" : i === firstMissing ? "quicklook.map.missing" : undefined}>{row.line}</Text></span
              >
            {/each}
          </div>
        {/if}
        <span class="caption"><Text variant="caption" data-anchor="quicklook.caption">{caption}</Text></span>
      {/if}
    </Thumb>

    <div class="body" data-anchor="quicklook.body">
      <header>
        <div class="name">
          <TypeMark tone={typeTone(asset.media_type)} size="md" data-anchor="quicklook.type" />
          <PanelTitle text={asset.name} size="lg" unknown={unidentified} data-anchor="quicklook.name" />
          <span class="close">
            <IconButton icon="action-clear" label="Close Quick Look" onclick={() => onclose?.()} data-anchor="quicklook.close" />
          </span>
        </div>
        <StatusLine
          {status}
          suffix={peekLabel(asset.media_type, orbitable && view.state === "ready")}
          rule
          data-anchor="quicklook.status"
          suffixAttrs={{ "data-anchor": "quicklook.status.type" }}
          ruleAttrs={{ "data-anchor": "quicklook.rule" }}
        />
      </header>

      <StatList rows={statRows(asset)} anchors={{ row: "quicklook.stat", key: "quicklook.stat.key", value: "quicklook.stat.value" }} />

      {#if !unidentified && asset.tags.length > 0}
        <div class="chips" role="group" aria-label="Traits">
          {#each asset.tags as tag, i (tag.source + tag.value)}
            {@const chip = chipOf(tag, traits)}
            <TraitChip
              name={chip.name}
              source={chip.source}
              confidence={chip.confidence}
              color={chip.color}
              icon={chip.icon}
              size="md"
              data-anchor={i === 0 ? "quicklook.chip.lead" : i === 1 ? "quicklook.chip" : undefined}
            />
          {/each}
        </div>
      {/if}

      <div class="foot">
        {#if !unidentified}
          <div class="pair">
            <Button
              variant="outline-gold"
              size="block"
              icon={asset.staged ? "status-identified" : "action-stage"}
              iconSize="13"
              iconBox="11"
              aria-pressed={asset.staged}
              unavailable={whyNot("stage", ctx)}
              onclick={() => run("stage")}
              data-anchor="quicklook.stage"
            >
              {asset.staged ? "Staged" : "Stage"}
            </Button>
            <Button
              variant="primary"
              size="block"
              icon={imported?.tone === "active" ? "status-identified" : "import"}
              iconSize="13"
              iconBox="11"
              unavailable={whyNot("import", ctx)}
              title={imported?.tone === "active" ? "Already in this project — importing again asks first" : undefined}
              onclick={() => run("import")}
              data-anchor="quicklook.import"
            >
              {imported?.tone === "active" ? "Imported" : "Import"}
            </Button>
          </div>
        {/if}
        <div class="hints">
          <TextLink tone="dim" hover="text" size="10" title="Previous" onclick={() => onstep?.(-1)} data-anchor="quicklook.prev">← prev</TextLink>
          <Text variant="note" data-anchor="quicklook.hint">Esc closes · ← → step</Text>
          <TextLink tone="dim" hover="text" size="10" title="Next" onclick={() => onstep?.(1)} data-anchor="quicklook.next">next →</TextLink>
        </div>
      </div>
    </div>
  {/if}
</Dialog>

<style>
  /* Layout only: the two panes' insides. */
  .sound {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-22);
    width: 100%;
    height: 100%;
    padding: 0 var(--space-26);
  }

  .caption {
    position: absolute;
    pointer-events: none;
    left: var(--space-12);
    bottom: var(--space-10);
    display: flex;
  }

  /* A material's maps, one caption each, top left over the ball. */
  .maps {
    position: absolute;
    pointer-events: none;
    top: var(--space-10);
    left: var(--space-12);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-4);
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-12);
    min-width: 0;
    padding: var(--space-18);
  }

  .name {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .close {
    display: flex;
    flex: none;
    margin-left: auto;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }

  .foot {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    margin-top: auto;
  }

  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-8);
  }

  .hints {
    display: flex;
    justify-content: space-between;
  }
</style>
