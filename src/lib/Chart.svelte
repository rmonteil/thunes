<script lang="ts">
  // Minimal ECharts wrapper: canvas rendering, automatic resizing,
  // à-la-carte import loaded on the first chart (see echarts.ts).
  import { onMount } from "svelte";
  import type { ECharts, EChartsCoreOption } from "echarts/core";
  import { loadEcharts } from "./echarts";
  import { discreet, discreetChartOption } from "./discreet.svelte";
  import { viewport } from "./viewport.svelte";

  let {
    option,
    height = "300px",
    onClick,
    onAxisClick,
  }: {
    option: EChartsCoreOption;
    height?: string;
    onClick?: (p: { dataIndex: number; seriesIndex: number; name: string; dataType?: string; data?: any }) => void;
    /** Click anywhere in the plot area: index of the nearest category on the x axis. */
    onAxisClick?: (index: number) => void;
  } = $props();

  // Generated text description for screen readers.
  // Tooltips stay inside the chart: in a narrow side sheet or on a phone they
  // would otherwise spill out of the window and be cut.
  const withAria = (o: EChartsCoreOption): EChartsCoreOption => {
    const t = (o as { tooltip?: unknown }).tooltip;
    const tooltip = t && typeof t === "object" && !Array.isArray(t) ? { confine: true, ...t } : t;
    // Phone: a horizontal legend stays on one line (arrows to scroll it)
    // instead of wrapping onto the plot below it.
    const l = (o as { legend?: Record<string, unknown> }).legend;
    const legend = viewport.phone && l && typeof l === "object" && !Array.isArray(l) && l.orient !== "vertical" && l.type === undefined
      ? { ...l, type: "scroll" } : l;
    return { aria: { enabled: true }, ...o, ...(tooltip !== undefined ? { tooltip } : {}), ...(legend !== undefined ? { legend } : {}) };
  };

  const prepared = (o: EChartsCoreOption) => (discreet.on ? (discreetChartOption(withAria(o)) as EChartsCoreOption) : withAria(o));

  let el: HTMLDivElement;
  // $state: the effect below re-runs once the chart is ready.
  let chart = $state.raw<ECharts | undefined>();

  onMount(() => {
    let gone = false;
    let ro: ResizeObserver | undefined;
    loadEcharts().then((echarts) => {
      if (gone) return;
      const c = echarts.init(el, null, { renderer: "canvas", locale: "FR" });
      if (onClick) {
        c.on("click", (p) => onClick(p as unknown as { dataIndex: number; seriesIndex: number; name: string; dataType?: string; data?: any }));
        el.style.cursor = "pointer";
      }
      if (onAxisClick) {
        c.getZr().on("click", (e: { offsetX: number; offsetY: number }) => {
          const at = [e.offsetX, e.offsetY];
          if (!c.containPixel("grid", at)) return;
          const [i] = c.convertFromPixel({ gridIndex: 0 }, at) as number[];
          if (Number.isFinite(i)) onAxisClick(Math.max(0, Math.round(i)));
        });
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

<!-- overflow hidden: the hidden ECharts tooltip, left at its last position, must not widen the page. -->
<div bind:this={el} style:height style:width="100%" style:overflow="hidden"></div>
