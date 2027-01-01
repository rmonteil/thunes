<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  // Revenus et impôt › Revenus du patrimoine: livret interest (by fortnight), rents and
  // dividends. A single engine (thunes_core::passive); expenses and the
  // "possible" come from the indicators, as everywhere else.
  import { api, errorMessage, type PassiveReport, type PassiveSplit, type RateSource, type Scope } from "./api";
  import Seg from "./Seg.svelte";
  import Chart from "./Chart.svelte";
  import Help from "./Help.svelte";
  import { PASSIVE_HELP } from "./help";
  import { KIND_LABELS, date, money0, moneyCompact, shareOf } from "./format";
  import { go, openAccount, openBudgetEditor, openOperations } from "./nav.svelte";
  import type { Tab, View } from "./nav.svelte";
  import { cssVar } from "./theme.svelte";

  let { scope, version = 0 }: { scope: Scope; version?: number } = $props();

  let r = $state<PassiveReport | null>(null);
  const UPCOMING_KIND = { interest: "Intérêts", rent: "Loyer", dividend: "Dividende" } as const;
  /** Calendar of the next 12 months, grouped by month. */
  const upcomingByMonth = $derived.by(() => {
    const groups: { month: string; label: string; items: PassiveReport["upcoming"] }[] = [];
    for (const u of r?.upcoming ?? []) {
      const month = u.date.slice(0, 7);
      let g = groups.at(-1);
      if (!g || g.month !== month) {
        g = { month, label: new Date(u.date + "T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" }), items: [] };
        groups.push(g);
      }
      g.items.push(u);
    }
    return groups;
  });
  let error = $state("");
  type Mode = "mois" | "annees" | "projection";
  let mode = $state<Mode>("mois");

  async function load() {
    try {
      r = await api.passiveIncome(scope);
      error = "";
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    void [JSON.stringify(scope), version];
    load();
  });

  const pct = (x: number) => `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: 2 })} %`;
  const RATE_NOTE: Record<RateSource, string> = {
    reglemente: "taux réglementé",
    ouverture: "fixé à l'ouverture",
    saisi: "taux saisi",
    suppose: "taux supposé",
  };

  // ------------------------------------------------ chart

  const SERIES: [keyof PassiveSplit, string, string][] = [
    ["interest_cents", "Intérêts", "var(--series-1)"],
    ["rents_cents", "Loyers", "var(--series-3)"],
    ["dividends_cents", "Dividendes", "var(--series-5)"],
  ];
  const monthLabel = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "short", year: "2-digit" });
  const tooltip = () => ({
    backgroundColor: cssVar("var(--surface-2)"),
    borderColor: cssVar("var(--border)"),
    textStyle: { color: cssVar("var(--text-primary)") },
  });
  const axis = () => ({ axisLine: { lineStyle: { color: cssVar("var(--grid)") } }, axisLabel: { color: cssVar("var(--text-muted)") } });

  const rows = $derived.by(() => {
    if (!r) return [] as { label: string; split: PassiveSplit; estimated: boolean }[];
    if (mode === "mois") return r.months.map((m) => ({ label: monthLabel(m.month), split: m, estimated: false }));
    if (mode === "annees") return r.years.map((y) => ({ label: y.estimated ? `${y.year} (estimé)` : String(y.year), split: y, estimated: y.estimated }));
    return r.projection.map((y) => ({ label: String(y.year), split: y, estimated: true }));
  });
  /** Only the sources present appear in the legend. */
  const shown = $derived(SERIES.filter(([k]) => rows.some((x) => (x.split[k] as number) > 0)));
  const option = $derived.by(() => {
    const expenses = r && mode !== "mois" ? r.expenses_monthly_cents * 12 : r?.expenses_monthly_cents ?? 0;
    return {
      animation: false,
      legend: { top: 0, right: 0, textStyle: { color: cssVar("var(--text-secondary)") }, itemWidth: 10, itemHeight: 10 },
      grid: { left: 8, right: 8, top: 32, bottom: 4, containLabel: true },
      tooltip: { trigger: "axis", axisPointer: { type: "shadow" }, ...tooltip(), valueFormatter: (v: number) => money0(v * 100) },
      xAxis: { type: "category", data: rows.map((x) => x.label), ...axis(), axisTick: { show: false } },
      yAxis: {
        type: "value",
        axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) },
        splitLine: { lineStyle: { color: cssVar("var(--grid)") } },
      },
      series: shown.map(([k, name, color], i) => ({
        name,
        type: "bar",
        stack: "passif",
        barMaxWidth: mode === "mois" ? 18 : 36,
        itemStyle: { color: cssVar(color) },
        data: rows.map((x) => ({
          value: (x.split[k] as number) / 100,
          itemStyle: x.estimated ? { opacity: 0.55 } : undefined,
        })),
        // Marker: expenses (for the period) only if passive income gets close to them.
        ...(i === 0 && expenses > 0 && rows.some((x) => x.split.total_cents > expenses * 0.5)
          ? { markLine: { symbol: "none", silent: true, lineStyle: { color: cssVar("var(--text-muted)"), type: "dashed" }, label: { formatter: "Dépenses", color: cssVar("var(--text-muted)") }, data: [{ yAxis: expenses / 100 }] } }
          : {}),
      })),
    };
  });

  const goTip = (view: string | null, tab: string | null) => view && go(view as View, tab as Tab | null);
  const livretTotal = $derived(
    (r?.livrets ?? []).reduce(
      (a, l) => ({ balance: a.balance + l.balance_cents, ytd: a.ytd + l.earned_ytd_cents, year: a.year + l.this_year_cents, next: a.next + l.next_12m_cents }),
      { balance: 0, ytd: 0, year: 0, next: 0 },
    ),
  );
  const year = new Date().getFullYear();
</script>

<div class="wrap">
  {#if error}<p class="error">{error}</p>{/if}

  {#if r && r.empty}
    <div class="card empty">
      <h3>Pas encore de revenus passifs suivis <Help entry={PASSIVE_HELP.page} /></h3>
      <p class="muted">Ajoute un livret, les lignes de ton PEA ou un bien en location : Thunes calcule les intérêts à la quinzaine,
        retrouve tes dividendes et tes loyers, et te dit quelle part de tes dépenses ils couvrent.</p>
      <div class="empty-actions">
        <button class="btn primary" onclick={() => go("patrimoine", "comptes")}>Ajouter un compte</button>
        <button class="btn" onclick={() => go("patrimoine", "immobilier")}>Ajouter un bien</button>
      </div>
    </div>
  {:else if r}
    <section class="kpis">
      <div class="card kpi">
        <span class="muted">Ce que tu touches <Help entry={PASSIVE_HELP.real_vs_possible} /></span>
        <b class="pos">{money0(r.monthly_cents)} <small>/ mois</small></b>
        <span class="muted small">moyenne des 12 derniers mois · {money0(r.last_12m.total_cents)} sur un an</span>
      </div>
      <div class="card kpi">
        <span class="muted">Attendu sur 12 mois</span>
        <b>{money0(r.next_12m.total_cents)}</b>
        <span class="muted small">aux soldes, taux et loyers d'aujourd'hui</span>
      </div>
      <div class="card kpi">
        <span class="muted">Dépenses couvertes, après impôts <Help entry={PASSIVE_HELP.coverage} /></span>
        {#if r.coverage !== null}
          <b>{shareOf(r.coverage)}</b>
          <div class="progress" title="{shareOf(r.coverage)} de {money0(r.expenses_monthly_cents)} par mois"><i style:width="{Math.min(100, r.coverage * 100)}%"></i></div>
          <span class="muted small">de {money0(r.expenses_monthly_cents)} de dépenses par mois{r.coverage_gross != null && r.coverage_gross !== r.coverage ? ` · ${shareOf(r.coverage_gross)} avant impôts et charges` : ""}</span>
        {:else}
          <b>—</b>
          <button class="bridge small" onclick={openBudgetEditor}>Indiquer mes dépenses</button>
        {/if}
      </div>
      <button class="card kpi linkcard" onclick={() => go("objectifs", "plan")}>
        <span class="muted">Possible selon ton plan</span>
        <b>{money0(r.fire_possible_monthly_cents)} <small>/ mois</small></b>
        <span class="muted small">
          {#if r.fire_progress !== null}indépendance financière à {shareOf(Math.min(1, r.fire_progress))} · {/if}voir mon plan →
        </span>
      </button>
    </section>

    <section class="card">
      <div class="card-head">
        <h3>{mode === "projection" ? "Si tu ne verses plus rien" : "Revenus passifs"}
          {#if mode === "projection"}<Help entry={PASSIVE_HELP.projection} />{/if}</h3>
        <Seg label="Affichage" options={[{ value: "mois", label: "Par mois" }, { value: "annees", label: "Par année" }, { value: "projection", label: "Projection" }]} bind:value={mode} />
      </div>
      {#if shown.length}
        <Chart {option} height="260px" />
      {:else}
        <p class="muted small">Rien sur cette période.</p>
      {/if}
      <details class="more"><summary>Lire le graphique</summary><p class="muted small">
        {#if mode === "mois"}Intérêts acquis chaque mois (ajoutés à tes livrets le 31 décembre), loyers et dividendes à leur date d'encaissement.
        {:else if mode === "annees"}Barre plus claire : l'année en cours, estimée jusqu'au 31 décembre.
          {#if r.years.some((y) => y.interest_from_bank)} Intérêts repris du relevé de fin d'année quand il est là.{/if}
          {#if r.years.some((y) => y.partial)} Les années incomplètes ne comptent que depuis le premier solde connu.{/if}
        {:else}Livrets capitalisés au taux du jour, loyers et dividendes indexés sur l'inflation ({pct(r.inflation)}).{/if}
      </p></details>
    </section>

    {#if upcomingByMonth.length}
      <section class="card">
        <div class="card-head">
          <h3>À venir <Help entry={PASSIVE_HELP.upcoming} /></h3>
          <span class="muted small">dans les 12 prochains mois</span>
        </div>
        <ol class="calendar">
          {#each upcomingByMonth as g (g.month)}
            <li>
              <span class="cal-month">{g.label}</span>
              <ul>
                {#each g.items as u, i (i)}
                  <li>
                    <span class="cal-day num">{new Date(u.date + "T00:00:00").getDate()}</span>
                    <span class="cal-kind {u.kind}">{UPCOMING_KIND[u.kind]}</span>
                    <span class="cal-label">{#if u.account_id !== null}<button class="linklike" onclick={() => openAccount(u.account_id!)}>{u.label}</button>{:else}{u.label}{/if}
                      {#if u.monthly}<span class="muted small"> · puis chaque mois</span>{/if}
                      {#if u.kind === "interest" && u.account_id === null}<span class="muted small"> · détail dans « Intérêts des livrets »</span>{/if}
                      {#if u.kind === "interest" && r.livrets.some((l) => l.tax_rate > 0)}<span class="muted small"> · après la flat tax des livrets imposés</span>{/if}</span>
                    <span class="num">{u.kind === "interest" ? "≈ " : ""}{money0(u.amount_cents)}</span>
                  </li>
                {/each}
              </ul>
            </li>
          {/each}
        </ol>
      </section>
    {/if}

    {#if r.livrets.length}
      <section class="card">
        <div class="card-head">
          <h3>Intérêts des livrets <Help entry={PASSIVE_HELP.quinzaine} /></h3>
          <span class="muted small">ajoutés au livret le 31 décembre · prochaine quinzaine le {date(r.next_quinzaine)}</span>
        </div>
        <table use:cardsPhone>
          <thead>
            <tr>
              <th>Livret</th>
              <th class="num">Solde</th>
              <th class="num">Taux</th>
              <th class="num">Acquis en {year}</th>
              <th class="num">Attendu au 31/12</th>
              <th class="num">En {year - 1} <Help entry={PASSIVE_HELP.estimated} /></th>
            </tr>
          </thead>
          <tbody>
            {#each r.livrets as l (l.account_id)}
              <tr>
                <td class="label">
                  <button class="linklike" onclick={() => openAccount(l.account_id)}>{l.name}</button>
                  <span class="muted small">{l.name.toLowerCase().startsWith(KIND_LABELS[l.kind].toLowerCase()) ? "" : ` · ${KIND_LABELS[l.kind]}`}{l.tax_rate > 0 ? ` · imposé à ${pct(l.tax_rate)}` : ""}</span>
                </td>
                <td class="num">{money0(l.balance_cents)}</td>
                <td class="num">
                  <span class:warn={l.below_inflation} title={l.below_inflation ? `Sous l'inflation retenue (${pct(r.inflation)})` : ""}>{pct(l.rate)}</span>
                  {#if l.rate_source === "suppose"}
                    <button class="bridge" onclick={() => openAccount(l.account_id, "interest_rate")}>indiquer le taux</button>
                  {:else}
                    <span class="muted small">{RATE_NOTE[l.rate_source]}</span>
                  {/if}
                </td>
                <td class="num">{money0(l.earned_ytd_cents)}</td>
                <td class="num"><b>{money0(l.this_year_cents)}</b></td>
                <td class="num">
                  {#if l.last_year_paid_cents !== null}
                    {money0(l.last_year_paid_cents)} <span class="muted small">relevé</span>
                  {:else if l.last_year_estimated_cents !== null}
                    ≈ {money0(l.last_year_estimated_cents)}
                  {:else}<span class="muted">—</span>{/if}
                </td>
              </tr>
            {/each}
            {#if r.livrets.length > 1}
              <tr class="total">
                <td>Total</td>
                <td class="num">{money0(livretTotal.balance)}</td>
                <td></td>
                <td class="num">{money0(livretTotal.ytd)}</td>
                <td class="num"><b>{money0(livretTotal.year)}</b></td>
                <td></td>
              </tr>
            {/if}
          </tbody>
        </table>
        {#if r.livrets.some((l) => l.rate_source === "reglemente")}
          <p class="muted small">Attendu au taux d'aujourd'hui. Les taux réglementés peuvent changer le 1er février et le 1er août : le prochain n'est pas encore connu.</p>
        {/if}
        {#if r.livrets.some((l) => l.known_since && l.known_since > `${year}-01-01`)}
          <p class="muted small">Pour un livret connu seulement depuis cette année, le début d'année est compté avec son premier solde connu.</p>
        {/if}
      </section>
    {/if}

    <section class="grid2">
      <div class="card">
        <div class="card-head">
          <h3>Loyers <Help entry={PASSIVE_HELP.rents} /></h3>
          {#if r.rents.source === "budget"}<span class="muted small">d'après ton budget</span>
          {:else if r.rents.source === "operations"}<span class="muted small">encaissés sur 12 mois</span>{/if}
        </div>
        {#if r.rents.source === "aucune"}
          <p class="muted small">
            {#if r.rents.rental_properties}Aucun loyer trouvé pour ton bien en location.
            {:else}Pas de bien en location.{/if}
          </p>
          {#if r.rents.rental_properties}
            <div class="empty-actions">
              <button class="btn" onclick={() => openOperations({ text: "LOYER" })}>Classer un virement en Loyers</button>
              <button class="btn ghost" onclick={openBudgetEditor}>Saisir le loyer dans mon budget</button>
            </div>
          {/if}
        {:else}
          <div class="big"><b>{money0(r.rents.monthly_cents)}</b> <span class="muted">par mois</span></div>
          {#if r.rents.lines.length}
            <table class="compact stack-phone">
              <tbody>
                {#each r.rents.lines as l (l.label)}
                  <tr>
                    <td class="label"><button class="linklike" onclick={() => openOperations({ category: "revenu:loyers" })}>{l.label}</button></td>
                    <td class="num muted small">{l.count} versement{l.count > 1 ? "s" : ""}{l.last_date ? ` · dernier le ${date(l.last_date)}` : ""}</td>
                    <td class="num">{money0(l.last_12m_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
          <p class="muted small">Avant charges, taxe foncière et impôts.</p>
        {/if}
      </div>

      <div class="card">
        <div class="card-head">
          <h3>Dividendes et coupons <Help entry={PASSIVE_HELP.dividends} /></h3>
          {#if r.dividends.source === "budget"}<span class="muted small">d'après ton budget</span>
          {:else if r.dividends.source === "operations"}<span class="muted small">nets, sur 12 mois</span>{/if}
        </div>
        {#if r.dividends.source === "aucune"}
          <p class="muted small">Aucun dividende trouvé. Dépose tes avis de dividende BoursoBank sur la fiche de ton PEA ou de ton compte-titres, ou ajoute ses lignes.</p>
          <div class="empty-actions"><button class="btn" onclick={() => go("patrimoine", "comptes")}>Voir mes comptes</button></div>
        {:else}
          <div class="big"><b>{money0(r.dividends.last_12m_cents)}</b> <span class="muted">sur 12 mois</span></div>
          {#if r.dividends.last_12m_tax_cents > 0}
            <p class="muted small">Brut {money0(r.dividends.last_12m_gross_cents)}, dont {money0(r.dividends.last_12m_tax_cents)} de retenues et prélèvements.</p>
          {/if}
          {#if r.dividends.lines.length}
            <table class="compact stack-phone">
              <tbody>
                {#each r.dividends.lines.slice(0, 8) as l (l.label)}
                  <tr>
                    <td class="label">{l.label}</td>
                    <td class="num muted small">{l.count} versement{l.count > 1 ? "s" : ""}{l.last_date ? ` · dernier le ${date(l.last_date)}` : ""}</td>
                    <td class="num">{money0(l.last_12m_cents)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        {/if}
      </div>
    </section>

    {#if r.tips.length}
      <section class="card">
        <h3>À savoir</h3>
        <ul class="tips">
          {#each r.tips as t (t.title)}
            <li>
              <details class="tip"><summary><b>{t.title}</b></summary><span class="muted small">{t.detail}</span></details>
              {#if t.view}<button class="bridge" onclick={() => goTip(t.view, t.tab)}>Y aller</button>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  {/if}
</div>

<style>
  .calendar { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .calendar > li { display: grid; grid-template-columns: 130px minmax(0, 1fr); gap: 12px; align-items: start; }
  .cal-month { font-weight: 600; text-transform: capitalize; padding-top: 2px; }
  .calendar ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .calendar ul li { display: grid; grid-template-columns: 24px 82px minmax(0, 1fr) auto; gap: 8px; align-items: baseline; font-size: 13px; }
  .cal-day { color: var(--text-secondary); text-align: right; }
  .cal-kind { font-size: 11px; padding: 1px 6px; border-radius: 8px; background: var(--surface-2); color: var(--text-secondary); justify-self: start; }
  .cal-kind.interest { background: color-mix(in srgb, var(--series-1) 18%, transparent); }
  .cal-kind.rent { background: color-mix(in srgb, var(--series-2) 18%, transparent); }
  .cal-kind.dividend { background: color-mix(in srgb, var(--series-3) 18%, transparent); }
  .cal-label .linklike { background: none; border: 0; padding: 0; color: inherit; cursor: pointer; font: inherit; text-align: left; }
  .cal-label .linklike:hover { text-decoration: underline; }
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .card { background: var(--surface-1); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .empty { align-items: flex-start; }
  .empty-actions { display: flex; gap: 8px; flex-wrap: wrap; }
  h3 { font-size: 14px; font-weight: 600; margin: 0; }
  p { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .error { color: var(--bad); margin: 0; }
  .pos { color: var(--good); }
  .warn { color: var(--warn); }
  .kpis { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr)); gap: 12px; }
  .kpi { gap: 3px; text-align: left; font: inherit; color: inherit; }
  .kpi b { font-size: 22px; font-variant-numeric: tabular-nums; }
  .kpi b small { font-size: 13px; font-weight: 400; color: var(--text-secondary); }
  .linkcard { cursor: pointer; }
  .linkcard:hover { border-color: var(--accent); }
  .progress { height: 6px; background: var(--surface-3); border-radius: 3px; overflow: hidden; }
  .progress i { display: block; height: 100%; background: var(--good); border-radius: 3px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .grid2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1000px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; padding: 4px; border-bottom: 1px solid var(--border); }
  td { padding: 6px 4px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tr:last-child td { border-bottom: none; }
  tr.total td { font-weight: 600; border-top: 1px solid var(--border); }
  .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
  th.num { text-align: right; }
  .label { max-width: 320px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  table.compact { table-layout: fixed; }
  table.compact .label { max-width: none; width: 45%; }
  table.compact .num.muted { white-space: normal; }
  table.compact td:last-child { width: 80px; }
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; }
  .linklike:hover { color: var(--link); }
  .big b { font-size: 20px; font-variant-numeric: tabular-nums; }
  .tips { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .tips li { display: flex; flex-direction: column; gap: 3px; align-items: flex-start; }
  details.tip > summary { cursor: pointer; list-style: none; }
  details.tip > summary::-webkit-details-marker { display: none; }
  details.tip > summary::after { content: " ▸"; color: var(--text-muted); font-size: 11px; }
  details.tip[open] > summary::after { content: " ▾"; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .calendar > li { grid-template-columns: minmax(0, 1fr); gap: 4px; }
  }
</style>
