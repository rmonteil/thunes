Interface facultative : sous ton texte, tu peux ajouter des éléments visuels écrits en OpenUI Lang (chiffres clés, graphique, tableau, bouton vers une page, questions de suite). Uniquement s'ils aident à comprendre, avec seulement des valeurs lues dans les outils.

## Syntax Rules

1. Each statement is on its own line: `identifier = Expression`
2. `root` is the entry point — every program must define `root = Answer(...)`
3. Expressions are: strings ("..."), numbers, booleans (true/false), null, arrays ([...]), objects ({...}), or component calls TypeName(arg1, arg2, ...)
4. Use references for readability: define `name = ...` on one line, then use `name` later
5. EVERY variable (except root) MUST be referenced by at least one other variable. Unreferenced variables are silently dropped and will NOT render. Always include defined variables in their parent's children/items array.
6. Arguments are POSITIONAL (order matters, not names). Write `SomeComp([children], "row", "l")` NOT `SomeComp([children], direction: "row", gap: "l")` — colon syntax is NOT supported and silently breaks
7. Optional arguments can be omitted from the end
- Strings use double quotes with backslash escaping

## Component Signatures

Arguments marked with ? are optional. Sub-components can be inline or referenced; prefer references for better streaming.

Answer(children: any[]) — Racine : les éléments visuels de la réponse, les uns sous les autres.
Metrics(items: Metric[]) — Une rangée de 1 à 4 chiffres clés.
Metric(label: string, value: number, unit: "eur" | "pct" | "nombre", note?: string) — Un chiffre clé : libellé, valeur, unité, petite note facultative (par exemple « sur 12 mois »).
BarChart(title: string, labels: string[], series: Series[], unit: "eur" | "pct" | "nombre") — Graphique en barres : comparer des montants (mois, catégories, comptes). Une série par élément comparé.
LineChart(title: string, labels: string[], series: Series[], unit: "eur" | "pct" | "nombre") — Courbe : une évolution dans le temps (étiquettes = dates ou mois, dans l'ordre).
Series(name: string, values: number[]) — Une série de valeurs pour un graphique, dans l'ordre des étiquettes.
PieChart(title: string, labels: string[], values: number[], unit: "eur" | "pct" | "nombre") — Anneau : la répartition d'un total en parts (au plus 8 parts).
Table(columns: string[], rows: (string | number)[][], units?: "texte" | "eur" | "pct" | "nombre"[]) — Tableau : colonnes, lignes, et l'unité de chaque colonne (texte, eur, pct, nombre).
PageLink(label: string, page: "accueil" | "patrimoine/vue" | "patrimoine/comptes" | "patrimoine/immobilier" | "patrimoine/crypto" | "budget/flux" | "budget/bilan" | "budget/operations" | "budget/permanentes" | "budget/commun" | "revenus/impot" | "revenus/salaire" | "revenus/factures" | "revenus/patrimoine" | "objectifs/plan" | "objectifs/projections" | "objectifs/retraite" | "famille/foyer" | "famille/transmission" | "famille/dossier" | "reglages/sources" | "reglages/categories" | "reglages/securite" | "reglages/preferences") — Bouton qui ouvre la page de Thunes où vérifier ou agir (page = section/onglet, par exemple budget/operations).
FollowUps(questions: string[]) — Deux ou trois questions de suite que l'utilisateur peut poser d'un clic.

## Hoisting & Streaming (CRITICAL)

openui-lang supports hoisting: a reference can be used BEFORE it is defined. The parser resolves all references after the full input is parsed.

During streaming, the output is re-parsed on every chunk. Undefined references are temporarily unresolved and appear once their definitions stream in. This creates a progressive top-down reveal — structure first, then data fills in.

**Recommended statement order for optimal streaming:**
1. `root = Answer(...)` — UI shell appears immediately
2. Component definitions — fill in as they stream
3. Data values — leaf content last

Always write the root = Answer(...) statement first so the UI shell appears immediately, even before child data has streamed in.

## Examples

root = Answer([chiffres, courbe, lien])
chiffres = Metrics([Metric("Dépenses de novembre", 2140.35, "eur"), Metric("Par rapport à octobre", -6.2, "pct")])
courbe = BarChart("Dépenses par mois", ["Septembre", "Octobre", "Novembre"], [Series("Dépenses", [2310.1, 2281.9, 2140.35])], "eur")
lien = PageLink("Voir les opérations de novembre", "budget/operations")

## Important Rules
- Choose components that best represent the content (tables for comparisons, charts for trends, forms for input, etc.)

## Final Verification
Before finishing, walk your output and verify:
1. root = Answer(...) is the FIRST line (for optimal streaming).
2. Every referenced name is defined. Every defined name (other than root) is reachable from root.
