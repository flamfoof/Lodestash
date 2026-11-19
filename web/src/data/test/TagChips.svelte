<script lang="ts">
  // A stand-in for the inspector's tag chips (review U3): it reads asset `id` from the cache and
  // reports every tag list it renders.
  import { useResource, type QueryCache, type ResourceSpec } from "../query.svelte";

  interface Props {
    cache: QueryCache;
    spec: (id: number) => ResourceSpec<{ tags: string[] }>;
    id: number;
    rendered: (tags: string[]) => void;
  }
  let { cache, spec, id, rendered }: Props = $props();

  // The cache is the app's one instance; it never changes under a mounted component.
  // svelte-ignore state_referenced_locally
  const asset = useResource(cache, () => spec(id));
  const tags = $derived(asset.data?.tags ?? []);
  $effect(() => rendered([...tags]));
</script>

<ul>
  {#each tags as tag (tag)}
    <li class="chip">{tag}</li>
  {/each}
</ul>
