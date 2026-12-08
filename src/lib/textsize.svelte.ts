// Text size (Réglages › Préférences, i.e. Settings › Preferences): enlarges the whole
// window, charts included, and persists to the next launch. Ctrl + and Ctrl − remain
// available for a one-off adjustment.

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
    // Outside the app (tests, browser): CSS zoom.
    if (typeof document !== "undefined") (document.documentElement.style as CSSStyleDeclaration & { zoom: string }).zoom = String(zoom);
  }
}

/** Call at startup. */
export function initTextSize() {
  textSize.value = read();
  if (textSize.value !== "normale") void apply(textSize.value);
}

export function setTextSize(v: TextSize) {
  textSize.value = v;
  try {
    localStorage.setItem(KEY, v);
  } catch {
    /* storage unavailable */
  }
  void apply(v);
}
