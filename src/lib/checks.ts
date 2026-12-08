import type { AccountKind } from "./api";
import { money0 } from "./format";

/**
 * Consistency checks on input. They never block (except `block`):
 * they flag what looks like a typo or an omission.
 */
export interface Check {
  level: "block" | "warn";
  message: string;
}

/** Regulatory deposit ceilings (end of 2026), in cents. */
export const CEILINGS: Partial<Record<AccountKind, { cents: number; label: string }>> = {
  livret_a: { cents: 22_950_00, label: "Livret A" },
  ldds: { cents: 12_000_00, label: "LDDS" },
  lep: { cents: 10_000_00, label: "LEP" },
  livret_jeune: { cents: 1_600_00, label: "Livret Jeune" },
  pel: { cents: 61_200_00, label: "PEL" },
  cel: { cents: 15_300_00, label: "CEL" },
};
/** Ceilings that apply to deposits (and not to the value). */
export const INVESTED_CEILINGS: Partial<Record<AccountKind, { cents: number; label: string }>> = {
  pea: { cents: 150_000_00, label: "PEA" },
  pea_pme: { cents: 225_000_00, label: "PEA-PME (cumulé avec le PEA)" },
};

export interface ValuationInput {
  kind: AccountKind;
  date: string;
  value: number | null;
  invested: number | null;
  /** Last known value before this one, to spot an extra zero. */
  previous?: number | null;
  openedOn?: string | null;
  today: string;
}

export function checkValuation(v: ValuationInput): Check[] {
  const out: Check[] = [];
  if (v.date > v.today) out.push({ level: "block", message: "Cette date est dans le futur : choisis aujourd'hui ou une date passée." });
  if (v.openedOn && v.date < v.openedOn)
    out.push({ level: "warn", message: `Date antérieure à l'ouverture du compte (${v.openedOn.split("-").reverse().join("/")}).` });
  if (v.value === null) return out;
  const value = Math.abs(v.value);

  if (v.value < 0 && v.kind !== "compte_courant" && v.kind !== "credit")
    out.push({ level: "warn", message: "Valeur négative : seul un compte courant peut être à découvert. Pour une dette, crée un compte « Crédit / dette »." });

  const ceiling = CEILINGS[v.kind];
  // Capitalized interest may exceed the ceiling: only warn beyond 10 %.
  if (ceiling && value > ceiling.cents * 1.1)
    out.push({
      level: "warn",
      message: `Plus de 10 % au-dessus du plafond du ${ceiling.label} (${money0(ceiling.cents)}). Les intérêts peuvent le dépasser, mais vérifie le montant : un zéro de trop ?`,
    });

  if (v.previous && v.previous > 0 && value > 0) {
    const ratio = value / v.previous;
    if (ratio >= 8 || ratio <= 1 / 8)
      out.push({
        level: "warn",
        message: `${ratio > 1 ? "×" : "÷"}${Math.round(ratio > 1 ? ratio : 1 / ratio)} par rapport à la valeur précédente (${money0(v.previous)}) : un zéro de trop ou une virgule oubliée ?`,
      });
  }

  if (v.invested !== null && v.invested > 0 && v.kind !== "credit") {
    if (v.invested > value * 3 && value > 0)
      out.push({ level: "warn", message: "Le total versé dépasse 3 fois la valeur : une perte de plus de 66 % est rare. Vérifie les deux montants." });
    else if (value > v.invested * 20)
      out.push({ level: "warn", message: "La valeur dépasse 20 fois le total versé : as-tu bien saisi tous tes versements ?" });
    const ic = INVESTED_CEILINGS[v.kind];
    if (ic && v.invested > ic.cents)
      out.push({ level: "warn", message: `Les versements sur un ${ic.label} sont plafonnés à ${money0(ic.cents)}.` });
  }
  return out;
}

export interface DepositInput {
  kind: AccountKind;
  /** Deposit amount. */
  amount: number;
  /** Total deposited after this deposit. */
  total: number;
  /** Largest deposit already known (increase of the running total from one row to the next). */
  largest: number | null;
}

/** Deposit-specific checks: deposit ceiling and extra zero. */
export function checkDeposit(d: DepositInput): Check[] {
  const out: Check[] = [];
  const ic = INVESTED_CEILINGS[d.kind];
  if (ic && d.total > ic.cents)
    out.push({
      level: "warn",
      message: `Ce versement porterait tes versements à ${money0(d.total)} : le plafond du ${ic.label} est de ${money0(ic.cents)}.`,
    });
  if (d.largest && d.largest > 0 && d.amount >= d.largest * 10)
    out.push({
      level: "warn",
      message: `${money0(d.amount)} : ${Math.round(d.amount / d.largest)} fois ton plus gros versement (${money0(d.largest)}). Un zéro de trop ?`,
    });
  return out;
}

/** Largest deposit in a history (rows from most recent to oldest). */
export function largestDeposit(rows: { invested_cents: number | null }[]): number | null {
  const totals = rows.map((r) => r.invested_cents).filter((c): c is number => c !== null).reverse();
  let best: number | null = null;
  totals.forEach((t, i) => {
    const step = i === 0 ? t : t - totals[i - 1];
    if (step > 0 && (best === null || step > best)) best = step;
  });
  return best;
}

export interface InvestedTrend {
  invested: number;
  /** Previous row that has a total deposited. */
  before: { date: string; invested: number } | null;
  /** Next row that has a total deposited. */
  after: { date: string; invested: number } | null;
}

const frDate = (d: string) => d.split("-").reverse().join("/");

/**
 * The total deposited is cumulative: it only drops after a withdrawal. A drop
 * almost always signals that a single day's deposit was entered instead of the running total.
 */
export function checkInvestedTrend(t: InvestedTrend): Check[] {
  if (t.before && t.invested < t.before.invested)
    return [{
      level: "warn",
      message: `Plus bas que le total versé du ${frDate(t.before.date)} (${money0(t.before.invested)}). C'est le cumul de tous tes versements depuis l'ouverture, pas le versement du jour (il ne baisse qu'après un retrait). Pour noter un seul versement, choisis « J'ai fait un versement » : Thunes fait l'addition.`,
    }];
  if (t.after && t.invested > t.after.invested)
    return [{
      level: "warn",
      message: `Plus haut que le total versé du ${frDate(t.after.date)} (${money0(t.after.invested)}), une date plus récente : le cumul ne baisse qu'après un retrait. Vérifie les deux lignes.`,
    }];
  return [];
}

/** Accounts limited to one per person (art. L221-3 CMF, PEA). */
const ONE_PER_PERSON: Partial<Record<AccountKind, string>> = {
  livret_a: "Livret A",
  ldds: "LDDS",
  lep: "LEP",
  livret_jeune: "Livret Jeune",
  pea: "PEA",
  pea_pme: "PEA-PME",
};

/**
 * New account of a type limited to one per person while one already exists:
 * fine if it belongs to someone else in the household, otherwise it's a duplicate.
 */
export function checkUnique(kind: AccountKind, existing: number, householdSize: number): Check[] {
  const label = ONE_PER_PERSON[kind];
  if (!label || existing === 0) return [];
  if (existing >= householdSize)
    return [{ level: "warn", message: `Tu as déjà ${existing} ${label} pour ${householdSize} personne${householdSize > 1 ? "s" : ""} : on ne peut en avoir qu'un par personne. Doublon ?` }];
  return [{ level: "warn", message: `Tu as déjà un ${label}. Un seul par personne : indique ensuite à qui appartient celui-ci (titulaires).` }];
}

/** Annual fees entered as a percentage (e.g. 0,75). */
export function checkFee(pct: number | null): Check[] {
  if (pct === null) return [];
  if (pct < 0) return [{ level: "block", message: "Des frais ne peuvent pas être négatifs." }];
  if (pct > 4) return [{ level: "warn", message: `${pct} % par an, c'est très élevé : as-tu saisi des frais d'entrée (payés une fois) au lieu des frais annuels ?` }];
  return [];
}

/** Return or inflation rate entered as a percentage. */
export function checkRate(pct: number | null, what: "rendement" | "inflation" | "croissance"): Check[] {
  if (pct === null) return [];
  if (what === "inflation" && (pct < -2 || pct > 10))
    return [{ level: "warn", message: "Inflation inhabituelle : la BCE vise 2 % par an, la moyenne française depuis 2000 est d'environ 1,8 %." }];
  if (what === "rendement" && pct > 12)
    return [{ level: "warn", message: `${pct} % par an sur la durée, c'est très optimiste : les actions mondiales ont rapporté environ 7 % par an en moyenne sur longue période.` }];
  if (pct < -20 || pct > 30) return [{ level: "warn", message: "Ce taux semble aberrant : vérifie la saisie (5 pour 5 %, pas 0,05)." }];
  return [];
}

/** Plausible age from a date of birth. */
export function checkBirthDate(iso: string, todayIso: string): Check[] {
  if (!iso) return [];
  if (iso > todayIso) return [{ level: "block", message: "Date de naissance dans le futur." }];
  const age = (Date.parse(todayIso) - Date.parse(iso)) / (365.25 * 86_400_000);
  if (age > 115) return [{ level: "warn", message: "Plus de 115 ans : vérifie l'année." }];
  return [];
}
