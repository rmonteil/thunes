<script lang="ts">
  // A property's loan in its record: where each instalment goes, what is already paid,
  // what the loan costs, and the full amortisation schedule.
  import { api, errorMessage, type LoanMonth, type LoanSummary, type PrepaySimulation } from "./api";
  import Help from "./Help.svelte";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme.svelte";
  import { date, money, money0, parseAmount, percent } from "./format";
  import { personById } from "./scope.svelte";
  import { LOAN_KIND_LABELS } from "./loans";
  import { PROPERTY_HELP } from "./help";
  const IRA = PROPERTY_HELP.ira;
  import SheetSection from "./SheetSection.svelte";
  const SPLIT = {
    title: "Où part ton échéance",
    text: "Chaque mois, une partie de l'échéance rembourse le capital : elle reste dans ton patrimoine (le restant dû baisse d'autant). Le reste paie les intérêts et l'assurance : ce sont des coûts, comptés comme dépenses dans ton budget. En début de prêt, les intérêts pèsent plus lourd ; la part du capital grandit à chaque échéance.",
  };

  let { loans, month, onEdit, accountId }: { loans: LoanSummary[]; month: LoanMonth; onEdit: () => void; accountId: number } = $props();

  // "Et si je remboursais ?" (what if I repaid early?): same engine as the record, nothing is saved.
  let simAmount = $state("");
  let simKeep = $state(true);
  let simLoan = $state(0);
  let sim = $state<PrepaySimulation | null>(null);
  let simError = $state("");
  let simTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const a = parseAmount(simAmount);
    const keep = simKeep;
    const idx = simLoan;
    clearTimeout(simTimer);
    if (!a) return void (sim = null);
    simTimer = setTimeout(() => {
      api.loanPrepaySimulation(accountId, idx, a, keep).then((r) => { sim = r; simError = ""; }).catch((e) => (simError = errorMessage(e)));
    }, 250);
  });
  const monthsBetween = (a: string, b: string) => {
    const [ya, ma] = a.split("-").map(Number);
    const [yb, mb] = b.split("-").map(Number);
    return (yb - ya) * 12 + (mb - ma);
  };
  const lemoine = $derived(loans.find((l) => (l.insurance_initial_rate_pct ?? 0) > 0.25 && l.remaining_cents > 0));

  const sum = (f: (l: LoanSummary) => number) => loans.reduce((s, l) => s + f(l), 0);
  const amount = $derived(sum((l) => l.amount_cents));
  const remaining = $derived(sum((l) => l.remaining_cents));
  const total = $derived(month.principal_cents + month.interest_cents + month.insurance_cents);
  const cost = $derived(month.interest_cents + month.insurance_cents);
  const paid = $derived({
    principal: sum((l) => l.paid_principal_cents),
    interest: sum((l) => l.paid_interest_cents),
    insurance: sum((l) => l.paid_insurance_cents),
  });
  const totalCost = $derived(sum((l) => l.total_cost_cents));
  const end = $derived(loans.map((l) => l.end_date).sort().at(-1) ?? "");
  const fromBank = $derived(loans.every((l) => l.from_bank));
  const anyInsurance = $derived(loans.some((l) => l.total_insurance_cents > 0));

  // Death cover per person, all loans combined.
  const coverage = $derived.by(() => {
    const by = new Map<number | null, number>();
    for (const l of loans) for (const c of l.coverage) by.set(c.person_id, (by.get(c.person_id) ?? 0) + c.covered_cents);
    return [...by.entries()].filter(([, c]) => c > 0);
  });

  const byYear = $derived.by(() => {
    const m = new Map<number, { principal: number; interest: number; insurance: number; prepaid: number; remaining: number }>();
    for (const l of loans)
      for (const y of l.by_year) {
        const e = m.get(y.year) ?? { principal: 0, interest: 0, insurance: 0, prepaid: 0, remaining: 0 };
        e.principal += y.principal_cents;
        e.interest += y.interest_cents;
        e.insurance += y.insurance_cents;
        e.prepaid += y.prepaid_cents;
        e.remaining += y.remaining_cents;
        m.set(y.year, e);
      }
    return [...m.entries()].sort((a, b) => a[0] - b[0]);
  });
  const thisYear = new Date().getFullYear();

  const colors = $derived({ principal: cssVar("var(--series-6)"), interest: cssVar("var(--series-2)"), insurance: cssVar("var(--series-4)") });
  const option = $derived.by(() => {
    const years = byYear.map(([y]) => String(y));
    const bar = (name: string, color: string, data: number[]) => ({ name, type: "bar", stack: "e", barMaxWidth: 14, itemStyle: { color }, data });
    return {
      animation: false,
      grid: { left: 4, right: 4, top: 8, bottom: 20, containLabel: false },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        valueFormatter: (v: number) => money0(v * 100),
      },
      xAxis: { type: "category", data: years, axisLabel: { color: cssVar("var(--text-muted)"), fontSize: 11 }, axisLine: { show: false }, axisTick: { show: false } },
      yAxis: { type: "value", show: false },
      series: [
        bar("Capital", colors.principal, byYear.map(([, e]) => Math.max(0, e.principal) / 100)),
        bar("Intérêts", colors.interest, byYear.map(([, e]) => e.interest / 100)),
        ...(anyInsurance ? [bar("Assurance", colors.insurance, byYear.map(([, e]) => e.insurance / 100))] : []),
      ],
    };
  });

  let openYear = $state<number | null>(null);
  const rowsOf = (year: number) =>
    loans.flatMap((l) => l.rows.filter((r) => r.date.startsWith(String(year))).map((r) => ({ ...r, loan: l.label }))).sort((a, b) => a.date.localeCompare(b.date));
  const who = (id: number | null) => (id === null ? "l'emprunteur" : (personById(id)?.name ?? "?"));
  const pct = (x: number) => (total > 0 ? `${(x / total) * 100}%` : "0");
</script>

<SheetSection title={`Crédit${loans.length > 1 ? ` · ${loans.length} prêts` : ""}`}>
  <div class="kv"><span>Capital restant dû (bien entier)</span><b class="num">{money0(remaining)}</b></div>
  <div class="bar"><div style:width={`${Math.max(0, Math.min(1, 1 - remaining / Math.max(1, amount))) * 100}%`}></div></div>
  <div class="kv sub"><span>Remboursé</span><span class="num">{percent(Math.max(0, 1 - remaining / Math.max(1, amount))).replace("+", "")} · fin {end ? date(end) : "—"}</span></div>

  {#if total > 0}
    <div class="split" role="img" aria-label="Répartition de l'échéance du mois">
      <i style:width={pct(month.principal_cents)} style:background="var(--series-6)"></i>
      <i style:width={pct(month.interest_cents)} style:background="var(--series-2)"></i>
      <i style:width={pct(month.insurance_cents)} style:background="var(--series-4)"></i>
    </div>
    <div class="legend">
      <span><b class="dot" style:background="var(--series-6)"></b>Capital {money(month.principal_cents)}</span>
      <span><b class="dot" style:background="var(--series-2)"></b>Intérêts {money(month.interest_cents)}</span>
      {#if month.insurance_cents}<span><b class="dot" style:background="var(--series-4)"></b>Assurance {money(month.insurance_cents)}</span>{/if}
    </div>
    <p class="explain">
      Ce mois-ci : <b>{money0(total)}</b> prélevés, dont <b>{money0(month.principal_cents)}</b> de capital remboursé et <b>{money0(cost)}</b> de coûts. <Help entry={SPLIT} />
    </p>
  {/if}
</SheetSection>

<SheetSection title="Coût et assurance" id="loan-cost" collapsible open={false} summary={`coût total ${money0(totalCost)}`}>

  <div class="kv sub"><span>Déjà payé : capital</span><span class="num">{money0(paid.principal)}</span></div>
  <div class="kv sub"><span>Déjà payé : intérêts</span><span class="num">{money0(paid.interest)}</span></div>
  {#if paid.insurance}<div class="kv sub"><span>Déjà payé : assurance</span><span class="num">{money0(paid.insurance)}</span></div>{/if}
  <div class="kv"><span>Coût total du crédit</span><b class="num">{money0(totalCost)}</b></div>
  <p class="muted small">Intérêts, assurance et frais sur toute la durée{loans.length === 1 && loans[0].taeg !== null ? ` · TAEG ${loans[0].taeg.toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %` : ""}.
    {#if loans.some((l) => l.taeg !== null)}<Help topic="glossary.taeg" />{/if}</p>

  {#if loans.length > 1}
    {#each loans as l (l.index)}
      <div class="kv sub">
        <span>{l.label || LOAN_KIND_LABELS[l.kind]} · {l.rate_pct.toLocaleString("fr-FR")} %{l.taeg !== null ? ` (TAEG ${l.taeg.toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %)` : ""}</span>
        <span class="num">{money0(l.remaining_cents)} · {money0(l.month.principal_cents + l.month.interest_cents + l.month.insurance_cents)}/mois</span>
      </div>
    {/each}
  {/if}

  {#each coverage as [id, c]}
    <p class="muted small">En cas de décès de {who(id)}, l'assurance rembourserait {money0(c)} aujourd'hui.
      {#if remaining - c > 100}Les {money0(remaining - c)} restants{loans.some((l) => l.kind === "ptz" && !l.coverage.length) ? " (dont le PTZ, sans assurance)" : ""} resteraient à rembourser.{/if}</p>
  {/each}
  {#if lemoine}
    <p class="note small">Ton assurance est calculée sur le capital emprunté, à environ {lemoine.insurance_initial_rate_pct!.toLocaleString("fr-FR", { maximumFractionDigits: 2 })} % par an.
      Depuis la loi Lemoine, tu peux en changer à tout moment, sans frais : une assurance individuelle sur le capital restant dû coûte souvent deux fois moins.
      Sans questionnaire de santé si la part assurée est sous 200 000 € et que le prêt finit avant tes 60 ans.</p>
  {/if}
</SheetSection>

{#if remaining > 0}
  <SheetSection title="Et si je remboursais une partie ?" id="loan-sim" collapsible open={false} summary="simulation">
      <div class="sim-form">
        {#if loans.length > 1}
          <label class="field"><span>Prêt</span>
            <select class="input" bind:value={simLoan}>{#each loans as l (l.index)}<option value={l.index}>{l.label || LOAN_KIND_LABELS[l.kind]}</option>{/each}</select></label>
        {/if}
        <label class="field"><span>Montant remboursé</span><input class="input num" bind:value={simAmount} placeholder="ex. 10 000" inputmode="decimal" /></label>
        <label class="field"><span>Effet</span>
          <select class="input" bind:value={simKeep}><option value={true}>même mensualité, fin plus tôt</option><option value={false}>même durée, mensualité plus basse</option></select></label>
      </div>
      {#if sim}
        {@const saved = sim.interest_saved_cents + sim.insurance_saved_cents}
        <p class="small">
          Tu économiserais <b>{money0(saved)}</b> d'intérêts{sim.insurance_saved_cents ? " et d'assurance" : ""}
          {#if simKeep}et finirais en <b>{date(sim.new_end_date)}</b>{#if monthsBetween(sim.new_end_date, sim.end_date) > 0} ({monthsBetween(sim.new_end_date, sim.end_date)} mois plus tôt){/if}.
          {:else}; ta mensualité passerait de {money0(sim.payment_cents)} à <b>{money0(sim.new_payment_cents)}</b>.{/if}
          {#if sim.penalty_cents}La banque peut facturer jusqu'à {money0(sim.penalty_cents)} d'indemnités <Help entry={IRA} />.{/if}
        </p>
        <p class="muted small">Garde d'abord ton épargne de précaution. Rembourser rapporte l'équivalent du taux du prêt ({loans[simLoan]?.rate_pct.toLocaleString("fr-FR")} %) sans risque ; un placement peut rapporter plus, avec du risque.</p>
      {/if}
      {#if simError}<p class="error small">{simError}</p>{/if}
  </SheetSection>
{/if}

<SheetSection title="Échéancier" id="loan-schedule" collapsible open={false} summary={`fin ${end ? date(end) : "—"} · ${fromBank ? "tableau de ta banque" : "calculé d'après le prêt"}`}>
  {#if byYear.length > 1}
    <Chart {option} height="120px" />
  {/if}

  <p class="muted small">
    {#if fromBank}
      Échéances reprises du tableau d'amortissement de ta banque.
    {:else}
      Échéances calculées à partir des caractéristiques du prêt.
      <button class="linklike" onclick={onEdit}>Importer le tableau de ta banque</button> pour coller au centime près.
    {/if}
  </p>

  {#if byYear.length}
    <table class="amort">
      <thead><tr><th>Année</th><th>Capital</th><th>Intérêts</th>{#if anyInsurance}<th>Assur.</th>{/if}<th>Restant dû</th></tr></thead>
      <tbody>
        {#each byYear as [y, e] (y)}
          <tr class:current={y === thisYear} class="year" onclick={() => (openYear = openYear === y ? null : y)}>
            <td>{openYear === y ? "▾" : "▸"} {y}</td>
            <td class="num">{money0(e.principal + e.prepaid)}</td>
            <td class="num">{money0(e.interest)}</td>
            {#if anyInsurance}<td class="num">{money0(e.insurance)}</td>{/if}
            <td class="num">{money0(e.remaining)}</td>
          </tr>
          {#if openYear === y}
            {#each rowsOf(y) as r, i (i)}
              <tr class="month">
                <td>{date(r.date)}{loans.length > 1 && r.loan ? ` · ${r.loan}` : ""}</td>
                <td class="num">{money(r.principal_cents)}{r.prepaid_cents ? ` + ${money0(r.prepaid_cents)}` : ""}</td>
                <td class="num">{money(r.interest_cents)}</td>
                {#if anyInsurance}<td class="num">{money(r.insurance_cents)}</td>{/if}
                <td class="num">{money(r.remaining_cents)}</td>
              </tr>
            {/each}
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
</SheetSection>

<style>
  .note { padding: 8px 10px; background: var(--surface-2); border-radius: 8px; margin: 0; }
  .sim-form { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(160px, 100%), 1fr)); gap: 8px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .kv { display: flex; justify-content: space-between; gap: 12px; align-items: baseline; }
  .kv.sub { color: var(--text-secondary); font-size: 13px; }
  .bar { height: 6px; border-radius: 3px; background: var(--surface-3); overflow: hidden; }
  .bar > div { height: 100%; background: var(--series-6); }
  .split { display: flex; height: 10px; border-radius: 5px; overflow: hidden; margin-top: 6px; background: var(--surface-3); }
  .split i { display: block; height: 100%; }
  .legend { display: flex; gap: 14px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); }
  .dot { display: inline-block; width: 8px; height: 8px; border-radius: 50%; margin-right: 5px; }
  .explain { font-size: 13px; line-height: 1.5; color: var(--text-secondary); margin: 2px 0 6px; }
  .explain b { color: var(--text-primary); font-weight: 600; }
  .small { font-size: 12px; }
  .linklike { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; text-align: left; font: inherit; }
  .amort { width: 100%; border-collapse: collapse; font-size: 12px; }
  .amort th { text-align: right; color: var(--text-muted); font-weight: normal; padding-bottom: 4px; }
  .amort th:first-child, .amort td:first-child { text-align: left; }
  .amort td { padding: 3px 0; }
  .amort td.num { text-align: right; }
  .amort tr.year { cursor: pointer; border-top: 1px solid var(--border); }
  .amort tr.current td { font-weight: 600; }
  .amort tr.month td { color: var(--text-secondary); font-size: 12px; }
  p { margin: 0; }
</style>
