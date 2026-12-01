<script lang="ts">
  import type { AppInfo, AppPlace } from "../../api/generated";
  import { Button, SectionCard, SettingRow, Spinner, Text } from "../../ui";
  import { aboutFolders, versionLine } from "./about";

  /**
   * ABOUT (UI-SPEC §11.8; release review M9, S10; drawn 2026-12-01, contract state
   * `settings+about`): which build this is, where the person's data is — the catalog, config,
   * models and logs folders, each with **Open folder** — the licence with **View third-party
   * notices**, and help: **User guide ↗** and **Release notes ↗**, pages on the project's GitHub.
   * Every value is `app_info`'s; every action is the app's own (`open_app_place` names a place,
   * never a path; a link goes through `open_external`). Nothing is checked online (ADR-0039).
   *
   * A place this profile does not have, or that is not on disk yet, keeps its button, inert with
   * the reason as its tooltip (`Button`'s `unavailable`); so does the notices button on a build
   * that has none beside it (a `cargo` build — the installer puts them there).
   */
  let {
    info = null,
    failure = null,
    busy = [],
    onopen,
    onlink,
  }: {
    info?: AppInfo | null;
    /** Why `app_info` could not be read. */
    failure?: string | null;
    /** What is under way: `place:<place>`, `link`. */
    busy?: readonly string[];
    onopen?: (place: AppPlace) => void;
    onlink?: (url: string) => void;
  } = $props();

  const folders = $derived(info ? aboutFolders(info) : []);
</script>

<SectionCard
  heading="ABOUT"
  description="Everything Lodestash keeps is on this machine, in the folders below. It never checks for updates by itself — the release notes say what is new."
  data-settings="about"
  data-anchor="about"
  headingAttrs={{ "data-anchor": "about.heading" }}
  descriptionAttrs={{ "data-anchor": "about.intro" }}
>
  {#if failure}
    <Text variant="warning">{failure}</Text>
  {:else if !info}
    <Spinner label="Reading what this Lodestash is" size="16" />
  {:else}
    <div class="rows" data-about>
      <SettingRow single title="Lodestash {info.version}" line={versionLine(info)} attrs={{ row: "about.version", title: "about.version.title", line: "about.version.line" }} />
      {#each folders as folder, i (folder.place)}
        {@const first = i === 0}
        <SettingRow single title={folder.title} line={folder.line} mono={folder.mono} lineTone={folder.mono ? "dim" : "muted"} attrs={first ? { row: "about.folder", title: "about.folder.title", line: "about.folder.path" } : {}}>
          {#snippet control()}
            <Button size="line" unavailable={folder.unavailable} disabled={busy.includes(`place:${folder.place}`)} aria-label="Open the {folder.title.split(' ')[0].toLowerCase()} folder" onclick={() => onopen?.(folder.place)} data-anchor={first ? "about.open" : undefined}>Open folder</Button>
          {/snippet}
        </SettingRow>
      {/each}
      <SettingRow single title="{info.license} licence" line="Lodestash is open source. What it is built with keeps its own licences, listed in the notices.">
        {#snippet control()}
          <Button size="line" unavailable={info.notices ? undefined : "No notices beside this build — they come with an installed release"} disabled={busy.includes("place:notices")} onclick={() => onopen?.("notices")} data-anchor="about.notices">View third-party notices</Button>
        {/snippet}
      </SettingRow>
      <SettingRow single title="Help" line="The user guide and each release's notes, on GitHub.">
        {#snippet control()}
          <Button size="line" title={info.user_guide_url} onclick={() => onlink?.(info.user_guide_url)} data-anchor="about.guide">User guide ↗</Button>
          <Button size="line" title={info.release_notes_url} onclick={() => onlink?.(info.release_notes_url)} data-anchor="about.notes">Release notes ↗</Button>
        {/snippet}
      </SettingRow>
    </div>
  {/if}
</SectionCard>

<style>
  /* Layout only. */
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
  }
</style>
