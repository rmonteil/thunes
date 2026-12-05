// Dates saisies à la française (jj/mm/aaaa), indépendamment de la langue du système :
// les champs de date natifs affichaient « 09/21/2012 » sous une locale anglaise.

const pad = (n: number) => String(n).padStart(2, "0");
export const isoOf = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** « 2012-09-21 » → « 21/09/2012 » ; vide si absent ou illisible. */
export function frDate(iso: string | null | undefined): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso ?? "");
  return m ? `${m[3]}/${m[2]}/${m[1]}` : "";
}

const MONTHS: [RegExp, number][] = [
  [/^janv?/, 1], [/^f[ée]v/, 2], [/^mars?$/, 3], [/^avr/, 4], [/^mai$/, 5], [/^juin$/, 6],
  [/^juil/, 7], [/^ao[uû]/, 8], [/^sept?/, 9], [/^oct/, 10], [/^nov/, 11], [/^d[ée]c/, 12],
];

export type DateParse = { iso: string } | { error: string } | null;

/**
 * Lit une date tapée librement : « 21/09/2012 », « 21-9-12 », « 21.09.2012 », « 21092012 »,
 * « 5/12 » (année en cours), « 5 déc. 2026 », « 2012-09-21 », « aujourd'hui », « hier ».
 * Null si le champ est vide, sinon la date ISO ou un message d'erreur.
 */
export function parseFrDate(input: string, now = new Date()): DateParse {
  const s = input.trim().toLowerCase().replace(/\s+/g, " ");
  if (!s) return null;
  if (/^(aujourd'?hui|auj|today)$/.test(s.replace("’", "'"))) return { iso: isoOf(now) };
  if (s === "hier") return { iso: isoOf(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1)) };

  let d: number, m: number, y: number | null;
  let iso = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})$/.exec(s);
  if (iso) {
    [y, m, d] = [+iso[1], +iso[2], +iso[3]];
  } else if (/^\d{8}$/.test(s)) {
    [d, m, y] = [+s.slice(0, 2), +s.slice(2, 4), +s.slice(4)];
  } else if (/^\d{6}$/.test(s)) {
    [d, m, y] = [+s.slice(0, 2), +s.slice(2, 4), +s.slice(4)];
  } else {
    const parts = s.split(/[\s/.\-]+/).filter(Boolean);
    if (parts.length < 2 || parts.length > 3 || !/^\d{1,2}$/.test(parts[0])) return { error: "Date illisible : écris-la jj/mm/aaaa, par exemple 21/09/2012." };
    d = +parts[0];
    if (/^\d{1,2}$/.test(parts[1])) m = +parts[1];
    else {
      const hit = MONTHS.find(([re]) => re.test(parts[1]));
      if (!hit) return { error: `Mois « ${parts[1]} » inconnu : écris la date jj/mm/aaaa.` };
      m = hit[1];
    }
    if (parts[2] !== undefined && !/^\d{2}$|^\d{4}$/.test(parts[2])) return { error: "Année illisible : écris-la sur 4 chiffres, par exemple 2012." };
    y = parts[2] === undefined ? null : +parts[2];
  }
  if (y === null) y = now.getFullYear();
  else if (y < 100) y += y <= (now.getFullYear() % 100) + 10 ? 2000 : 1900;
  if (m < 1 || m > 12) return { error: `Le mois ${m} n'existe pas : écris la date jj/mm/aaaa.` };
  const date = new Date(y, m - 1, d);
  if (d < 1 || date.getMonth() !== m - 1) return { error: `Le ${pad(d)}/${pad(m)}/${y} n'existe pas.` };
  if (y < 1900 || y > 2200) return { error: `Année ${y} improbable : vérifie la date.` };
  return { iso: isoOf(date) };
}

/** Contrôle des bornes ; message en français ou null. */
export function boundsError(iso: string, min?: string | null, max?: string | null, today = isoOf(new Date())): string | null {
  if (max && iso > max) return max === today ? "Cette date est dans le futur." : `La date doit être au plus tard le ${frDate(max)}.`;
  if (min && iso < min) return min === today ? "Cette date est déjà passée." : `La date doit être au plus tôt le ${frDate(min)}.`;
  return null;
}

export const MONTH_NAMES = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

/** Grille d'un mois, semaines commençant le lundi : null pour les cases vides. */
export function monthGrid(year: number, month0: number): (string | null)[] {
  const first = new Date(year, month0, 1);
  const lead = (first.getDay() + 6) % 7;
  const days = new Date(year, month0 + 1, 0).getDate();
  const cells: (string | null)[] = Array(lead).fill(null);
  for (let d = 1; d <= days; d++) cells.push(isoOf(new Date(year, month0, d)));
  while (cells.length % 7) cells.push(null);
  return cells;
}
