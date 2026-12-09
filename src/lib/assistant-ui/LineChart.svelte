<script lang="ts">
  import type { ComponentRenderProps } from "@openuidev/svelte-lang";
  import Chart from "../Chart.svelte";
  import type { lineChartSchema } from "./library";
  import { axisChart, seriesOf } from "./chart";
  let { props }: ComponentRenderProps<typeof lineChartSchema> = $props();
  const series = $derived(seriesOf(props.series ?? []));
</script>

{#if series.length}
  <figure class="gen-chart">
    <figcaption>{props.title}</figcaption>
    <Chart option={axisChart("line", props.labels ?? [], series, props.unit ?? "eur")} height="220px" />
  </figure>
{/if}

<style>
  .gen-chart { margin: 0; background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 8px 10px; }
  figcaption { font-size: 13px; font-weight: 600; margin-bottom: 4px; }
</style>
