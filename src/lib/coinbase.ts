/**
 * Calcule le « total versé » en crypto à partir de l'historique de transactions exporté
 * par Coinbase (Profil › Relevés › Générer un rapport, format CSV).
 * Total versé = achats (frais compris) − ventes, en euros. Les cryptos reçues d'ailleurs
 * ne comptent pas : elles ont été payées ailleurs.
 */
export interface CoinbaseSummary {
  investedCents: number;
  buys: number;
  sells: number;
  /** Lignes ignorées faute de prix en euros (autre devise). */
  skipped: number;
  first: string | null;
  last: string | null;
}

/** Découpe une ligne CSV en tenant compte des guillemets. */
function splitCsv(line: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quoted = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (quoted) {
      if (c === '"' && line[i + 1] === '"') {
        cur += '"';
        i++;
      } else if (c === '"') quoted = false;
      else cur += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") {
      out.push(cur);
      cur = "";
    } else cur += c;
  }
  out.push(cur);
  return out.map((s) => s.trim());
}

/** « €1,234.56 », « -1234.5 », « 1234,56 € » → centimes (valeur absolue). */
function amount(s: string): number | null {
  let t = s.replace(/[€$£\s]/g, "").replace(/^-/, "");
  if (!t) return null;
  if (/^\d{1,3}(,\d{3})+(\.\d+)?$/.test(t)) t = t.replace(/,/g, "");
  else if (/^\d+,\d{1,2}$/.test(t)) t = t.replace(",", ".");
  const n = Number(t);
  return Number.isFinite(n) ? Math.round(n * 100) : null;
}

export function parseCoinbaseCsv(text: string): CoinbaseSummary {
  const lines = text.replace(/^﻿/, "").split(/\r?\n/);
  const headerAt = lines.findIndex((l) => /transaction type/i.test(l) && /timestamp/i.test(l));
  if (headerAt < 0) throw new Error("Ce fichier ne ressemble pas à un historique Coinbase : la colonne « Transaction Type » est introuvable.");
  const head = splitCsv(lines[headerAt]).map((h) => h.toLowerCase());
  const col = (re: RegExp) => head.findIndex((h) => re.test(h));
  const iType = col(/^transaction type$/);
  const iTime = col(/^timestamp$/);
  const iCur = col(/price currency/);
  const iTotal = col(/^total|total \(inclusive/);
  const iSub = col(/subtotal/);
  if (iType < 0 || (iTotal < 0 && iSub < 0)) throw new Error("Colonnes de montant introuvables dans l'export Coinbase.");

  const s: CoinbaseSummary = { investedCents: 0, buys: 0, sells: 0, skipped: 0, first: null, last: null };
  for (const line of lines.slice(headerAt + 1)) {
    if (!line.trim()) continue;
    const c = splitCsv(line);
    const type = (c[iType] ?? "").toLowerCase();
    const isBuy = /\bbuy\b/.test(type);
    const isSell = /\bsell\b/.test(type);
    if (!isBuy && !isSell) continue;
    const cur = iCur >= 0 ? (c[iCur] ?? "").toUpperCase() : "EUR";
    const raw = c[iTotal >= 0 ? iTotal : iSub] ?? "";
    if ((cur && cur !== "EUR") || (!cur && !raw.includes("€"))) {
      s.skipped++;
      continue;
    }
    const v = amount(raw);
    if (v === null) {
      s.skipped++;
      continue;
    }
    if (isBuy) {
      s.investedCents += v;
      s.buys++;
    } else {
      s.investedCents -= v;
      s.sells++;
    }
    const d = (c[iTime] ?? "").slice(0, 10);
    if (d) {
      if (!s.first || d < s.first) s.first = d;
      if (!s.last || d > s.last) s.last = d;
    }
  }
  return s;
}
