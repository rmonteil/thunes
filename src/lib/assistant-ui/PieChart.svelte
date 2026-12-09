<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import Chart from "../Chart.svelte";
  import type { pieSchema } from "./library";
  import { pieChart } from "./chart";
  let { props }: ComponentRenderProps<typeof pieSchema> = $props();
</script>

{#if props.values?.length}
  <figure class="gen-chart">
    <figcaption>{props.title}</figcaption>
    <Chart option={pieChart(props.labels ?? [], props.values.map(Number), props.unit ?? "eur")} height="240px" />
  </figure>
{/if}

<style>
  .gen-chart { margin: 0; background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 10px; }
  figcaption { font-size: 13px; font-weight: 600; margin-bottom: 4px; }
</style>
