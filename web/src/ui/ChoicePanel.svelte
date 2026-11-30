<script lang="ts" module>
  /** One answer to the panel's question. */
  export type Choice = {
    label: string;
    /**
     * `warning` — the answer that changes something already there (amber, takes its share of the
     * row); `neutral` — the safe answer (muted, its share of the row); `dismiss` — the ✕ that asks
     * nothing (dim, its own width, red under the pointer).
     */
    tone: "warning" | "neutral" | "dismiss";
    /** The accessible name, where the label is a glyph (✕). */
    name?: string;
    title?: string;
    onclick: () => void;
    attrs?: Record<`data-${string}`, string | undefined>;
  };
</script>

<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A question a dock asks before it acts — the staging tray's conflict state (UI-SPEC §16.2:
   * *"N of these already exist in <project> — …"* → **Overwrite / Skip existing / ✕**). An amber
   * panel on the tray's surface: the sentence, then the answers on one row. The panel is a group
   * named by its sentence; each answer is a button.
   */
  let {
    message,
    choices,
    messageAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    message: string;
    choices: readonly Choice[];
    messageAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();

  const uid = $props.id();
</script>

<div class="panel" role="group" aria-labelledby="{uid}-q" {...rest}>
  <p class="message" id="{uid}-q" {...messageAttrs}>{message}</p>
  <div class="answers">
    {#each choices as choice (choice.label)}
      <button type="button" class="answer {choice.tone}" aria-label={choice.name} title={choice.title} onclick={choice.onclick} {...choice.attrs ?? {}}>{choice.label}</button>
    {/each}
  </div>
</div>

<style>
  .panel {
    padding: var(--space-8) var(--space-10);
    background: var(--ls-warning-a8);
    border: 1px solid var(--ls-warning-a40);
    border-radius: var(--r-6);
    font-size: var(--fs-11);
    color: var(--ls-text);
    animation: rise var(--dur-150) ease;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(var(--space-4));
    }
  }

  .message {
    margin: 0 0 var(--space-8);
  }

  .answers {
    display: flex;
    gap: var(--space-6);
  }

  .answer {
    padding: var(--space-4) 0;
    background: none;
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-5);
    font: inherit;
    font-weight: var(--fw-600);
    text-align: center;
    cursor: pointer;
  }

  .warning {
    flex: 1;
    color: var(--ls-warning);
    border-color: var(--ls-warning-a50);
  }

  .warning:hover {
    border-color: var(--ls-warning);
  }

  .neutral {
    flex: 1;
    color: var(--ls-text-muted);
  }

  .neutral:hover {
    color: var(--ls-text);
    border-color: var(--ls-text-dim);
  }

  .dismiss {
    padding: var(--space-4) var(--space-10);
    color: var(--ls-text-dim);
    font-weight: var(--fw-400);
  }

  .dismiss:hover {
    color: var(--ls-danger);
  }
</style>
