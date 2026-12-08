// Écrans chargés à la demande : leur code n'est lu qu'à la première visite,
// pas au démarrage (voir l'audit de performances). Une seule lecture par écran.
import type { Component } from "svelte";
import { loadEcharts } from "./echarts";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Loaded = { default: Component<any> };

const LOADERS = {
  import: () => import("./Import.svelte"),
  assistant: () => import("./Assistant.svelte"),
  crypto: () => import("./CryptoPanel.svelte"),
  budget: () => import("./Budget.svelte"),
  revenus: () => import("./Revenus.svelte"),
  goals: () => import("./Goals.svelte"),
  lifeInsurance: () => import("./LifeInsurance.svelte"),
  people: () => import("./People.svelte"),
  succession: () => import("./Succession.svelte"),
  dossier: () => import("./Dossier.svelte"),
  settings: () => import("./Settings.svelte"),
  bilan: () => import("./BilanExport.svelte"),
} satisfies Record<string, () => Promise<Loaded>>;

export type LazyScreen = keyof typeof LOADERS;

const cache = new Map<LazyScreen, Promise<Loaded>>();
const ready = new Map<LazyScreen, Loaded["default"]>();

/** Composant déjà chargé (affichage immédiat au retour sur un écran), sinon `null`. */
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

/** Charge en tâche de fond les graphiques et les écrans les plus visités, une fois l'app affichée. */
export function preloadScreens(names: LazyScreen[] = ["budget", "revenus", "goals", "settings"]) {
  const idle = (cb: () => void) =>
    "requestIdleCallback" in window ? (window as Window & { requestIdleCallback: (cb: () => void) => void }).requestIdleCallback(cb) : setTimeout(cb, 300);
  idle(() => {
    loadEcharts().catch(() => {});
    names.forEach((n) => loadScreen(n).catch(() => {}));
  });
}
