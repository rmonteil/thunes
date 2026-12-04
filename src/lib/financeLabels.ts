import type { ExpenseKind, Frequency, IncomeKind, OpCategory } from "./api";

export const INCOME_LABELS: Record<IncomeKind, string> = {
  salaire: "Salaire net versé",
  prime: "Prime",
  treizieme_mois: "13e mois",
  interessement: "Intéressement / participation",
  independant: "Revenu d'indépendant",
  loyers: "Loyers perçus",
  dividendes: "Dividendes, intérêts",
  pension: "Pension, retraite",
  allocations: "Allocations, aides",
  autre: "Autre revenu",
};

export const EXPENSE_LABELS: Record<ExpenseKind, string> = {
  logement: "Loyer, charges",
  credit_immo: "Crédit immobilier",
  credit_conso: "Crédit conso, auto",
  impots: "Impôts",
  urssaf: "Cotisations URSSAF",
  assurances: "Assurances, mutuelle",
  energie: "Énergie, eau",
  telecom: "Internet, téléphone",
  transport: "Transport, carburant",
  alimentation: "Courses",
  enfants: "Enfants, garde",
  sante: "Santé",
  abonnements: "Abonnements",
  shopping: "Shopping",
  restaurants: "Restaurants",
  loisirs: "Loisirs, sorties",
  vacances: "Vacances",
  dons: "Dons",
  autre: "Autres dépenses",
};

/** Dépenses contraintes par défaut (miroir de ExpenseKind::is_essential côté Rust). */
export const ESSENTIAL: ExpenseKind[] = [
  "logement", "credit_immo", "credit_conso", "impots", "urssaf", "assurances", "energie", "telecom",
  "transport", "alimentation", "enfants", "sante",
];

export const FREQUENCY_LABELS: Record<Frequency, string> = {
  mensuel: "par mois",
  trimestriel: "par trimestre",
  annuel: "par an",
};

export function categoryLabel(c: OpCategory): string {
  switch (c.type) {
    case "revenu":
      return INCOME_LABELS[c.kind];
    case "depense":
      return EXPENSE_LABELS[c.kind];
    case "epargne":
      return "Épargne, placement";
    case "interne":
      return "Virement interne";
    default:
      return "Non catégorisé";
  }
}

/** Toutes les catégories proposées pour une règle, sous forme de valeur sérialisée. */
export const RULE_CHOICES: { value: string; label: string; category: OpCategory }[] = [
  ...(Object.keys(EXPENSE_LABELS) as ExpenseKind[]).map((kind) => ({
    value: `depense:${kind}`,
    label: EXPENSE_LABELS[kind],
    category: { type: "depense", kind } as OpCategory,
  })),
  ...(Object.keys(INCOME_LABELS) as IncomeKind[]).map((kind) => ({
    value: `revenu:${kind}`,
    label: `Revenu : ${INCOME_LABELS[kind]}`,
    category: { type: "revenu", kind } as OpCategory,
  })),
  { value: "epargne", label: "Épargne, placement", category: { type: "epargne" } },
  { value: "interne", label: "Virement interne (ignoré)", category: { type: "interne" } },
];

export const ruleValue = (c: OpCategory) => ("kind" in c ? `${c.type}:${c.kind}` : c.type);

export const newId = () => Math.random().toString(36).slice(2, 10);

/** Catégorie à partir de sa clé (« depense:logement », « epargne »…). */
export function keyToCategory(key: string): OpCategory {
  if (key.includes(":")) {
    const [type, kind] = key.split(":");
    return { type, kind } as OpCategory;
  }
  return { type: key } as OpCategory;
}
export const keyLabel = (key: string) => categoryLabel(keyToCategory(key));

/** Montant mensuel d'une ligne de budget, quelle que soit sa fréquence. */
export const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };
export const monthlyOf = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;
