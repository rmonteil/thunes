<script lang="ts">
  // Enveloppe ECharts minimale : rendu canvas, redimensionnement automatique,
  // import à la carte pour garder le paquet léger.
  import { onMount } from "svelte";
  import * as echarts from "echarts/core";
  import { BarChart, LineChart, PieChart } from "echarts/charts";
  import { AriaComponent, GridComponent, TooltipComponent, LegendComponent, MarkLineComponent } from "echarts/components";
  import { CanvasRenderer } from "echarts/renderers";
  import type { EChartsCoreOption } from "echarts/core";
  // @ts-expect-error : fichier de langue fourni sans types
  import langFR from "echarts/i18n/langFR-obj.js";

  echarts.use([BarChart, LineChart, PieChart, AriaComponent, GridComponent, TooltipComponent, LegendComponent, MarkLineComponent, CanvasRenderer]);
  echarts.registerLocale("FR", langFR);

  let {
    option,
    height = "300px",
    onClick,
  }: { option: EChartsCoreOption; height?: string; onClick?: (p: { dataIndex: number; seriesIndex: number; name: string }) => void } = $props();

  // Description textuelle générée pour les lecteurs d'écran.
  const withAria = (o: EChartsCoreOption): EChartsCoreOption => ({ aria: { enabled: true }, ...o });

  let el: HTMLDivElement;
  let chart: echarts.ECharts | undefined;

  onMount(() => {
    chart = echarts.init(el, null, { renderer: "canvas", locale: "FR" });
    chart.setOption(withAria(option));
    if (onClick) {
      chart.on("click", (p) => onClick(p as unknown as { dataIndex: number; seriesIndex: number; name: string }));
      el.style.cursor = "pointer";
    }
    const ro = new ResizeObserver(() => chart?.resize());
    ro.observe(el);
    return () => {
      ro.disconnect();
      chart?.dispose();
    };
  });

  $effect(() => {
    chart?.setOption(withAria(option), { notMerge: true });
  });
</script>

<div bind:this={el} style:height style:width="100%"></div>
