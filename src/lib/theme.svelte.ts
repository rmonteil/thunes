// Chart colors. ECharts draws on a canvas and does not read CSS:
// we resolve the variables ourselves. `cssVar` reads `themeVersion`, so any
// `$derived` that calls it (the chart options) is recomputed when the
// theme changes, without recreating the screens (which used to close open panels).

const state = $state({ version: 0 });

/** Call after a theme change (user's or system's choice). */
export function themeChanged() {
  state.version++;
}

/** Resolves "var(--x)" to an actual color. */
export function cssVar(value: string): string {
  void state.version;
  const m = /^var\((--[\w-]+)\)$/.exec(value.trim());
  if (!m || typeof document === "undefined") return value;
  return getComputedStyle(document.documentElement).getPropertyValue(m[1]).trim() || value;
}
