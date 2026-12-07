// ECharts chargé à la demande : la bibliothèque (plus de la moitié du code de
// l'interface) n'est lue qu'au premier graphique affiché, pas au démarrage
// (voir l'audit de performances). Un seul chargement, partagé par tous les graphiques.
import type * as Core from "echarts/core";

let loading: Promise<typeof Core> | null = null;

export function loadEcharts(): Promise<typeof Core> {
  loading ??= (async () => {
    const [echarts, charts, components, renderers, lang] = await Promise.all([
      import("echarts/core"),
      import("echarts/charts"),
      import("echarts/components"),
      import("echarts/renderers"),
      // @ts-expect-error : fichier de langue fourni sans types
      import("echarts/i18n/langFR-obj.js"),
    ]);
    echarts.use([
      charts.BarChart, charts.LineChart, charts.PieChart,
      components.AriaComponent, components.GridComponent, components.TooltipComponent,
      components.LegendComponent, components.MarkLineComponent, renderers.CanvasRenderer,
    ]);
    echarts.registerLocale("FR", lang.default);
    return echarts;
  })();
  return loading;
}
