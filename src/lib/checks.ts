import type { AccountKind } from "./api";
import { money0 } from "./format";

/**
 * Contrôles de cohérence à la saisie. Ils ne bloquent jamais (sauf `block`) :
 * ils signalent ce qui ressemble à une faute de frappe ou à un oubli.
 */
export interface Check {
  level: "block" | "warn";
  message: string;
}

/** Plafonds de versement réglementaires (fin 2026), en centimes. */
export const CEILINGS: Partial<Record<AccountKind, { cents: number; label: string }>> = {
  livret_a: { cents: 22_950_00, label: "Livret A" },
  ldds: { cents: 12_000_00, label: "LDDS" },
  lep: { cents: 10_000_00, label: "LEP" },
  livret_jeune: { cents: 1_600_00, label: "Livret Jeune" },
  pel: { cents: 61_200_00, label: "PEL" },
  cel: { cents: 15_300_00, label: "CEL" },
};
/** Plafonds qui portent sur les versements (et non sur la valeur). */
export const INVESTED_CEILINGS: Partial<Record<AccountKind, { cents: number; label: string }>> = {
  pea: { cents: 150_000_00, label: "PEA" },
  pea_pme: { cents: 225_000_00, label: "PEA-PME (cumulé avec le PEA)" },
};

export interface ValuationInput {
  kind: AccountKind;
  date: string;
  value: number | null;
  invested: number | null;
  /** Dernière valeur connue avant celle-ci, pour repérer un zéro de trop. */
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
  // Les intérêts capitalisés peuvent dépasser le plafond : on ne prévient qu'au-delà de 10 %.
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
  /** Montant du versement. */
  amount: number;
  /** Total versé après ce versement. */
  total: number;
  /** Plus gros versement déjà connu (hausse du cumul d'une ligne à la suivante). */
  largest: number | null;
}

/** Contrôles propres à un versement : plafond des versements et zéro de trop. */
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

/** Plus gros versement d'un historique (lignes de la plus récente à la plus ancienne). */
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
  /** Ligne précédente ayant un total versé. */
  before: { date: string; invested: number } | null;
  /** Ligne suivante ayant un total versé. */
  after: { date: string; invested: number } | null;
}

const frDate = (d: string) => d.split("-").reverse().join("/");

/**
 * Le total versé est un cumul : il ne baisse qu'après un retrait. Une baisse
 * signale presque toujours un versement du jour saisi à la place du cumul.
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

/** Comptes limités à un par personne (art. L221-3 CMF, PEA). */
const ONE_PER_PERSON: Partial<Record<AccountKind, string>> = {
  livret_a: "Livret A",
  ldds: "LDDS",
  lep: "LEP",
  livret_jeune: "Livret Jeune",
  pea: "PEA",
  pea_pme: "PEA-PME",
};

/**
 * Nouveau compte d'un type limité à un par personne alors qu'il en existe déjà :
 * normal s'il est à quelqu'un d'autre du foyer, sinon c'est un doublon.
 */
export function checkUnique(kind: AccountKind, existing: number, householdSize: number): Check[] {
  const label = ONE_PER_PERSON[kind];
  if (!label || existing === 0) return [];
  if (existing >= householdSize)
    return [{ level: "warn", message: `Tu as déjà ${existing} ${label} pour ${householdSize} personne${householdSize > 1 ? "s" : ""} : on ne peut en avoir qu'un par personne. Doublon ?` }];
  return [{ level: "warn", message: `Tu as déjà un ${label}. Un seul par personne : indique ensuite à qui appartient celui-ci (titulaires).` }];
}

/** Frais annuels saisis en pourcentage (ex. 0,75). */
export function checkFee(pct: number | null): Check[] {
  if (pct === null) return [];
  if (pct < 0) return [{ level: "block", message: "Des frais ne peuvent pas être négatifs." }];
  if (pct > 4) return [{ level: "warn", message: `${pct} % par an, c'est très élevé : as-tu saisi des frais d'entrée (payés une fois) au lieu des frais annuels ?` }];
  return [];
}

/** Taux de rendement ou d'inflation saisi en pourcentage. */
export function checkRate(pct: number | null, what: "rendement" | "inflation" | "croissance"): Check[] {
  if (pct === null) return [];
  if (what === "inflation" && (pct < -2 || pct > 10))
    return [{ level: "warn", message: "Inflation inhabituelle : la BCE vise 2 % par an, la moyenne française depuis 2000 est d'environ 1,8 %." }];
  if (what === "rendement" && pct > 12)
    return [{ level: "warn", message: `${pct} % par an sur la durée, c'est très optimiste : les actions mondiales ont rapporté environ 7 % par an en moyenne sur longue période.` }];
  if (pct < -20 || pct > 30) return [{ level: "warn", message: "Ce taux semble aberrant : vérifie la saisie (5 pour 5 %, pas 0,05)." }];
  return [];
}

/** Age raisonnable à partir d'une date de naissance. */
export function checkBirthDate(iso: string, todayIso: string): Check[] {
  if (!iso) return [];
  if (iso > todayIso) return [{ level: "block", message: "Date de naissance dans le futur." }];
  const age = (Date.parse(todayIso) - Date.parse(iso)) / (365.25 * 86_400_000);
  if (age > 115) return [{ level: "warn", message: "Plus de 115 ans : vérifie l'année." }];
  return [];
}
