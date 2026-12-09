<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import { answerActions } from "./context";
  import { PAGES, type pageLinkSchema } from "./library";
  let { props }: ComponentRenderProps<typeof pageLinkSchema> = $props();
  const actions = answerActions();
</script>

{#if props.page && PAGES[props.page]}
  <p class="gen-link">
    <button class="bridge" title="Ouvrir {PAGES[props.page]}" onclick={() => actions?.open(props.page)}>{props.label || PAGES[props.page]}</button>
  </p>
{/if}

<style>
  .gen-link { margin: 0; }
</style>
