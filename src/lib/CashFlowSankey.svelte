<script lang="ts">
  // Budget › Bilan du mois › "Où va ton argent": income on the left, spending and
  // savings on the right (engine `thunes_core::cash_flow`, same figures as the recap).
  // Clicking a flow opens the matching transactions; amounts go through money0
  // (masked in discreet mode), the "sur 100 €" sentence holds proportions only.
  import { viewport } from "./viewport.svelte";
  import { api, errorMessage, type CashFlow, type CashFlowNode, type Scope } from "./api";
  import Chart from "./Chart.svelte";
  import Help from "./Help.svelte";
  import Seg from "./Seg.svelte";
  import { RECAP_HELP } from "./help";
  import { keyLabel } from "./financeLabels";
  import { date, money0 } from "./format";
  import { openOperations } from "./nav.svelte";
  import { cssVar } from "./theme.svelte";

  let { scope, month, version = 0 }: { scope: Scope; month: string; version?: number } = $props();

  type Period = "month" | "year";
  let period = $state<Period>("month");
  let cf = $state<CashFlow | null>(null);
  let error = $state("");

  $effect(() => {
    const p = period;
    const m = month;
    void [JSON.stringify(scope), version];
    let stale = false;
    api
      .cashFlow(scope, m, p === "year")
      .then((x) => {
        if (stale) return;
        cf = x;
        error = "";
      })
      .catch((e) => {
        if (!stale) error = errorMessage(e);
      });
    return () => {
      stale = true;
    };
  });

  const year = $derived(month.slice(0, 4));
  const monthName = $derived(new Date(month + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long" }));
  const options = $derived([
    { value: "month" as Period, label: monthName.charAt(0).toUpperCase() + monthName.slice(1) },
    { value: "year" as Period, label: `Année ${year}` },
  ]);

  const CENTER = "mid";
  const hasExtra = $derived(!!cf?.nodes.some((n) => n.kind === "withdrawn" || n.kind === "deficit"));
  /** Contributions in the middle node: it is no longer « Revenus » (the Revenus tile above doesn't count them). */
  const hasContrib = $derived(!!cf?.nodes.some((n) => n.kind === "from_co_holders"));
  const centerLabel = $derived(hasExtra ? "Ton argent" : hasContrib ? "Revenus et apports" : "Revenus");

  function label(n: CashFlowNode): string {
    switch (n.kind) {
      case "category":
        return n.keys[0] === "depense:credit_immo" && cf?.nodes.some((x) => x.kind === "loan_principal")
          ? "Intérêts et assurance du crédit"
          : n.keys[0] === "revenu:autre"
            ? "Autres revenus"
            : keyLabel(n.keys[0]);
      case "other_income":
        return "Autres revenus";
      case "loan_principal":
        return "Capital de crédit remboursé";
      case "from_co_holders":
        // Whole household: only money from members' accounts Thunes doesn't follow.
        return scope.persons.length && !cf?.own_contributions ? "Apports du foyer" : "Venus de comptes non suivis";
      case "to_co_holders":
        return "Part des co-titulaires";
      case "other_expenses":
        return "Autres dépenses";
      case "savings":
        return "Épargne et placements";
      case "withdrawn":
        return "Retiré de l'épargne";
      case "left":
        return "Reste sur tes comptes";
      case "deficit":
        return "Puisé dans tes comptes";
    }
  }
  function color(n: CashFlowNode): string {
    if (n.kind === "savings" || n.kind === "withdrawn" || n.kind === "loan_principal") return cssVar("var(--series-1)");
    if (n.kind === "from_co_holders" || n.kind === "to_co_holders") return cssVar("var(--series-6)");
    if (n.kind === "left") return cssVar("var(--series-8)");
    if (n.kind === "deficit") return cssVar("var(--bad)");
    return cssVar(n.side === "in" ? "var(--series-3)" : "var(--series-2)");
  }
  const id = (i: number) => `n${i}`;
  const unclassified = $derived(cf ? cf.nodes.reduce((a, n) => a + n.unclassified_cents, 0) : 0);
  const total = $derived(cf ? cf.nodes.filter((n) => n.side === "in").reduce((a, n) => a + n.amount_cents, 0) : 0);
  const nameOf = (name: string): string => {
    if (name === CENTER) return centerLabel;
    const i = Number(name.slice(1));
    return cf?.nodes[i] ? label(cf.nodes[i]) : name;
  };
  const amountOf = (name: string): number => {
    if (name === CENTER) return total;
    return cf?.nodes[Number(name.slice(1))]?.amount_cents ?? 0;
  };
  /** One line under the amount, for the flows that need it. */
  const noteOf = (name: string): string => {
    const n = name === CENTER ? null : cf?.nodes[Number(name.slice(1))];
    if (!n) return "";
    if (n.unclassified_cents > 0) return `<br/>dont ${money0(n.unclassified_cents)} pas encore classés`;
    if (n.kind === "loan_principal") return "<br/>La part de tes mensualités qui rembourse le capital : elle reste dans ton patrimoine.";
    if (n.kind === "from_co_holders") return "<br/>Ce que les autres membres du foyer ont versé sur tes comptes (virement sur le compte commun…), ou ton argent venu d’un compte que Thunes ne suit pas, et leur part des salaires versés sur un compte commun : ni un revenu, ni une dépense.";
    if (n.kind === "to_co_holders") return "<br/>Ce que tu as versé sur vos comptes communs revient en partie aux autres titulaires.";
    return "";
  };
  const share = (cents: number) => (total > 0 ? ` · ${Math.round((cents / total) * 100)} %` : "");

  const option = $derived.by(() => {
    if (!cf) return {};
    const text = cssVar("var(--text-primary)");
    const muted = cssVar("var(--text-secondary)");
    const data = [
      ...cf.nodes.map((n, i) => ({
        name: id(i),
        itemStyle: { color: color(n) },
        label: { position: n.side === "in" ? "left" : "right" },
      })),
      { name: CENTER, itemStyle: { color: cssVar("var(--text-muted)") }, label: { position: "top" } },
    ];
    const links = cf.nodes.map((n, i) =>
      n.side === "in" ? { source: id(i), target: CENTER, value: n.amount_cents / 100 } : { source: CENTER, target: id(i), value: n.amount_cents / 100 },
    );
    return {
      tooltip: {
        trigger: "item",
        formatter: (p: { dataType: string; name: string; data: { source?: string; target?: string } }) => {
          if (p.dataType === "edge") {
            const end = p.data.source === CENTER ? p.data.target! : p.data.source!;
            return `${nameOf(p.data.source!)} → ${nameOf(p.data.target!)}<br/><b>${money0(amountOf(end))}</b>${share(amountOf(end))}`;
          }
          return `${nameOf(p.name)}<br/><b>${money0(amountOf(p.name))}</b>${share(amountOf(p.name))}${noteOf(p.name)}`;
        },
      },
      aria: { enabled: true, label: { description: cf.per_hundred ?? "Répartition des revenus et des dépenses." } },
      series: [
        {
          type: "sankey",
          // Phone: narrower margins, name and amount on two lines, long names cut.
          left: viewport.phone ? 112 : 250,
          right: viewport.phone ? 118 : 260,
          top: 34,
          bottom: 8,
          nodeWidth: 12,
          nodeGap: viewport.phone ? 22 : 16,
          layoutIterations: 0,
          draggable: false,
          emphasis: { focus: "adjacency" },
          label: {
            color: text,
            fontSize: 12,
            formatter: (p: { name: string }) => `{n|${nameOf(p.name)}}${viewport.phone ? "\n" : "  "}{a|${money0(amountOf(p.name))}${share(amountOf(p.name))}}`,
            ...(viewport.phone ? { width: 106, overflow: "truncate" } : {}),
            rich: { n: { color: text, fontSize: 12, lineHeight: 14 }, a: { color: muted, fontSize: 11, lineHeight: 14 } },
          },
          lineStyle: { color: "gradient", opacity: 0.35, curveness: 0.5 },
          data,
          links,
        },
      ],
    };
  });

  function open(name: string) {
    if (!cf) return;
    const range = { from: cf.from, to: cf.to };
    if (name === CENTER) return openOperations(range);
    const n = cf.nodes[Number(name.slice(1))];
    if (!n || n.kind === "left" || n.kind === "deficit") return;
    if (n.kind === "from_co_holders") return openOperations({ ...range, category: n.keys[0] });
    if (n.kind === "to_co_holders") return openOperations({ ...range, category: "interne" });
    if (n.keys.length === 1) openOperations({ ...range, category: n.keys[0] });
    else openOperations(range);
  }
  function onClick(p: { dataType?: string; name: string; data?: { source?: string; target?: string } }) {
    if (p.dataType === "edge" && p.data) open(p.data.source === CENTER ? p.data.target! : p.data.source!);
    else open(p.name);
  }

  // Phone: labels on two lines need more room between the nodes.
  const height = $derived(`${Math.max(260, Math.min(viewport.phone ? 620 : 460, 80 + (cf?.nodes.filter((n) => n.side === "out").length ?? 0) * (viewport.phone ? 46 : 40)))}px`);
</script>

<section class="card">
  <div class="card-head">
    <h3>Où va ton argent <Help entry={RECAP_HELP.flow} /></h3>
    <Seg {options} bind:value={period} label="Période" small />
  </div>
  {#if error}
    <p class="error">{error}</p>
  {:else if cf && cf.nodes.length === 0}
    <p class="muted small">Aucune opération sur cette période.</p>
  {:else if cf}
    {#if cf.per_hundred}<p class="lead" data-discreet-off>{cf.per_hundred}</p>{/if}
    {#if period === "year"}<p class="muted small">Du {date(cf.from)} au {date(cf.to)}.</p>{/if}
    <Chart {option} {height} {onClick} />
    {#if unclassified > 0}
      <p class="muted small">Dont <b>{money0(unclassified)}</b> de rentrées pas encore classées, comptées dans « Autres revenus » : <button class="link" onclick={() => openOperations({ from: cf!.from, to: cf!.to, uncategorized: true })}>les classer</button>.</p>
    {/if}
    <p class="muted small">Clique sur un flux pour voir ses opérations.</p>
  {/if}
</section>

<style>
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .lead { margin: 8px 0 4px; font-size: 15px; }
  .muted { color: var(--text-secondary); margin: 4px 0; }
  .small { font-size: 13px; }
  .error { color: var(--bad); }
  .link { background: none; border: 0; padding: 0; color: var(--accent); cursor: pointer; font: inherit; text-decoration: underline; }
</style>
