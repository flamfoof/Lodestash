<script lang="ts">
  import { frameResources } from "../data/frame";
  import { useResource } from "../data/query.svelte";
  import type { Services } from "./services.svelte";

  /**
   * The window's follower of the jobs a screen asked to hear the end of (`state/jobFollows`): while
   * anything is followed it reads `list_jobs` (re-read as the feed's `jobs_gen` moves) and hands
   * each answer to the follows. Mounted with the frame, so a follow outlives the screen that made it.
   */
  let { services }: { services: Services } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, follows } = services;
  const jobs = useResource(cache, () => (follows.following ? frameResources(client).jobs() : null));

  $effect(() => {
    if (jobs.data) follows.observe(jobs.data);
  });
</script>
