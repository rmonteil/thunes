<script lang="ts">
  // Enveloppe ECharts minimale : rendu canvas, redimensionnement automatique,
  // import à la carte pour garder le paquet léger.
  import { onMount } from "svelte";
  import * as echarts from "echarts/core";
  import { BarChart, LineChart, PieChart } from "echarts/charts";
  import { GridComponent, TooltipComponent, LegendComponent } from "echarts/components";
  import { CanvasRenderer } from "echarts/renderers";
  import type { EChartsCoreOption } from "echarts/core";
  // @ts-expect-error : fichier de langue fourni sans types
  import langFR from "echarts/i18n/langFR-obj.js";

  echarts.use([BarChart, LineChart, PieChart, GridComponent, TooltipComponent, LegendComponent, CanvasRenderer]);
  echarts.registerLocale("FR", langFR);

  let { option, height = "300px" }: { option: EChartsCoreOption; height?: string } = $props();

  let el: HTMLDivElement;
  let chart: echarts.ECharts | undefined;

  onMount(() => {
    chart = echarts.init(el, null, { renderer: "canvas", locale: "FR" });
    chart.setOption(option);
    const ro = new ResizeObserver(() => chart?.resize());
    ro.observe(el);
    return () => {
      ro.disconnect();
      chart?.dispose();
    };
  });

  $effect(() => {
    chart?.setOption(option, { notMerge: true });
  });
</script>

<div bind:this={el} style:height style:width="100%"></div>
