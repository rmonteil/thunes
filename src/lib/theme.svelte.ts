// Couleurs des graphiques. ECharts dessine sur un canvas et ne lit pas le CSS :
// on résout les variables nous-mêmes. `cssVar` lit `themeVersion`, donc tout
// `$derived` qui l'appelle (les options des graphiques) se recalcule quand le
// thème change, sans recréer les écrans (ce qui fermait les panneaux ouverts).

const state = $state({ version: 0 });

/** À appeler après un changement de thème (choix de l'utilisateur ou du système). */
export function themeChanged() {
  state.version++;
}

/** Résout « var(--x) » en couleur réelle. */
export function cssVar(value: string): string {
  void state.version;
  const m = /^var\((--[\w-]+)\)$/.exec(value.trim());
  if (!m || typeof document === "undefined") return value;
  return getComputedStyle(document.documentElement).getPropertyValue(m[1]).trim() || value;
}
