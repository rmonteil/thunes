// ECharts loaded on demand: the library (more than half of the UI code)
// is only loaded when the first chart is displayed, not at startup
// (see the performance audit). A single load, shared by all charts.
import type * as Core from "echarts/core";

let loading: Promise<typeof Core> | null = null;

export function loadEcharts(): Promise<typeof Core> {
  loading ??= (async () => {
    const [echarts, charts, components, renderers, lang] = await Promise.all([
      import("echarts/core"),
      import("echarts/charts"),
      import("echarts/components"),
      import("echarts/renderers"),
      // @ts-expect-error: language file shipped without types
      import("echarts/i18n/langFR-obj.js"),
    ]);
    echarts.use([
      charts.BarChart, charts.LineChart, charts.PieChart, charts.SankeyChart,
      components.AriaComponent, components.GridComponent, components.TooltipComponent,
      components.LegendComponent, components.LegendScrollComponent, components.MarkLineComponent, renderers.CanvasRenderer,
    ]);
    echarts.registerLocale("FR", lang.default);
    return echarts;
  })();
  return loading;
}
