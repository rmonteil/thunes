// Discreet mode: masks all amounts so the screen can be shown without revealing
// how much you have. Like Finary ("secret mode", eye icon at the top of the screen) and
// Trading 212 ("Visual Privacy Mode": amounts hidden, percentages and prices
// visible), we keep percentages, dates and labels.
//
// Three layers, from cleanest to safety net:
// 1. format.ts: money(), money0(), moneyCompact(), signedMoney() return
//    MASK when the mode is on (reactive: screens update by themselves).
//    Charts go through these functions; Chart.svelte redraws them.
// 2. A safety net on the DOM: any remaining "1 234 €" text (sentences computed by
//    the Rust engine, toLocaleString…) is masked, including in tooltips
//    (title, aria-label). The original is restored as soon as the mode is turned off.
// 3. Amount input fields: displayed as dots while they don't have
//    focus (CSS, html.discreet).
// The state is kept by the engine (discret.json file, readable while the vault is closed)
// so that desktop notifications also mask amounts.

import { invoke } from "./ipc";

/** What replaces an amount: fixed length, so as not to reveal the order of magnitude. */
export const MASK = "•••• €";
/** What replaces a quantity (securities, crypto): quantity × price = amount. */
export const MASK_QTY = "••••";

const state = $state({ on: false });
/** > 0 during withAmounts(): the text leaves the screen (clipboard…). */
let revealing = 0;

export const discreet = {
  get on() {
    return state.on && revealing === 0;
  },
};

/**
 * Computes a text that leaves the screen (copied to send it, exported) with the
 * real amounts, even in discreet mode: the mask only concerns the display.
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
 * A euro amount in a text: "1 234,56 €", "-12 €", "3,5 k€",
 * "1,2 M€", "250 €/mois". Regular, non-breaking and thin spaces accepted.
 */
// A separator (space, dot, or comma followed by a digit) is always followed
// by a digit: in "le 17/11, 649 €", only "649 €" is an amount.
const AMOUNT = /[-+\u2212]?\d(?:(?:[ \u00a0\u202f.]|,(?=\d))?\d)*[\s\u00a0\u202f]?(?:k|M|Md|Mds)?[\s\u00a0\u202f]?€/g;

/** Replaces each amount in a text with MASK (nothing else changes). */
export function maskText(text: string): string {
  return text.replace(AMOUNT, MASK);
}

/** Displayed text: masked if discreet mode is on. */
export function shown(text: string): string {
  return state.on ? maskText(text) : text;
}

/** Displayed quantity (securities, crypto). */
export function shownQty(text: string): string {
  return state.on ? MASK_QTY : text;
}

// ------------------------------------------------------------ charts

// ECharts charts: drawn on a canvas, outside the DOM safety net. The
// screens' formatters already go through money() (masked); here, the safety net: every string returned by a formatter goes through the
// mask again, and whatever has no formatter (value axis, default
// tooltip, description read by screen readers) no longer shows numbers.
type Obj = Record<string, unknown>;
/** Plain object literals only: an ECharts gradient or date is kept as-is. */
const isObj = (v: unknown): v is Obj =>
  typeof v === "object" && v !== null && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null);
function maskFormatters(v: unknown, depth = 0): unknown {
  if (depth > 6) return v;
  if (Array.isArray(v)) return v.map((x) => maskFormatters(x, depth + 1));
  if (!isObj(v)) return v;
  const out: Obj = {};
  for (const [k, x] of Object.entries(v)) {
    if (k === "data") out[k] = x; // the data itself isn't displayed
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
/** ECharts option to draw in discreet mode. */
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

// ------------------------------------------------------------ DOM safety net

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

/** Restores the original texts, except those the UI has changed in the meantime. */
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

// ------------------------------------------------------------ persisted state

/** Reads the persisted state (at startup, even before the password). */
export async function loadDiscreet(): Promise<void> {
  try {
    apply((await invoke<boolean | null>("discreet_mode")) === true);
  } catch {
    /* outside Tauri (tests): normal mode */
  }
}

/** Turns discreet mode on or off, and persists it. */
export async function setDiscreet(on: boolean): Promise<void> {
  apply(on);
  try {
    await invoke("set_discreet_mode", { on });
  } catch {
    /* the display follows anyway */
  }
}

export const toggleDiscreet = () => setDiscreet(!state.on);
