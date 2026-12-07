<script lang="ts">
  // Écran chargé à la demande (voir lazy.ts) ; les autres propriétés lui sont passées.
  import type { Component } from "svelte";
  import { loadScreen, loadedScreen, type LazyScreen } from "./lazy";

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let { screen, ...rest }: { screen: LazyScreen; [key: string]: any } = $props();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let C = $state.raw<Component<any> | null>(null);
  let failed = $state("");

  $effect(() => {
    const name = screen;
    let alive = true;
    if (loadedScreen(name)) C = loadedScreen(name);
    else
      loadScreen(name)
        .then((c) => alive && (C = c))
        .catch((e) => alive && (failed = String(e)));
    return () => {
      alive = false;
    };
  });
</script>

{#if C}
  <C {...rest} />
{:else if failed}
  <p class="error">Cet écran n'a pas pu se charger : {failed}</p>
{/if}
