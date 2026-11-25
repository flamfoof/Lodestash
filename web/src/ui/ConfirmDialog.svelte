<script lang="ts">
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";

  /**
   * Ask before acting, as the prototype draws the question (contract state `settings+models+ask`):
   * a 440 px panel — the title in the display face, the message, then the two answers at its
   * end. `destructive` draws the answer that acts as the **danger outline** — never a filled red,
   * which would out-shout the safe answer beside it — and makes the **safe** one (cancel) the one
   * that has focus when the dialog opens, so Enter does not destroy anything by reflex
   * (DESIGN-GUIDELINES §7: destructive confirms are modals). A question that destroys nothing
   * keeps the gold call to action, focused.
   * The parts carry the contract's `confirm.*` anchors.
   */
  let {
    open = $bindable(false),
    title,
    message,
    confirmLabel = "Confirm",
    cancelLabel = "Cancel",
    destructive = false,
    onconfirm,
    oncancel,
  }: {
    open?: boolean;
    title: string;
    message: string;
    confirmLabel?: string;
    cancelLabel?: string;
    destructive?: boolean;
    onconfirm: () => void;
    oncancel?: () => void;
  } = $props();

  function confirm() {
    open = false;
    onconfirm();
  }

  function cancel() {
    open = false;
    oncancel?.();
  }
</script>

<Dialog
  bind:open
  {title}
  description={message}
  size="confirm"
  closeButton={false}
  onclose={() => oncancel?.()}
  scrimAttrs={{ "data-anchor": "confirm.scrim" }}
  panelAttrs={{ "data-anchor": "confirm", "data-confirm": destructive ? "destructive" : "plain" }}
  titleAttrs={{ "data-anchor": "confirm.title" }}
  descAttrs={{ "data-anchor": "confirm.message" }}
>
  {#snippet footer()}
    <Button variant="secondary" size="dialog" data-autofocus={destructive ? "" : undefined} onclick={cancel} data-anchor="confirm.cancel">{cancelLabel}</Button>
    <Button variant={destructive ? "danger" : "primary"} size="dialog" data-autofocus={destructive ? undefined : ""} onclick={confirm} data-anchor="confirm.yes">
      {confirmLabel}
    </Button>
  {/snippet}
</Dialog>
