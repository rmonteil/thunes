// Lignes de bourse : contrôles et libellés côté interface (mêmes codes que le cœur Rust).
import type { SecKind } from "./api";
import { discreet, MASK, shownQty } from "./discreet.svelte";

/** Code ISIN valide : 2 lettres, 9 caractères, chiffre de contrôle (Luhn). */
export function isinValid(raw: string): boolean {
  const s = raw.replace(/\s+/g, "").toUpperCase();
  if (!/^[A-Z]{2}[A-Z0-9]{9}[0-9]$/.test(s)) return false;
  const digits = [...s].map((c) => (/[0-9]/.test(c) ? c : String(c.charCodeAt(0) - 55))).join("");
  let sum = 0;
  for (let i = 0; i < digits.length; i++) {
    let d = +digits[digits.length - 1 - i];
    if (i % 2 === 1) {
      d *= 2;
      if (d > 9) d -= 9;
    }
    sum += d;
  }
  return sum % 10 === 0;
}

/** Message d'erreur pour une saisie qui ressemble à un ISIN, ou null. */
export function isinProblem(raw: string): string | null {
  const s = raw.replace(/\s+/g, "").toUpperCase();
  if (!/^[A-Z]{2}[A-Z0-9]{6,}$/.test(s) || !/[0-9]/.test(s)) return null;
  if (s.length !== 12) return `Un code ISIN a 12 caractères : « ${s} » en a ${s.length}.`;
  if (!isinValid(s)) return `« ${s} » n'est pas un code ISIN valide : vérifie chaque caractère (le dernier sert de contrôle).`;
  return null;
}

export const looksLikeIsin = (raw: string) => /^[A-Z]{2}[A-Z0-9]{9}[0-9]$/.test(raw.replace(/\s+/g, "").toUpperCase());

export const KIND_LABEL: Record<SecKind, string> = {
  etf: "ETF",
  action: "Action",
  fonds: "Fonds",
  obligation: "Obligation",
  autre: "Titre",
};

export const INDICES: { code: string; label: string }[] = [
  { code: "msci_world", label: "MSCI World (pays développés)" },
  { code: "all_world", label: "Monde entier (MSCI ACWI, FTSE All-World)" },
  { code: "sp500", label: "S&P 500 (États-Unis)" },
  { code: "nasdaq100", label: "Nasdaq-100 (technologie américaine)" },
  { code: "msci_em", label: "Pays émergents (MSCI EM)" },
  { code: "europe", label: "Europe (STOXX 600, MSCI Europe)" },
  { code: "emu", label: "Zone euro (MSCI EMU, Euro Stoxx)" },
  { code: "cac40", label: "CAC 40 (France)" },
  { code: "japan", label: "Japon" },
];

export const SECTORS: { code: string; label: string }[] = [
  { code: "it", label: "Technologie" },
  { code: "fin", label: "Finance" },
  { code: "hc", label: "Santé" },
  { code: "cd", label: "Consommation (luxe, auto, loisirs)" },
  { code: "cs", label: "Consommation courante" },
  { code: "ind", label: "Industrie" },
  { code: "com", label: "Communication et médias" },
  { code: "en", label: "Énergie" },
  { code: "mat", label: "Matériaux" },
  { code: "ut", label: "Services aux collectivités" },
  { code: "re", label: "Immobilier" },
];

/** Quantité « à la française » : 15, 2,5, 0,123456. */
export const qty = (q: number) => shownQty(q.toLocaleString("fr-FR", { maximumFractionDigits: 6 }));

/** Cours ou PRU : 2 à 4 décimales. */
export const unitPrice = (p: number | null) =>
  p === null ? "—" : discreet.on ? MASK : `${p.toLocaleString("fr-FR", { minimumFractionDigits: 2, maximumFractionDigits: p < 10 ? 4 : 2 })} €`;

/** Nombre décimal saisi (virgule ou point, espaces) ; null si invalide. */
export function parseNumber(raw: string): number | null {
  const s = raw.replace(/[\s  €]/g, "").replace(",", ".");
  if (!s) return null;
  const n = Number(s);
  return Number.isFinite(n) ? n : null;
}

export const pct = (x: number | null | undefined, digits = 1) =>
  x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
