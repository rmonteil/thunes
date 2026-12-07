<script lang="ts">
  // Enveloppe ECharts minimale : rendu canvas, redimensionnement automatique,
  // import à la carte et chargé au premier graphique (voir echarts.ts).
  import { onMount } from "svelte";
  import type { ECharts, EChartsCoreOption } from "echarts/core";
  import { loadEcharts } from "./echarts";
  import { discreet, discreetChartOption } from "./discreet.svelte";

  let {
    option,
    height = "300px",
    onClick,
  }: { option: EChartsCoreOption; height?: string; onClick?: (p: { dataIndex: number; seriesIndex: number; name: string }) => void } = $props();

  // Description textuelle générée pour les lecteurs d'écran.
  const withAria = (o: EChartsCoreOption): EChartsCoreOption => ({ aria: { enabled: true }, ...o });

  const prepared = (o: EChartsCoreOption) => (discreet.on ? (discreetChartOption(withAria(o)) as EChartsCoreOption) : withAria(o));

  let el: HTMLDivElement;
  // $state : l'effet ci-dessous repart quand le graphique est prêt.
  let chart = $state.raw<ECharts | undefined>();

  onMount(() => {
    let gone = false;
    let ro: ResizeObserver | undefined;
    loadEcharts().then((echarts) => {
      if (gone) return;
      const c = echarts.init(el, null, { renderer: "canvas", locale: "FR" });
      if (onClick) {
        c.on("click", (p) => onClick(p as unknown as { dataIndex: number; seriesIndex: number; name: string }));
        el.style.cursor = "pointer";
      }
      ro = new ResizeObserver(() => c.resize());
      ro.observe(el);
      chart = c;
    });
    return () => {
      gone = true;
      ro?.disconnect();
      chart?.dispose();
    };
  });

  $effect(() => {
    chart?.setOption(prepared(option), { notMerge: true });
  });
</script>

<div bind:this={el} style:height style:width="100%"></div>
