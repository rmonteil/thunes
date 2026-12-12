// Screens loaded on demand: their code is only read on the first visit,
// not at startup (see the performance audit). A single load per screen.
import type { Component } from "svelte";
import { loadEcharts } from "./echarts";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Loaded = { default: Component<any> };

const LOADERS = {
  import: () => import("./Import.svelte"),
  assistant: () => import("./Assistant.svelte"),
  assistantPanel: () => import("./AssistantPanel.svelte"),
  crypto: () => import("./CryptoPanel.svelte"),
  budget: () => import("./Budget.svelte"),
  revenus: () => import("./Income.svelte"),
  goals: () => import("./Goals.svelte"),
  lifeInsurance: () => import("./LifeInsurance.svelte"),
  people: () => import("./People.svelte"),
  estateOverview: () => import("./EstateOverview.svelte"),
  dossier: () => import("./Dossier.svelte"),
  settings: () => import("./Settings.svelte"),
  bilan: () => import("./BilanExport.svelte"),
} satisfies Record<string, () => Promise<Loaded>>;

export type LazyScreen = keyof typeof LOADERS;

const cache = new Map<LazyScreen, Promise<Loaded>>();
const ready = new Map<LazyScreen, Loaded["default"]>();

/** Already-loaded component (immediate display when returning to a screen), otherwise `null`. */
export function loadedScreen(name: LazyScreen): Loaded["default"] | null {
  return ready.get(name) ?? null;
}

export function loadScreen(name: LazyScreen): Promise<Loaded["default"]> {
  let p = cache.get(name);
  if (!p) {
    p = (LOADERS[name] as () => Promise<Loaded>)();
    cache.set(name, p);
  }
  return p.then((m) => {
    ready.set(name, m.default);
    return m.default;
  });
}

/** Loads charts and the most visited screens in the background, once the app is displayed. */
export function preloadScreens(names: LazyScreen[] = ["budget", "revenus", "goals", "settings"]) {
  const idle = (cb: () => void) =>
    "requestIdleCallback" in window ? (window as Window & { requestIdleCallback: (cb: () => void) => void }).requestIdleCallback(cb) : setTimeout(cb, 300);
  idle(() => {
    loadEcharts().catch(() => {});
    names.forEach((n) => loadScreen(n).catch(() => {}));
  });
}
