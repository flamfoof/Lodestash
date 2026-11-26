<script lang="ts">
  import { Banner } from "../../ui";

  /**
   * What the engine says about its config (ENGINE-API §2 `get_status`; ADR-0024), as standing
   * lines across the top of the main pane:
   *
   * - `config_recovered` — the config could not be read at start, was set aside under that name,
   *   and the app is running on defaults. Something that happened: the person reads it and
   *   **dismisses** it (`dismiss_config_recovered`).
   * - `config_unreadable` — the config cannot be loaded now, so nothing in Settings is being
   *   saved. A state, not an event: it has no dismiss and goes when the file loads.
   *
   * Nothing is drawn when the engine reports neither.
   */
  let {
    recovered = null,
    unreadable = null,
    ondismiss,
  }: {
    /** Where the unreadable config was set aside. */
    recovered?: string | null;
    /** Why the config cannot be loaded. */
    unreadable?: string | null;
    ondismiss?: () => void;
  } = $props();
</script>

{#if unreadable}
  <Banner tone="danger" mark="!" data-config-notice="unreadable" data-anchor="config.unreadable" msgAttrs={{ "data-anchor": "config.unreadable.line" }}>
    Your settings cannot be read, so changes to them are not being saved: {unreadable}
  </Banner>
{/if}
{#if recovered}
  <Banner tone="warning" mark="!" ondismiss={() => ondismiss?.()} data-config-notice="recovered" data-anchor="config" markAttrs={{ "data-anchor": "config.mark" }} msgAttrs={{ "data-anchor": "config.line" }} dismissAttrs={{ "data-anchor": "config.dismiss" }}>
    Your settings file could not be read and was set aside as <b>{recovered}</b>. Lodestash is running on its defaults.
  </Banner>
{/if}
