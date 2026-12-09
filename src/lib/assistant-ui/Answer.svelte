<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import type { answerSchema } from "./library";
  let { props, renderNode }: ComponentRenderProps<typeof answerSchema> = $props();
</script>

<div class="gen">{@render renderNode(props.children)}</div>

<style>
  .gen { display: flex; flex-direction: column; gap: 10px; margin-top: 8px; }
</style>
