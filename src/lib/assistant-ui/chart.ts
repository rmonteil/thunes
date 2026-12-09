// ECharts options for the generated charts, in the app's colours.
import type { EChartsCoreOption } from "echarts/core";
import { cssVar } from "../theme.svelte";
import { axisLabel, formatValue, type Unit } from "./format";

export interface SeriesData {
  name: string;
  values: number[];
}

/** A series element as the renderer passes it (element node with props), or plain data. */
export function seriesOf(raw: unknown[]): SeriesData[] {
  return raw
    .map((s) => {
      const o = s as { props?: Partial<SeriesData> } & Partial<SeriesData>;
      const p = o?.props ?? o;
      return { name: String(p?.name ?? ""), values: Array.isArray(p?.values) ? p.values.map(Number) : [] };
    })
    .filter((s) => s.values.length);
}

const color = (i: number) => cssVar(`var(--series-${(i % 8) + 1})`);

export function axisChart(kind: "bar" | "line", labels: string[], series: SeriesData[], unit: Unit): EChartsCoreOption {
  const muted = cssVar("var(--text-muted)");
  return {
    color: series.map((_, i) => color(i)),
    grid: { left: 8, right: 8, top: series.length > 1 ? 30 : 12, bottom: 4, containLabel: true },
    legend: series.length > 1 ? { top: 0, textStyle: { color: muted } } : undefined,
    tooltip: { trigger: "axis", valueFormatter: (v: unknown) => formatValue(v, unit) },
    xAxis: { type: "category", data: labels, axisLabel: { color: muted } },
    yAxis: { type: "value", axisLabel: { color: muted, formatter: (v: number) => axisLabel(v, unit) } },
    series: series.map((s) => ({ name: s.name, type: kind, data: s.values, smooth: kind === "line", showSymbol: labels.length < 24 })),
  };
}

export function pieChart(labels: string[], values: number[], unit: Unit): EChartsCoreOption {
  return {
    color: labels.map((_, i) => color(i)),
    tooltip: { trigger: "item", valueFormatter: (v: unknown) => formatValue(v, unit) },
    legend: { bottom: 0, textStyle: { color: cssVar("var(--text-muted)") } },
    series: [
      {
        type: "pie",
        radius: ["45%", "72%"],
        top: 0,
        bottom: 28,
        label: { show: false },
        data: labels.map((name, i) => ({ name, value: values[i] ?? 0 })),
      },
    ],
  };
}
