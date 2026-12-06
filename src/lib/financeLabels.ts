import type { CategoryRule, ExpenseKind, Frequency, IncomeKind, MatchKind, OpCategory } from "./api";
import { money } from "./format";
import { customCats } from "./customCategories.svelte";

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

/** Les mêmes choix rangés par groupe, pour des `<optgroup>` (sans les catégories personnalisées). */
export const RULE_GROUPS: { label: string; choices: typeof RULE_CHOICES }[] = [
  { label: "Dépenses", choices: RULE_CHOICES.filter((c) => c.category.type === "depense") },
  { label: "Revenus", choices: RULE_CHOICES.filter((c) => c.category.type === "revenu") },
  { label: "Épargne et virements", choices: RULE_CHOICES.filter((c) => c.category.type !== "depense" && c.category.type !== "revenu") },
];

/** Préfixe des clés de catégories personnalisées (« perso:7 »), comme côté Rust. */
export const CUSTOM_PREFIX = "perso:";
export const customKey = (id: number) => `${CUSTOM_PREFIX}${id}`;
/** Identifiant de catégorie personnalisée d'une clé, ou null. */
export function keyToCustom(key: string): number | null {
  if (!key.startsWith(CUSTOM_PREFIX)) return null;
  const n = Number(key.slice(CUSTOM_PREFIX.length));
  return Number.isInteger(n) ? n : null;
}
const findCustom = (id: number) => customCats.list.find((c) => c.id === id);
/** Clé d'une catégorie, avec sa catégorie personnalisée éventuelle. */
export const refValue = (c: OpCategory, custom?: number | null) => (custom != null ? customKey(custom) : ruleValue(c));

/**
 * Catégories proposées par groupe, chaque catégorie personnalisée juste sous
 * sa catégorie parente (« Enfants, garde › Cantine »).
 */
export function ruleGroups(): { label: string; choices: typeof RULE_CHOICES }[] {
  const customs = customCats.list;
  if (!customs.length) return RULE_GROUPS;
  return RULE_GROUPS.map((g) => ({
    ...g,
    choices: g.choices.flatMap((c) => [
      c,
      ...customs
        .filter((x) => ruleValue(x.parent) === c.value)
        .sort((a, b) => a.name.localeCompare(b.name, "fr"))
        .map((x) => ({ value: customKey(x.id), label: `${c.label.replace(/^Revenu : /, "")} › ${x.name}`, category: x.parent })),
    ]),
  }));
}

/** Pour de l'argent reçu, les dépenses se lisent « remboursement d'une dépense » : c'est ainsi qu'on classe un remboursement. */
/** Groupes de catégories à proposer pour une opération de ce montant. */
export const groupsFor = (amountCents: number) =>
  amountCents > 0 ? ruleGroups().map((g) => (g.label === "Dépenses" ? { ...g, label: "Remboursement d'une dépense" } : g)) : ruleGroups();

/**
 * Motifs de règle proposés à partir des libellés d'opérations : un motif par
 * marchand (« CB CARREFOUR »), les opérations non classées d'abord, puis les plus fréquentes.
 */
export function patternSuggestions(ops: { label: string; category_key: string }[]) {
  const groups = new Map<string, { kind: MatchKind; count: number; unknown: number }>();
  for (const o of ops) {
    const s = suggestPattern(o.label);
    if (s.pattern.length < 3) continue;
    const g = groups.get(s.pattern) ?? { kind: s.kind, count: 0, unknown: 0 };
    g.count++;
    if (o.category_key === "inconnu") g.unknown++;
    groups.set(s.pattern, g);
  }
  return [...groups]
    .sort((a, b) => b[1].unknown - a[1].unknown || b[1].count - a[1].count || a[0].localeCompare(b[0], "fr"))
    .slice(0, 200)
    .map(([pattern, g]) => ({
      label: pattern,
      kind: g.kind,
      hint: g.unknown ? `${g.unknown} non classée${g.unknown > 1 ? "s" : ""}` : `${g.count} opération${g.count > 1 ? "s" : ""}`,
    }));
}

export const ruleValue = (c: OpCategory) => ("kind" in c ? `${c.type}:${c.kind}` : c.type);

export const newId = () => Math.random().toString(36).slice(2, 10);

/** Catégorie à partir de sa clé (« depense:logement », « epargne »…) ; une catégorie personnalisée donne son parent. */
export function keyToCategory(key: string): OpCategory {
  const custom = keyToCustom(key);
  if (custom !== null) return findCustom(custom)?.parent ?? { type: "inconnu" };
  if (key.includes(":")) {
    const [type, kind] = key.split(":");
    return { type, kind } as OpCategory;
  }
  return { type: key } as OpCategory;
}
export function keyLabel(key: string): string {
  if (key === "ventilee") return "Ventilée";
  const custom = keyToCustom(key);
  if (custom !== null) return findCustom(custom)?.name ?? "Catégorie supprimée";
  return categoryLabel(keyToCategory(key));
}
/** Libellé d'une catégorie avec sa catégorie personnalisée éventuelle. */
export const refLabel = (c: OpCategory, custom?: number | null) => keyLabel(refValue(c, custom));

/** Montant mensuel d'une ligne de budget, quelle que soit sa fréquence. */
export const PER_YEAR: Record<Frequency, number> = { mensuel: 12, trimestriel: 4, annuel: 1 };
export const monthlyOf = (l: { amount_cents: number; frequency: Frequency }) => (l.amount_cents * PER_YEAR[l.frequency]) / 12;

/** Comparaisons proposées dans l'éditeur de règles, dans l'ordre d'affichage. */
export const MATCH_KINDS: { value: MatchKind; label: string }[] = [
  { value: "contient", label: "contient" },
  { value: "commence_par", label: "commence par" },
  { value: "finit_par", label: "finit par" },
  { value: "egal", label: "est exactement" },
  { value: "mot_entier", label: "contient le mot" },
];
const kindLabel = (k: MatchKind | undefined) => MATCH_KINDS.find((m) => m.value === (k ?? "contient"))!.label;

/** Conditions d'une règle en une phrase : « Sorties dont le libellé commence par « CB » · de 5 à 20 € ». */
export function describeRule(r: CategoryRule, accountName: (id: number) => string = () => "un compte"): string {
  const parts: string[] = [];
  const who = r.sens === "debit" ? "Sorties" : r.sens === "credit" ? "Entrées" : "Opérations";
  parts.push(r.pattern.trim() ? `${who} dont le libellé ${kindLabel(r.kind)} « ${r.pattern.trim()} »` : who);
  if (r.except?.trim()) parts.push(`sauf « ${r.except.trim()} »`);
  const min = r.min_cents ?? null;
  const max = r.max_cents ?? null;
  if (min !== null && max !== null) parts.push(min === max ? `de ${money(min)} exactement` : `de ${money(min)} à ${money(max)}`);
  else if (min !== null) parts.push(`d'au moins ${money(min)}`);
  else if (max !== null) parts.push(`d'au plus ${money(max)}`);
  if (r.account_id != null) parts.push(`sur ${accountName(r.account_id)}`);
  return parts.join(" · ");
}

/**
 * Motif proposé pour une règle à partir d'un libellé : les premiers mots, jusqu'au
 * premier qui contient un chiffre (date, numéro de carte…). « CB CARREFOUR 12/11 »
 * → commence par « CB CARREFOUR ». À défaut, la plus longue suite de mots sans chiffre.
 */
export function suggestPattern(label: string): { pattern: string; kind: MatchKind } {
  const words = label.trim().toUpperCase().split(/\s+/).filter(Boolean);
  const runs: string[][] = [[]];
  for (const w of words) {
    if (/\d/.test(w)) runs.push([]);
    else runs[runs.length - 1].push(w);
  }
  const lead = runs[0].slice(0, 3).join(" ");
  if (lead.length >= 3) return { pattern: lead, kind: "commence_par" };
  const best = runs.map((r) => r.slice(0, 3).join(" ")).sort((a, b) => b.length - a.length)[0] ?? "";
  return { pattern: best || label.trim().toUpperCase(), kind: "contient" };
}
