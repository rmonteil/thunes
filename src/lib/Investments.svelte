<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  import Help from "./Help.svelte";
  import SourceLink from "./SourceLink.svelte";
  // What complements the "Mes comptes" table without repeating it: the comparison and
  // allocation of stock holdings ("Vue d'ensemble"), the banks ("Sources"), the loans
  // ("Immobilier"). Return and fees per account are in the "Mes comptes" table.
  import { api, type Allocation, type Comparison, type Indicators } from "./api";
  import { scopeValue } from "./scope.svelte";
  import Seg from "./Seg.svelte";
  import { date, money0, moneyCompact } from "./format";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme.svelte";

  let {
    ind,
    onOpen,
    part = "vue",
  }: {
    ind: Indicators;
    onOpen?: (accountId: number) => void;
    /** Comparison and allocation ("Vue d'ensemble"), banks ("Sources") or current loans. */
    part?: "vue" | "etablissements" | "credits";
  } = $props();

  const pct = (x: number | null | undefined, digits = 1) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const r = $derived(ind.returns);
  const exposed = $derived(ind.diversification.institutions.filter((i) => i.over_guarantee));

  // Allocation of stock holdings (PEA, CTO): re-read on every recomputation of the indicators.
  let alloc = $state<Allocation | null>(null);
  type Axis = "regions" | "countries" | "sectors";
  const AXES: { value: Axis; label: string }[] = [
    { value: "regions", label: "Régions" },
    { value: "countries", label: "Pays" },
    { value: "sectors", label: "Secteurs" },
  ];
  let axis = $state<Axis>("regions");
  $effect(() => {
    void ind;
    if (part === "vue") api.portfolioAllocation(scopeValue()).then((a) => (alloc = a)).catch(() => (alloc = null));
  });
  const slices = $derived(alloc ? alloc[axis].slice(0, 8) : []);

  const cmp = $derived(r.compare);
  const benchValue = (c: Comparison, code: string) => c.benchmarks.find((b) => b.code === code) ?? null;
  /** One color per line of the comparison, the same in the chart and in the list under it. */
  const SERIES_COLOR: Record<string, string> = {
    mine: "var(--series-1)", livret_a: "var(--series-3)", inflation: "var(--text-muted)", msci_world: "var(--series-5)",
  };
  /** Over time: the same deposits on the same dates, month by month, next to what was paid in. */
  const curveOption = $derived.by(() => {
    if (!cmp || cmp.curve.length < 2) return null;
    const pts = cmp.curve;
    const line = (name: string, code: string, values: (number | null)[], extra: Record<string, unknown> = {}) => ({
      name, type: "line", symbol: "none", connectNulls: false,
      lineStyle: { width: 1.8, color: cssVar(SERIES_COLOR[code]) }, itemStyle: { color: cssVar(SERIES_COLOR[code]) },
      data: pts.map((p, i) => [p.date, values[i] === null ? null : values[i]! / 100]), ...extra,
    });
    const series: unknown[] = [
      {
        name: "Départ et versements", type: "line", step: "end", symbol: "none",
        lineStyle: { width: 0 }, itemStyle: { color: cssVar("var(--surface-3)") },
        areaStyle: { color: cssVar("var(--text-muted)"), opacity: 0.12 },
        data: pts.map((p) => [p.date, p.invested_cents / 100]),
      },
      line("Livret A", "livret_a", pts.map((p) => p.livret_a_cents)),
      line("Inflation", "inflation", pts.map((p) => p.inflation_cents), { lineStyle: { width: 1.5, type: "dashed", color: cssVar(SERIES_COLOR.inflation) } }),
    ];
    if (pts.some((p) => p.msci_world_cents !== null)) series.push(line("MSCI World", "msci_world", pts.map((p) => p.msci_world_cents), { connectNulls: true }));
    series.push(line("Tes placements", "mine", pts.map((p) => p.value_cents), { lineStyle: { width: 2.8, color: cssVar(SERIES_COLOR.mine) }, z: 5 }));
    return {
      animation: false,
      grid: { left: 8, right: 12, top: 12, bottom: 4, containLabel: true },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"), borderColor: cssVar("var(--border)"), textStyle: { color: cssVar("var(--text-primary)") },
        // Header in words (« mars 2024 »), not the raw ISO date.
        formatter: (ps: { seriesName: string; color: string; value: [string, number | null] }[]) => {
          if (!ps.length) return "";
          const rows = ps
            .map((p) => `<div style="display:flex;gap:12px;justify-content:space-between"><span><span style="display:inline-block;width:8px;height:8px;border-radius:2px;background:${p.color};margin-right:6px"></span>${p.seriesName}</span><b>${p.value[1] === null || p.value[1] === undefined ? "—" : money0(p.value[1] * 100)}</b></div>`)
            .join("");
          return `<div style="min-width:200px"><div style="opacity:.7;margin-bottom:4px">${date(ps[0].value[0])}</div>${rows}</div>`;
        },
      },
      xAxis: { type: "time", axisLine: { lineStyle: { color: cssVar("var(--grid)") } }, axisLabel: { color: cssVar("var(--text-muted)"), hideOverlap: true }, splitLine: { show: false } },
      yAxis: { type: "value", scale: true, axisLabel: { color: cssVar("var(--text-muted)"), formatter: (v: number) => moneyCompact(v * 100) }, splitLine: { lineStyle: { color: cssVar("var(--grid)") } } },
      series,
    };
  });
  const signed = (c: number) => `${c > 0 ? "+" : ""}${money0(c)}`;
  const year = (iso: string) => new Date(iso).toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
</script>

{#if part === "credits"}
  {#if ind.debt.loans.length}
    <div class="card">
      <h3>Crédits en cours</h3>
      <table use:cardsPhone>
        <thead><tr><th>Crédit</th><th class="right">Mensualité</th><th class="right">Restant dû</th><th class="right">Fin</th></tr></thead>
        <tbody>
          {#each ind.debt.loans as l}
            <tr onclick={() => onOpen?.(l.account_id)}>
              <td>{l.name}{#if l.rate_pct !== null}<div class="muted small">{l.rate_pct.toLocaleString("fr-FR")} %</div>{/if}</td>
              <td class="right num">{money0(l.monthly_cents)}{#if l.interest_cents + l.insurance_cents}<div class="muted small" title="Intérêts et assurance : la part de l'échéance qui ne rembourse pas le capital">dont {money0(l.interest_cents + l.insurance_cents)} de coûts</div>{/if}</td>
              <td class="right num">{money0(l.remaining_cents)}</td>
              <td class="right">{l.end_date ? date(l.end_date) : "—"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if ind.debt.loan_to_value !== null}<p class="muted small">Restant dû = {pct(ind.debt.loan_to_value, 0)} de la valeur des biens.</p>{/if}
    </div>
  {/if}
  {#if ind.debt.borrowing_capacity_25y_cents !== null}
    <!-- Moved from "Mon plan d'épargne" (v0.56): borrowing capacity lives with the loans. -->
    <div class="card">
      <h3>Capacité d'emprunt <Help topic="glossary.endettement" /></h3>
      <p><b class="num">{money0(ind.debt.borrowing_capacity_25y_cents)}</b> sur 25 ans, soit {money0(ind.debt.extra_capacity_monthly_cents ?? 0)} par mois de marge à {pct(ind.debt.assumed_rate, 1)},
        assurance comprise, en restant sous 35 % d'endettement (aujourd'hui {pct(ind.debt.ratio, 1)}).</p>
      {#each ind.debt.deferred ?? [] as d}
        <p class="field-warn small">{d.name} est en différé : {money0(d.monthly_cents)} par mois s'ajouteront à partir du {date(d.from)}. Déjà compté dans cette marge.</p>
      {/each}
      {#if ind.debt.peak_ratio}<p class="field-warn small">Ton endettement passera alors à {pct(ind.debt.peak_ratio, 1)} : les banques en tiennent compte.</p>{/if}
      <p class="muted small">Taux moyens du marché en {year(`${ind.debt.assumed_rate_as_of}-01`)}. Hors apport et frais de notaire. Les banques regardent aussi ton reste à vivre et ton épargne.</p>
    </div>
  {/if}
{:else if part === "etablissements"}
  {#if ind.diversification.institutions.length}
    <div class="card">
      <h3>Par établissement <Help topic="glossary.fgdr" /></h3>
      <table>
        <tbody>
          {#each ind.diversification.institutions.slice(0, 8) as i}
            <tr class="static"><td>{i.institution}{#if i.over_guarantee}<div class="down small">⚠ plus de 100 000 € de dépôts pour une personne</div>{/if}</td>
              <td class="right num">{money0(i.total_cents)}</td></tr>
          {/each}
        </tbody>
      </table>
      {#if !exposed.length}<p class="muted small">Dépôts sous la garantie de 100 000 € par personne et par banque.</p>{/if}
    </div>
  {/if}
{:else if cmp || (alloc && alloc.lines)}
  <section class="grid">
    {#if cmp}
      <div class="card">
        <div class="card-head">
          <h3>Comparé à… <Help topic="glossary.comparaison" /></h3>
          <span class="muted small">Rendement global {pct(r.irr)}/an</span>
        </div>
        <p class="small">Depuis {year(cmp.since)}, tes {money0(cmp.invested_cents)} (valeur de départ et versements depuis) valent {money0(cmp.value_cents)}. Les mêmes sommes, ailleurs :</p>
        {#if curveOption}<Chart option={curveOption} height="220px" />{/if}
        <p class="muted small">Les performances passées ne préjugent pas des performances futures.</p>
        <ul class="bench">
          <li class="mine"><span class="dot" style:background={SERIES_COLOR.mine}></span><span>Tes placements</span><span class="num muted">{money0(cmp.value_cents)}</span><span class="num" class:down={cmp.value_cents < cmp.invested_cents}>{signed(cmp.value_cents - cmp.invested_cents)}</span><span class="num muted">{pct(cmp.irr)}/an</span></li>
          {#each cmp.benchmarks as b (b.code)}
            <li title="Mêmes versements, aux mêmes dates"><span class="dot" class:dashed={b.code === "inflation"} style:background={SERIES_COLOR[b.code]}></span><span>{b.label}</span><span class="num muted">{money0(b.value_cents)}</span><span class="num" class:down={b.value_cents < cmp.invested_cents}>{signed(b.value_cents - cmp.invested_cents)}</span><span class="num muted">{pct(b.irr)}/an</span></li>
          {/each}
          <li class="paid"><span class="dot" style:background="var(--text-muted)" style:opacity="0.35"></span><span>Départ et versements</span><span class="num muted">{money0(cmp.invested_cents)}</span><span></span><span></span></li>
        </ul>
        {#each r.accounts.filter((a) => a.compare?.after_tax) as a (a.account_id)}
          <p class="small">{r.accounts.length > 1 ? `${a.name} après flat tax` : "Après flat tax"} ({pct(a.compare!.after_tax!.rate, 1)} des gains, si tu vendais tout aujourd'hui) : {money0(a.compare!.after_tax!.value_cents)}, soit <b>{pct(a.compare!.after_tax!.irr)}/an</b>. C'est ce rendement qu'il faut comparer au Livret A, déjà net d'impôt.</p>
        {/each}
        <details class="more"><summary>Comment c'est calculé</summary>
          <p class="muted small">Mois après mois, ce que tes versements valent et ce que les mêmes versements, aux mêmes dates, vaudraient ailleurs. Seulement les placements dont on connaît la date de chaque versement : et la première valeur connue compte comme un versement : c'est pourquoi ce total diffère du « total versé » de tes comptes.</p>
          {#if !benchValue(cmp, "msci_world")}<p class="muted small">MSCI World : {cmp.msci_from ? `cours connus seulement depuis ${year(cmp.msci_from)}, après ton premier versement : comparaison impossible sur toute la durée.` : "cours pas encore téléchargés (ils arrivent avec la connexion internet)."}</p>{/if}
          <p class="muted small">Valeurs avant les impôts dus à la sortie (sauf Livret A, déjà net) : un PEA ou une assurance vie gardés longtemps en paient moins qu'un compte-titres.</p>
        </details>
        {#if cmp.irr !== null && benchValue(cmp, "inflation")?.irr != null && cmp.irr < benchValue(cmp, "inflation")!.irr!}
          <p class="small down">Tes placements rapportent moins que l'inflation : ton argent perd du pouvoir d'achat.</p>
        {/if}
      </div>
    {/if}

    {#if alloc && alloc.lines}
      <div class="card">
        <div class="card-head">
          <h3>Où est investie ta bourse</h3>
          <span class="muted small">{alloc.lines} ligne{alloc.lines > 1 ? "s" : ""} · {money0(alloc.total_cents)}</span>
        </div>
        <Seg label="Répartition par" options={AXES} bind:value={axis} />
        <ul class="bars alloc">
          {#each slices as sl (sl.code)}
            <li class:unknown={sl.code === "?"}><span>{sl.label}</span><span class="bar"><i style:width="{sl.share * 100}%"></i></span><span class="num">{pct(sl.share, 0)}</span></li>
          {/each}
        </ul>
        {#if alloc.fees.weighted_ter !== null}
          <p class="small">Frais des fonds : <b>{pct(alloc.fees.weighted_ter, 2)}</b> par an en moyenne <Help entry={{ text: `Déjà déduits des cours. Ils servent à estimer les frais de chaque compte dans Mes comptes.${alloc.fees.unknown_cents ? ` Frais inconnus pour ${money0(alloc.fees.unknown_cents)} de fonds.` : ""}` }} /></p>
        {/if}
        {#each alloc.fees.expensive.slice(0, 2) as [name, ter]}
          <p class="small down">{name} : {pct(ter, 2)} de frais par an. Un ETF équivalent coûte souvent moins de 0,3 %.</p>
        {/each}
        {#if alloc.top_line && alloc.top_line[1] > 0.2}
          <p class="small down">{alloc.top_line[0]} pèse {pct(alloc.top_line[1], 0)} de ta bourse : une seule entreprise, c'est risqué.</p>
        {/if}
        {#if alloc.known_share < 0.999}
          <p class="muted small">Répartition inconnue pour {pct(1 - alloc.known_share, 0)} : ouvre le compte et clique sur la ligne pour indiquer l'indice suivi ou le secteur.</p>
        {/if}
      </div>
    {/if}
  </section>
{/if}

{#if part === "vue" && ind.peers}
  <!-- Moved from "Mon plan d'épargne" (v0.56): seeing where you stand means looking at your net worth. -->
  <div class="card peers">
    <h3>Face aux ménages de {ind.peers.bracket}</h3>
    <p>Ton patrimoine brut représente <b class="num">{pct(ind.peers.ratio, 0)}</b> de celui du ménage médian de ton âge ({money0(ind.peers.median_gross_cents)} brut, Insee début 2024) <SourceLink id="insee_wealth" />.
      {ind.peers.ratio >= 1 ? "Plus de la moitié des ménages de ton âge possèdent moins." : "Plus de la moitié des ménages de ton âge possèdent davantage."}</p>
  </div>
{/if}

<style>
  .grid { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(280px, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1100px) { .grid { grid-template-columns: minmax(0, 1fr); } }
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tbody tr:last-child td { border-bottom: none; }
  tbody tr:not(.static) { cursor: pointer; }
  .grid :global(.seg) { align-self: flex-start; }
  tbody tr:not(.static):hover { background: var(--surface-2); }
  .right { text-align: right; }
  th.right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .up { color: var(--good); }
  .bars { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .bars li { display: grid; grid-template-columns: 120px minmax(0, 1fr) auto auto; gap: 10px; align-items: center; }
  .bars.alloc li { grid-template-columns: minmax(0, 40%) minmax(0, 1fr) 44px; }
  .bars span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bar { height: 8px; background: var(--surface-2); border-radius: 4px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--text-muted); border-radius: 4px; }
  .bars.alloc .bar i { background: var(--accent); }
  .bench { list-style: none; margin: 8px 0 0; padding: 0; display: flex; flex-direction: column; gap: 5px; font-size: 13px; }
  .bench li { display: grid; grid-template-columns: 12px minmax(0, 1fr) auto auto 72px; gap: 10px; align-items: center; }
  /* Phone: name and gain on the first line, value and yearly return under them. */
  @media (max-width: 640px) {
    .bench li { grid-template-columns: 12px minmax(0, 1fr) auto; gap: 2px 8px; }
    .bench li > :nth-child(3) { grid-row: 2; grid-column: 2; }
    .bench li > :nth-child(4) { grid-row: 1; grid-column: 3; }
    .bench li > :nth-child(5) { grid-row: 2; grid-column: 3; }
  }
  .bench li.mine { font-weight: 600; }
  .bench .dot { width: 10px; height: 10px; border-radius: 3px; }
  .bench .dot.dashed { height: 3px; border-radius: 0; }
  .bench .num { text-align: right; }
  .bars li.unknown .bar i { background: var(--border); }
  .down { color: var(--bad); }
</style>
