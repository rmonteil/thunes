// Taille du texte (Réglages › Préférences) : agrandit toute la fenêtre, graphiques
// compris, et se retrouve au prochain lancement. Ctrl + et Ctrl − restent
// disponibles pour un ajustement ponctuel.

export type TextSize = "normale" | "grande" | "tres_grande";
export const TEXT_SIZES: { value: TextSize; label: string; zoom: number }[] = [
  { value: "normale", label: "Normale", zoom: 1 },
  { value: "grande", label: "Grande", zoom: 1.15 },
  { value: "tres_grande", label: "Très grande", zoom: 1.3 },
];
const KEY = "thunes.textsize";

export const textSize = $state<{ value: TextSize }>({ value: "normale" });

function read(): TextSize {
  try {
    const v = localStorage.getItem(KEY);
    return TEXT_SIZES.some((t) => t.value === v) ? (v as TextSize) : "normale";
  } catch {
    return "normale";
  }
}

async function apply(v: TextSize) {
  const zoom = TEXT_SIZES.find((t) => t.value === v)?.zoom ?? 1;
  try {
    const { getCurrentWebview } = await import("@tauri-apps/api/webview");
    await getCurrentWebview().setZoom(zoom);
  } catch {
    // Hors de l'application (tests, navigateur) : zoom CSS.
    if (typeof document !== "undefined") (document.documentElement.style as CSSStyleDeclaration & { zoom: string }).zoom = String(zoom);
  }
}

/** À appeler au démarrage. */
export function initTextSize() {
  textSize.value = read();
  if (textSize.value !== "normale") void apply(textSize.value);
}

export function setTextSize(v: TextSize) {
  textSize.value = v;
  try {
    localStorage.setItem(KEY, v);
  } catch {
    /* stockage indisponible */
  }
  void apply(v);
}
