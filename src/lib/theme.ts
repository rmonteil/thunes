/** Résout « var(--x) » en couleur réelle (ECharts dessine sur un canvas et ne lit pas le CSS). */
export function cssVar(value: string): string {
  const m = /^var\((--[\w-]+)\)$/.exec(value.trim());
  if (!m || typeof document === "undefined") return value;
  return getComputedStyle(document.documentElement).getPropertyValue(m[1]).trim() || value;
}
