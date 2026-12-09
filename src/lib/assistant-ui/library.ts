// Components the assistant may put in an answer (OpenUI Lang, MIT licence,
// rendered by @openuidev/svelte-lang entirely on this computer). The model
// only gets their signatures; it never writes HTML or code that runs.
// The prompt it receives is generated from this library and stored in
// crates/thunes-core/src/assistant/ui_prompt.md (see assistant-ui.test.ts).
import { createLibrary, defineComponent } from "@openuidev/svelte-lang";
import { z } from "zod/v4";
import { SECTIONS, SETTINGS } from "../pages";
import Answer from "./Answer.svelte";
import Metrics from "./Metrics.svelte";
import Metric from "./Metric.svelte";
import Series from "./Series.svelte";
import BarChart from "./BarChart.svelte";
import LineChart from "./LineChart.svelte";
import PieChart from "./PieChart.svelte";
import Table from "./Table.svelte";
import PageLink from "./PageLink.svelte";
import FollowUps from "./FollowUps.svelte";

/** Thunes pages an answer can open: "view/tab", from the site map. */
export const PAGES: Record<string, string> = Object.fromEntries(
  [...SECTIONS, SETTINGS].flatMap((s) =>
    s.subs.length ? s.subs.map((p) => [`${s.view}/${p.tab}`, `${s.label} › ${p.label}`]) : [[s.view, s.label]],
  ),
);
const pageIds = Object.keys(PAGES) as [string, ...string[]];

const unit = z.enum(["eur", "pct", "nombre"]).describe("eur = euros, pct = pourcentage (3.5 pour 3,5 %), nombre");

export const metricSchema = z.object({
  label: z.string(),
  value: z.number(),
  unit,
  note: z.string().optional(),
});
export const seriesSchema = z.object({ name: z.string(), values: z.array(z.number()) });
const MetricDef = defineComponent({
  name: "Metric",
  description: "Un chiffre clé : libellé, valeur, unité, petite note facultative (par exemple « sur 12 mois »).",
  props: metricSchema,
  component: Metric,
});
const SeriesDef = defineComponent({
  name: "Series",
  description: "Une série de valeurs pour un graphique, dans l'ordre des étiquettes.",
  props: seriesSchema,
  component: Series,
});

export const metricsSchema = z.object({ items: z.array(MetricDef.ref) });
const chartShape = {
  title: z.string(),
  labels: z.array(z.string()),
  series: z.array(SeriesDef.ref),
  unit,
};
// One schema object per component: the library finds a component by its
// schema, so two components sharing one would leave only the last one known.
export const chartSchema = z.object(chartShape);
export const lineChartSchema = z.object(chartShape);
export const pieSchema = z.object({
  title: z.string(),
  labels: z.array(z.string()),
  values: z.array(z.number()),
  unit,
});
export const tableSchema = z.object({
  columns: z.array(z.string()),
  rows: z.array(z.array(z.union([z.string(), z.number()]))),
  units: z.array(z.enum(["texte", "eur", "pct", "nombre"])).optional(),
});
export const pageLinkSchema = z.object({ label: z.string(), page: z.enum(pageIds) });
export const followUpsSchema = z.object({ questions: z.array(z.string()) });
export const answerSchema = z.object({ children: z.array(z.unknown()) });

export const library = createLibrary({
  root: "Answer",
  components: [
    defineComponent({
      name: "Answer",
      description: "Racine : les éléments visuels de la réponse, les uns sous les autres.",
      props: answerSchema,
      component: Answer,
    }),
    defineComponent({ name: "Metrics", description: "Une rangée de 1 à 4 chiffres clés.", props: metricsSchema, component: Metrics }),
    MetricDef,
    defineComponent({
      name: "BarChart",
      description: "Graphique en barres : comparer des montants (mois, catégories, comptes). Une série par élément comparé.",
      props: chartSchema,
      component: BarChart,
    }),
    defineComponent({
      name: "LineChart",
      description: "Courbe : une évolution dans le temps (étiquettes = dates ou mois, dans l'ordre).",
      props: lineChartSchema,
      component: LineChart,
    }),
    SeriesDef,
    defineComponent({
      name: "PieChart",
      description: "Anneau : la répartition d'un total en parts (au plus 8 parts).",
      props: pieSchema,
      component: PieChart,
    }),
    defineComponent({
      name: "Table",
      description: "Tableau : colonnes, lignes, et l'unité de chaque colonne (texte, eur, pct, nombre).",
      props: tableSchema,
      component: Table,
    }),
    defineComponent({
      name: "PageLink",
      description: "Bouton qui ouvre la page de Thunes où vérifier ou agir (page = section/onglet, par exemple budget/operations).",
      props: pageLinkSchema,
      component: PageLink,
    }),
    defineComponent({
      name: "FollowUps",
      description: "Deux ou trois questions de suite que l'utilisateur peut poser d'un clic.",
      props: followUpsSchema,
      component: FollowUps,
    }),
  ],
});

/** Instructions given to the model about this library (stored in the Rust core). */
export function uiPrompt(): string {
  return library.prompt({
    examples: [
      [
        "root = Answer([chiffres, courbe, lien])",
        'chiffres = Metrics([Metric("Dépenses de novembre", 2140.35, "eur"), Metric("Par rapport à octobre", -6.2, "pct")])',
        'courbe = BarChart("Dépenses par mois", ["Septembre", "Octobre", "Novembre"], [Series("Dépenses", [2310.1, 2281.9, 2140.35])], "eur")',
        'lien = PageLink("Voir les opérations de novembre", "budget/operations")',
      ].join("\n"),
    ],
    preamble:
      "Interface facultative : sous ton texte, tu peux ajouter des éléments visuels écrits en OpenUI Lang (chiffres clés, graphique, tableau, bouton vers une page, questions de suite). Uniquement s'ils aident à comprendre, avec seulement des valeurs lues dans les outils.",
  });
}
