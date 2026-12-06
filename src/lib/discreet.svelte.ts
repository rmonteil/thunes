// Mode discret : masque tous les montants pour montrer l'écran sans montrer
// combien on a. Comme Finary (« secret mode », icône œil en haut de l'écran) et
// Trading 212 (« Visual Privacy Mode » : montants cachés, pourcentages et cours
// visibles), on garde les pourcentages, les dates et les libellés.
//
// Trois couches, du plus propre au filet de sécurité :
// 1. format.ts : money(), money0(), moneyCompact(), signedMoney() renvoient
//    MASK quand le mode est actif (réactif : les écrans se mettent à jour seuls).
//    Les graphiques passent par ces fonctions ; Chart.svelte les redessine.
// 2. Un filet sur le DOM : tout texte « 1 234 € » restant (phrases calculées par
//    le moteur Rust, toLocaleString…) est masqué, y compris dans les infobulles
//    (title, aria-label). L'original est rendu dès que le mode est coupé.
// 3. Champs de saisie de montants : affichés en points tant qu'ils n'ont pas le
//    focus (CSS, html.discreet).
// L'état est gardé par le moteur (fichier discret.json, lisible coffre fermé)
// pour que les notifications du bureau masquent aussi les montants.

import { invoke } from "@tauri-apps/api/core";

/** Ce qui remplace un montant : longueur fixe, pour ne pas trahir l'ordre de grandeur. */
export const MASK = "•••• €";
/** Ce qui remplace une quantité (titres, cryptos) : quantité × cours = montant. */
export const MASK_QTY = "••••";

const state = $state({ on: false });
/** > 0 pendant withAmounts() : le texte part hors de l'écran (presse-papiers…). */
let revealing = 0;

export const discreet = {
  get on() {
    return state.on && revealing === 0;
  },
};

/**
 * Calcule un texte qui quitte l'écran (copié pour l'envoyer, exporté) avec les
 * vrais montants, même en mode discret : le masque ne concerne que l'affichage.
 */
export function withAmounts<T>(fn: () => T): T {
  revealing++;
  try {
    return fn();
  } finally {
    revealing--;
  }
}

/**
 * Un montant en euros dans un texte : « 1 234,56 € », « -12 € », « 3,5 k€ »,
 * « 1,2 M€ », « 250 €/mois ». Espaces normales, insécables et fines acceptées.
 */
// Un séparateur (espace, point, ou virgule suivie d'un chiffre) est toujours suivi
// d'un chiffre : dans « le 17/11, 649 € », seul « 649 € » est un montant.
const AMOUNT = /[-+\u2212]?\d(?:(?:[ \u00a0\u202f.]|,(?=\d))?\d)*[\s\u00a0\u202f]?(?:k|M|Md|Mds)?[\s\u00a0\u202f]?€/g;

/** Remplace chaque montant d'un texte par MASK (rien d'autre ne change). */
export function maskText(text: string): string {
  return text.replace(AMOUNT, MASK);
}

/** Texte affiché : masqué si le mode discret est actif. */
export function shown(text: string): string {
  return state.on ? maskText(text) : text;
}

/** Quantité affichée (titres, cryptos). */
export function shownQty(text: string): string {
  return state.on ? MASK_QTY : text;
}

// ------------------------------------------------------------ graphiques

// Graphiques ECharts : dessinés sur un canvas, hors du filet DOM. Les
// formateurs des écrans passent déjà par money() (masqué) ; ici, le filet : toute chaîne renvoyée par un formateur est repassée au
// masque, et ce qui n'a pas de formateur (axe de valeurs, infobulle par
// défaut, description lue par les lecteurs d'écran) n'affiche plus de nombres.
type Obj = Record<string, unknown>;
/** Objet littéral seulement : un dégradé ou une date ECharts se garde tel quel. */
const isObj = (v: unknown): v is Obj =>
  typeof v === "object" && v !== null && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null);
function maskFormatters(v: unknown, depth = 0): unknown {
  if (depth > 6) return v;
  if (Array.isArray(v)) return v.map((x) => maskFormatters(x, depth + 1));
  if (!isObj(v)) return v;
  const out: Obj = {};
  for (const [k, x] of Object.entries(v)) {
    if (k === "data") out[k] = x; // les données elles-mêmes ne s'affichent pas
    else if ((k === "formatter" || k === "valueFormatter") && typeof x === "function") {
      const f = x as (...a: unknown[]) => unknown;
      out[k] = (...a: unknown[]) => {
        const r = f(...a);
        return typeof r === "string" ? maskText(r) : r;
      };
    } else out[k] = maskFormatters(x, depth + 1);
  }
  return out;
}
const hideNumbers = () => MASK_QTY;
/** Option ECharts à dessiner en mode discret. */
export function discreetChartOption(o: object): object {
  const m = maskFormatters(o) as Obj;
  const axes = (key: string) => {
    const a = m[key];
    if (a === undefined) return;
    m[key] = (Array.isArray(a) ? a : [a]).map((ax: Obj) =>
      isObj(ax) && ax.type === "value"
        ? { ...ax, axisLabel: { ...(isObj(ax.axisLabel) ? ax.axisLabel : {}), formatter: isObj(ax.axisLabel) && ax.axisLabel.formatter ? (ax.axisLabel as Obj).formatter : hideNumbers } }
        : ax,
    );
  };
  axes("xAxis");
  axes("yAxis");
  if (isObj(m.tooltip) && !m.tooltip.formatter && !m.tooltip.valueFormatter) m.tooltip = { ...m.tooltip, valueFormatter: hideNumbers };
  m.aria = { enabled: true, label: { description: "Graphique masqué (mode discret)." } };
  return m;
}

// ------------------------------------------------------------ filet sur le DOM

const ATTRS = ["title", "aria-label", "aria-valuetext"];
const textOriginals = new WeakMap<Node, string>();
const attrOriginals = new WeakMap<Element, Record<string, string>>();
let observer: MutationObserver | null = null;

function skip(node: Node): boolean {
  const p = node.parentElement;
  return !p || !!p.closest("script, style, textarea, [data-discreet-off]");
}

function maskTextNode(node: Node) {
  const v = node.nodeValue ?? "";
  if (!v || skip(node)) return;
  const m = maskText(v);
  if (m === v) return;
  textOriginals.set(node, v);
  node.nodeValue = m;
}

function maskAttrs(el: Element) {
  if (el.closest("[data-discreet-off]")) return;
  for (const a of ATTRS) {
    const v = el.getAttribute(a);
    if (!v) continue;
    const m = maskText(v);
    if (m === v) continue;
    const o = attrOriginals.get(el) ?? {};
    o[a] = v;
    attrOriginals.set(el, o);
    el.setAttribute(a, m);
  }
}

function maskTree(root: Node) {
  if (root.nodeType === Node.TEXT_NODE) return maskTextNode(root);
  if (root.nodeType !== Node.ELEMENT_NODE) return;
  maskAttrs(root as Element);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (n.nodeType === Node.TEXT_NODE) maskTextNode(n);
    else maskAttrs(n as Element);
  }
}

/** Rend les textes d'origine, sauf ceux que l'interface a changés entre-temps. */
function restoreTree(root: Node) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  for (let n: Node | null = root; n; n = walker.nextNode()) {
    if (n.nodeType === Node.TEXT_NODE) {
      const o = textOriginals.get(n);
      if (o !== undefined && n.nodeValue === maskText(o)) n.nodeValue = o;
      textOriginals.delete(n);
    } else if (n.nodeType === Node.ELEMENT_NODE) {
      const el = n as Element;
      const o = attrOriginals.get(el);
      if (o) {
        for (const [a, v] of Object.entries(o)) if (el.getAttribute(a) === maskText(v)) el.setAttribute(a, v);
        attrOriginals.delete(el);
      }
    }
  }
}

function startObserver() {
  if (observer || typeof document === "undefined" || typeof MutationObserver === "undefined") return;
  maskTree(document.body);
  observer = new MutationObserver((records) => {
    for (const r of records) {
      if (r.type === "characterData") maskTextNode(r.target);
      else if (r.type === "attributes") maskAttrs(r.target as Element);
      else r.addedNodes.forEach(maskTree);
    }
  });
  observer.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRS });
}

function stopObserver() {
  if (!observer) return;
  observer.disconnect();
  observer = null;
  restoreTree(document.body);
}

function apply(on: boolean) {
  state.on = on;
  if (typeof document === "undefined") return;
  document.documentElement.classList.toggle("discreet", on);
  if (on) startObserver();
  else stopObserver();
}

// ------------------------------------------------------------ état mémorisé

/** Lit l'état mémorisé (au démarrage, avant même le mot de passe). */
export async function loadDiscreet(): Promise<void> {
  try {
    apply((await invoke<boolean | null>("discreet_mode")) === true);
  } catch {
    /* hors de Tauri (tests) : mode normal */
  }
}

/** Active ou coupe le mode discret, et le mémorise. */
export async function setDiscreet(on: boolean): Promise<void> {
  apply(on);
  try {
    await invoke("set_discreet_mode", { on });
  } catch {
    /* l'affichage suit quand même */
  }
}

export const toggleDiscreet = () => setDiscreet(!state.on);
