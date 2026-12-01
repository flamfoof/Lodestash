<script lang="ts">
  import type { ApprovalPreview } from "../../api/generated";
  import { Button, Dialog, DiffWell, TagKey, Text, TextLink } from "../../ui";
  import { focusGuard } from "../settings/focusGuard";
  import { approvalNote, approvalTitle, assetMeta, chipText, chipTitle, moreLine, othersLine, staleLine, vocabularyMeta } from "./approval";

  /**
   * The agent approval prompt (UI-SPEC §11.6b; KANBAN R9; contract state `approval`): a modal over
   * the dimmed window, its hairline the warning colour — something outside the app is asking.
   * The title says what kind of write it is, the producer it is credited to beside it; then the
   * job's one-line summary and what approving can and cannot touch. Then what it would do, as the
   * engine worked it out from the parked request against what is stored now
   * (`approval_preview`): per asset, the agent's tags it adds (`+`), removes (`−`, struck) and
   * keeps, the caption it writes over the one stored, and how many tags of other sources it
   * leaves; a proposal's words; an export's or import's destination and assets.
   *
   * **Deny** and **Approve** answer it; **Later** closes it with the request still waiting (it
   * stays in the jobs dock and Settings → AGENT REQUESTS). A click on the scrim is not an answer:
   * only Escape and Later close it unanswered. Focus starts on Later, so a key pressed as the
   * prompt appears decides nothing.
   *
   * **Approve cannot be clicked into** (owner decision 2026-11-23, `focusGuard`): it ignores
   * activation for a second after the window gains focus or becomes visible — and after the
   * prompt opens, because a prompt that opens by itself as a request arrives lands under a pointer
   * aimed at something else. Approve waits for the preview: the person approves what they have
   * seen. Approving never marks an asset as checked by the person.
   *
   * It holds nothing but the guard: the preview, the busy flag and the answers are the caller's.
   */
  let {
    open = $bindable(false),
    preview,
    error = null,
    busy = false,
    onapprove,
    ondeny,
    onlater,
  }: {
    open?: boolean;
    /** What the request would do; null while it is read. */
    preview: ApprovalPreview | null;
    /** Why the preview could not be read. */
    error?: string | null;
    /** An answer is on its way. */
    busy?: boolean;
    onapprove?: () => void;
    ondeny?: () => void;
    /** Closed unanswered: the request stays waiting. */
    onlater?: () => void;
  } = $props();

  const guard = focusGuard();
  $effect(() => () => guard.dispose());
  // Opening is a moment the pointer was aimed elsewhere, as the window appearing is.
  $effect(() => {
    if (open) guard.arm();
  });

  function approve() {
    if (!preview || busy || !guard.ready()) return;
    onapprove?.();
  }

  const kind = $derived(preview?.kind ?? "");
  const stale = $derived(preview ? staleLine(preview) : null);
  const more = $derived(preview ? moreLine(preview) : null);
  /** The contract measures the first asset's parts, and the first chip of each change. */
  const firstOf = $derived.by(() => {
    const at: Record<string, string> = {};
    for (const [a, asset] of (preview?.assets ?? []).entries()) for (const tag of asset.tags) at[tag.change] ??= `${a}:${tag.namespace}:${tag.value}`;
    return at;
  });
  const chipAnchor = (a: number, change: string, ns: string, value: string) => (firstOf[change] === `${a}:${ns}:${value}` ? `approval.chip.${change}` : undefined);
</script>

<Dialog
  bind:open
  title={approvalTitle(kind)}
  who={preview?.producer ?? undefined}
  size="ask"
  tone="warning"
  scrimCloses={false}
  closeButton={false}
  onclose={() => onlater?.()}
  scrimAttrs={{ "data-anchor": "approval.scrim" }}
  panelAttrs={{ "data-approval": preview?.job_id ?? "", "data-anchor": "approval" }}
  titleAttrs={{ "data-anchor": "approval.title" }}
>
  <div class="intro">
    <Text variant="label" data-anchor="approval.summary">{preview?.label ?? "Reading what it would change…"}</Text>
    {#if preview}<Text variant="state" data-anchor="approval.note">{approvalNote(kind)}</Text>{/if}
    {#if error}<Text variant="warning" data-approval-error>{error}</Text>{/if}
    {#if stale}<Text variant="warning" data-approval-stale>{stale}</Text>{/if}
  </div>

  {#if preview}
    <ul class="assets" aria-label="What it would change">
      {#if preview.files}
        <li data-approval-files>
          <DiffWell title={preview.files.action === "export" ? "Copy to" : "Import into"} meta={preview.files.destination} foot={preview.files.with_dependencies ? "with each asset's materials and textures" : null} />
        </li>
      {/if}
      {#each preview.vocabulary as change, i (i)}
        <li data-approval-word>
          <DiffWell title={change.term} meta={vocabularyMeta(change)} foot={change.note ?? null} />
        </li>
      {/each}
      {#each preview.assets as asset, a (asset.asset_id)}
        {@const first = a === 0}
        <li data-approval-asset={asset.asset_id}>
          <DiffWell
            title={asset.name ?? `asset ${asset.asset_id}`}
            meta={assetMeta(asset)}
            metaTone={asset.name === null || asset.name === undefined ? "warning" : "dim"}
            caption={asset.description ?? null}
            foot={othersLine(asset.other_tags)}
            notes={asset.tags.filter((t) => t.reason).map((t) => `${chipText(t)} — ${t.reason}`)}
            attrs={first ? { well: "approval.asset", title: "approval.asset.name", meta: "approval.asset.meta", caption: "approval.caption", foot: "approval.others" } : {}}
          >
            {#if asset.tags.length > 0}
              {#each asset.tags as tag (`${tag.change}:${tag.source}:${tag.namespace}:${tag.value}`)}
                <TagKey tone={tag.change === "add" ? "add" : tag.change === "remove" ? "remove" : "keep"} label={chipText(tag)} title={chipTitle(tag)} data-change={tag.change} data-anchor={chipAnchor(a, tag.change, tag.namespace, tag.value)} />
              {/each}
            {/if}
          </DiffWell>
        </li>
      {/each}
      {#if more}<li><Text variant="note">{more}</Text></li>{/if}
    </ul>
  {/if}

  {#snippet footer()}
    <span class="later"><TextLink tone="dim" hover="text" size="11" onclick={() => ((open = false), onlater?.())} data-approval-later data-anchor="approval.later">Later</TextLink></span>
    <Button variant="secondary" size="dialog" disabled={busy} onclick={() => ondeny?.()} data-approval-deny data-anchor="approval.deny">Deny</Button>
    <Button variant="outline-success" size="dialog" disabled={busy || !preview} title={preview ? undefined : "Approve waits until you can see what it would write"} onclick={approve} data-approval-approve data-anchor="approval.approve">Approve</Button>
  {/snippet}
</Dialog>

<style>
  /* Layout only. */
  .intro {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin-bottom: var(--space-14);
  }

  .assets {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    max-height: 44vh;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .later {
    display: flex;
    align-items: center;
    margin-right: auto;
  }
</style>
