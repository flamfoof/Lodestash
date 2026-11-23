<script lang="ts">
  import { clampPerPage, PER_PAGE, PER_PAGE_CHOICES } from "../../state/prefs";
  import { Button, Input, Select, Text, Toolbar } from "../../ui";

  /**
   * The pager (UI-SPEC §2 "Pagination"): `‹ Prev · Page x / y · Next ›` and the assets-per-page
   * choice (50 / 75 / 100 / Custom…), in a strip under the result.
   *
   * It holds nothing but whether the custom field is open: the page, the page count and the page
   * size are handed in, and a step or a new size is reported. Prev and Next are disabled at the
   * ends rather than hidden, so the strip does not change shape as the person pages.
   */
  let {
    page,
    pages,
    more = false,
    perPage,
    busy = false,
    onstep,
    onperpage,
  }: {
    /** The page shown, from 1. */
    page: number;
    pages: number;
    /** `pages` is a lower bound (the engine stopped counting the result): drawn `y+`. */
    more?: boolean;
    perPage: number;
    /** The page asked for is still on its way: both steps wait for it. */
    busy?: boolean;
    onstep?: (dir: 1 | -1) => void;
    onperpage?: (perPage: number) => void;
  } = $props();

  type Choice = `${number}` | "custom";
  let custom = $state(false);

  const listed = $derived((PER_PAGE_CHOICES as readonly number[]).includes(perPage));
  const options = $derived<{ value: Choice; label: string }[]>([
    ...PER_PAGE_CHOICES.map((n) => ({ value: `${n}` as Choice, label: `${n} per page` })),
    // A custom size in effect is a choice like the others, so the select can show it.
    ...(listed ? [] : [{ value: `${perPage}` as Choice, label: `${perPage} per page` }]),
    { value: "custom", label: "Custom…" },
  ]);

  function choose(value: Choice) {
    custom = value === "custom";
    if (value !== "custom") onperpage?.(clampPerPage(value));
  }

  function commit(typed: string) {
    custom = false;
    if (typed.trim() === "") return;
    const n = clampPerPage(typed);
    if (n !== perPage) onperpage?.(n);
  }
</script>

<Toolbar label="Pages" edge="top" data-pager>
  <Button size="sm" disabled={busy || page <= 1} title="Previous page" onclick={() => onstep?.(-1)} data-pager-prev>‹ Prev</Button>
  <Text variant="count" aria-live="polite" data-pager-page>Page {page} / {pages}{more ? "+" : ""}</Text>
  <Button size="sm" disabled={busy || page >= pages} title="Next page" onclick={() => onstep?.(1)} data-pager-next>Next ›</Button>
  <span class="grow"></span>
  {#if custom}
    <Input
      label="Assets per page ({PER_PAGE.min}–{PER_PAGE.max})"
      hideLabel
      size="dense"
      mono
      inputmode="numeric"
      placeholder={String(perPage)}
      autofocus
      onchange={(event) => commit(event.currentTarget.value)}
      onblur={(event) => commit(event.currentTarget.value)}
      onkeydown={(event) => event.key === "Escape" && (custom = false)}
      data-pager-custom
    />
  {/if}
  <Select label="Assets per page" value={custom ? "custom" : (`${perPage}` as Choice)} {options} onchange={choose} data-pager-size />
</Toolbar>

<style>
  /* Placement only. */
  .grow {
    flex: 1;
  }
</style>
