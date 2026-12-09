import type { AccountKind, Category } from "./api";
import { discreet, MASK } from "./discreet.svelte";

const eur = new Intl.NumberFormat("fr-FR", { style: "currency", currency: "EUR" });
const eur0 = new Intl.NumberFormat("fr-FR", { style: "currency", currency: "EUR", maximumFractionDigits: 0 });
const eurCompact = new Intl.NumberFormat("fr-FR", { style: "currency", currency: "EUR", notation: "compact", maximumFractionDigits: 1 });
const pct = new Intl.NumberFormat("fr-FR", { style: "percent", maximumFractionDigits: 1, signDisplay: "exceptZero" });
const share = new Intl.NumberFormat("fr-FR", { style: "percent", maximumFractionDigits: 1 });
const dateFmt = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short", year: "numeric" });

// Single place where amounts are displayed: in discreet mode, MASK everywhere.
export const money = (cents: number) => (discreet.on ? MASK : eur.format(cents / 100));
export const money0 = (cents: number) => (discreet.on ? MASK : eur0.format(cents / 100));
export const moneyCompact = (cents: number) => (discreet.on ? MASK : eurCompact.format(cents / 100));
export const signedMoney = (cents: number) => (discreet.on ? MASK : (cents > 0 ? "+" : "") + eur0.format(cents / 100));

const byCurrency = new Map<string, Intl.NumberFormat>();
/** Amount in a currency (account in dollars, Swiss francs…): "1 234,56 $US". */
export function moneyIn(cents: number, currency: string | null | undefined, digits?: 0) {
  const cur = (currency || "EUR").toUpperCase();
  const key = cur + (digits === 0 ? "0" : "");
  let f = byCurrency.get(key);
  if (!f) {
    try {
      f = new Intl.NumberFormat("fr-FR", { style: "currency", currency: cur, ...(digits === 0 ? { maximumFractionDigits: 0 } : {}) });
    } catch {
      f = digits === 0 ? eur0 : eur;
    }
    byCurrency.set(key, f);
  }
  if (!discreet.on) return f.format(cents / 100);
  // Masked, but with its currency symbol ("•••• $US"): we hide the amount, not the currency.
  const sym = f.formatToParts(0).find((p) => p.type === "currency")?.value;
  return sym && cur !== "EUR" ? `•••• ${sym}` : MASK;
}
/** True for a currency other than the euro. */
export const isForeign = (currency: string | null | undefined) => !!currency && currency.toUpperCase() !== "EUR";
export const percent = (x: number) => pct.format(x);
export const shareOf = (x: number) => share.format(x);
export const date = (iso: string) => dateFmt.format(new Date(iso + "T00:00:00"));
export const today = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/**
 * Converts a hand-typed amount to cents: "12 345,67", "12345.67",
 * "3.300,50" (dot as thousands separator), "1,5k" or "2 k€" (thousands). Null if unreadable.
 */
export function parseEuros(input: string): number | null {
  // Accepted currency symbols and codes (foreign-currency accounts): "1 200 $", "CHF 300".
  let clean = input
    .replace(/[\s\u00a0\u202f€$£¥₹₩₺₪₱฿]/g, "")
    .replace(/eur(os?)?$/i, "")
    .replace(/^[A-Z]{3}(?=[-\d])|(?<=\d)[A-Z]{2,3}$/g, "");
  let factor = 1;
  if (/k$/i.test(clean)) {
    factor = 1000;
    clean = clean.slice(0, -1);
  }
  const lastComma = clean.lastIndexOf(",");
  const lastDot = clean.lastIndexOf(".");
  if (lastComma >= 0 && lastDot >= 0) {
    // The last separator is the decimal comma, the other one separates thousands.
    const dec = lastComma > lastDot ? "," : ".";
    const thousands = dec === "," ? "." : ",";
    clean = clean.split(thousands).join("").replace(dec, ".");
  } else if (/^-?[1-9]\d{0,2}(\.\d{3})+$/.test(clean) && factor === 1) {
    clean = clean.split(".").join(""); // "3.300": dot as thousands separator
  } else if (/^-?\d{1,3}(,\d{3}){2,}$/.test(clean)) {
    clean = clean.split(",").join(""); // "1,000,000"
  } else {
    clean = clean.replace(",", ".");
  }
  const decimals = factor === 1 ? 2 : 3;
  if (!new RegExp(`^-?\\d+(\\.\\d{0,${decimals}})?$`).test(clean)) return null;
  return Math.round(parseFloat(clean) * factor * 100);
}

/** Amount entered in a free-text field: "3 300", "3 300,50", "3300.5 €". Null if unreadable. */
export function parseAmount(input: string): number | null {
  if (!input.trim()) return 0;
  const c = parseEuros(input);
  return c === null ? null : Math.abs(c);
}
/**
 * Hand-typed decimal number (rate, percentage, months, age): "4,5", "4.5",
 * "4,5 %", "1 200". Null if empty or unreadable.
 */
export function parseDecimal(input: string): number | null {
  const s = input.replace(/[\s\u00a0\u202f%€]/g, "").replace(",", ".");
  if (!/^-?\d+(\.\d*)?$|^-?\.\d+$/.test(s)) return null;
  return Number(s);
}
/** Displays a number in an input field, French-style: "4,5", "0,25". */
export const decimalField = (x: number, digits = 2) =>
  (+x.toFixed(digits)).toLocaleString("fr-FR", { maximumFractionDigits: digits });

/** Displays an amount in an input field: "3 300" or "3 300,50". */
export const amountField = (cents: number) => {
  const c = Math.round(cents);
  // Whole euros without decimals, otherwise always two (« 509,40 », not « 509,4 »).
  const digits = c % 100 === 0 ? 0 : 2;
  return (c / 100).toLocaleString("fr-FR", { minimumFractionDigits: digits, maximumFractionDigits: 2 });
};

export const KIND_LABELS: Record<AccountKind, string> = {
  compte_courant: "Compte courant",
  livret_a: "Livret A",
  ldds: "LDDS",
  lep: "LEP",
  livret_jeune: "Livret Jeune",
  pel: "PEL",
  cel: "CEL",
  autre_livret: "Autre livret",
  pea: "PEA",
  pea_pme: "PEA-PME",
  cto: "Compte-titres",
  assurance_vie: "Assurance vie",
  per: "PER",
  epargne_salariale: "Épargne salariale (PEE)",
  crypto: "Crypto",
  immobilier: "Immobilier",
  scpi: "SCPI",
  metaux: "Or et métaux",
  autre: "Autre",
  credit: "Crédit / dette",
};

export const KIND_CATEGORY: Record<AccountKind, Category> = {
  compte_courant: "liquidites",
  livret_a: "epargne_reglementee",
  ldds: "epargne_reglementee",
  lep: "epargne_reglementee",
  livret_jeune: "epargne_reglementee",
  pel: "epargne_reglementee",
  cel: "epargne_reglementee",
  autre_livret: "epargne_reglementee",
  pea: "bourse",
  pea_pme: "bourse",
  cto: "bourse",
  assurance_vie: "assurance_retraite",
  per: "assurance_retraite",
  epargne_salariale: "assurance_retraite",
  crypto: "crypto",
  immobilier: "immobilier",
  scpi: "immobilier",
  metaux: "autre",
  autre: "autre",
  credit: "dettes",
};

/** Account types grouped for the form. */
export const KIND_GROUPS: { label: string; kinds: AccountKind[] }[] = [
  { label: "Comptes et livrets", kinds: ["compte_courant", "livret_a", "ldds", "lep", "livret_jeune", "pel", "cel", "autre_livret"] },
  { label: "Placements", kinds: ["pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale", "crypto"] },
  { label: "Actifs réels", kinds: ["immobilier", "scpi", "metaux", "autre"] },
  { label: "Dettes", kinds: ["credit"] },
];

/** A loan is entered as positive ("restant dû", outstanding) but counts as negative. */
export const isDebt = (k: AccountKind) => k === "credit";

/** Fixed order: the color follows the category, never its rank. */
export const CATEGORIES: Category[] = [
  "liquidites", "epargne_reglementee", "bourse", "assurance_retraite", "crypto", "immobilier", "autre", "dettes",
];

export const CATEGORY_LABELS: Record<Category, string> = {
  liquidites: "Liquidités",
  epargne_reglementee: "Épargne réglementée",
  bourse: "Bourse",
  assurance_retraite: "Assurance vie & retraite",
  crypto: "Crypto",
  immobilier: "Immobilier",
  autre: "Autre",
  dettes: "Dettes",
};

/** Index of the CSS variable --series-N associated with each category. */
export const categoryColorVar = (c: Category) => `var(--series-${CATEGORIES.indexOf(c) + 1})`;

import type { PropertyType, Usage } from "./api";

export const PROPERTY_TYPE_LABELS: Record<PropertyType, string> = {
  appartement: "Appartement",
  maison: "Maison",
  terrain: "Terrain",
  parking: "Parking / cave / box",
  autre: "Autre",
};

export const USAGE_LABELS: Record<Usage, string> = {
  residence_principale: "Résidence principale",
  residence_secondaire: "Résidence secondaire",
  locatif: "Investissement locatif",
  occupe_par_un_proche: "Occupé par un proche (usufruitier…)",
};

const m2Fmt = new Intl.NumberFormat("fr-FR", { style: "currency", currency: "EUR", maximumFractionDigits: 0 });
export const perM2 = (euros: number) => (discreet.on ? `${MASK}/m²` : `${m2Fmt.format(euros)}/m²`);

/** Département of an INSEE commune code ("2A", "974"…). */
export function departementOf(code: string): string {
  if (code.length !== 5) return "";
  return code.startsWith("97") || code.startsWith("98") ? code.slice(0, 3) : code.slice(0, 2);
}

const rtf = new Intl.RelativeTimeFormat("fr-FR", { numeric: "auto" });
/** "il y a 3 heures" (3 hours ago), from an ISO timestamp. */
export function ago(iso: string): string {
  const secs = (Date.parse(iso) - Date.now()) / 1000;
  const abs = Math.abs(secs);
  if (abs < 60) return "à l'instant";
  if (abs < 3600) return rtf.format(Math.round(secs / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(secs / 3600), "hour");
  return rtf.format(Math.round(secs / 86400), "day");
}

/** Account wrapper types where the notion of "montant versé" (amount deposited) makes sense. */
export const INVESTMENT_KINDS: AccountKind[] = [
  "pea", "pea_pme", "cto", "assurance_vie", "per", "epargne_salariale", "crypto", "immobilier", "scpi", "metaux", "autre",
];

/** Svelte action: focuses the element when it appears (`autofocus` is unreliable under WebKitGTK). */
export function focusOnMount(node: HTMLElement) {
  requestAnimationFrame(() => node.focus());
}
