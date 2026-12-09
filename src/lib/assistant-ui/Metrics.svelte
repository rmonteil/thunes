<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import type { metricsSchema } from "./library";
  let { props, renderNode }: ComponentRenderProps<typeof metricsSchema> = $props();
</script>

<div class="metrics">{@render renderNode(props.items)}</div>

<style>
  .metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(130px, 100%), 1fr)); gap: 8px; }
</style>
