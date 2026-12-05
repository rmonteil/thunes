<script lang="ts">
  import Help from "./Help.svelte";
  // Patrimoine › performance, frais, crédits et banques. Les valeurs et plus-values
  // sont dans le tableau des comptes ; ici, ce qui ne s'y trouve pas.
  import { api, type Allocation, type Comparison, type Indicators } from "./api";
  import { scopeValue } from "./scope.svelte";
  import { KIND_LABELS, date, money0, moneyCompact } from "./format";

  let {
    ind,
    onOpen,
    part = "placements",
  }: {
    ind: Indicators;
    onOpen: (accountId: number) => void;
    /** Placements (performance, frais, banques) ou crédits en cours. */
    part?: "placements" | "credits";
  } = $props();

  const pct = (x: number | null | undefined, digits = 1) =>
    x === null || x === undefined ? "—" : `${(x * 100).toLocaleString("fr-FR", { maximumFractionDigits: digits, minimumFractionDigits: digits })} %`;
  const r = $derived(ind.returns);
  const rows = $derived(
    r.accounts.map((a) => ({ ...a, fee: ind.fees.accounts.find((f) => f.account_id === a.account_id) ?? null })),
  );
  const exposed = $derived(ind.diversification.institutions.filter((i) => i.over_guarantee));

  // Répartition des lignes de bourse (PEA, CTO) : relue à chaque recalcul des indicateurs.
  let alloc = $state<Allocation | null>(null);
  let axis = $state<"regions" | "countries" | "sectors">("regions");
  $effect(() => {
    void ind;
    if (part === "placements") api.portfolioAllocation(scopeValue()).then((a) => (alloc = a)).catch(() => (alloc = null));
  });
  const slices = $derived(alloc ? alloc[axis].slice(0, 8) : []);

  const cmp = $derived(r.compare);
  const benchValue = (c: Comparison, code: string) => c.benchmarks.find((b) => b.code === code) ?? null;
  /** Les barres montrent le gain (valeur − versements) : les écarts se voient mieux qu'avec la valeur entière. */
  const maxBar = $derived(cmp ? Math.max(cmp.value_cents - cmp.invested_cents, ...cmp.benchmarks.map((b) => b.value_cents - cmp.invested_cents), 1) : 1);
  const barW = (v: number) => `${Math.max(0, (cmp ? v - cmp.invested_cents : 0) / maxBar) * 100}%`;
  const gap = (c: Comparison | null) => {
    const w = c ? benchValue(c, "msci_world") : null;
    return c && w && c.irr !== null && w.irr !== null ? c.irr - w.irr : null;
  };
  const signed = (c: number) => `${c > 0 ? "+" : ""}${money0(c)}`;
  const year = (iso: string) => new Date(iso).toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
</script>

{#if part === "credits"}
  {#if ind.debt.loans.length}
    <div class="card">
      <h3>Crédits en cours</h3>
      <table>
        <thead><tr><th>Bien</th><th class="right">Mensualité</th><th class="right">Restant dû</th><th class="right">Fin</th></tr></thead>
        <tbody>
          {#each ind.debt.loans as l}
            <tr onclick={() => onOpen(l.account_id)}>
              <td>{l.name}<div class="muted small">{l.rate_pct.toLocaleString("fr-FR")} %</div></td>
              <td class="right num">{money0(l.monthly_cents)}{#if l.interest_cents + l.insurance_cents}<div class="muted small" title="Intérêts et assurance : la part de l'échéance qui ne rembourse pas le capital">dont {money0(l.interest_cents + l.insurance_cents)} de coûts</div>{/if}</td>
              <td class="right num">{money0(l.remaining_cents)}</td>
              <td class="right">{date(l.end_date)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if ind.debt.loan_to_value !== null}<p class="muted small">Restant dû = {pct(ind.debt.loan_to_value, 0)} de la valeur des biens.</p>{/if}
    </div>
  {/if}
{:else if rows.length || ind.diversification.institutions.length}
  <section class="grid">
    {#if rows.length}
      <div class="card">
        <div class="card-head">
          <h3>Performance et frais des placements</h3>
          <span class="muted small">TRI global {pct(r.irr)} · {money0(ind.fees.annual_cents)} de frais par an ({pct(ind.fees.weighted_fee, 2)})</span>
        </div>
        <table>
          <thead>
            <tr><th>Placement</th><th class="right" title="Taux de rendement interne annualisé, versements compris (au moins 1 an d'historique)">TRI / an <Help topic="glossary.tri" /></th>
              <th class="right" title="TRI du placement moins celui qu'aurait eu un fonds MSCI World avec les mêmes versements">vs MSCI World <Help topic="glossary.comparaison" /></th>
              <th class="right">Frais / an</th><th class="right">Coût sur 20 ans</th></tr>
          </thead>
          <tbody>
            {#each rows as a (a.account_id)}
              <tr onclick={() => onOpen(a.account_id)}>
                <td><button class="row-link" onclick={(e) => { e.stopPropagation(); onOpen(a.account_id); }}>{a.name}</button>
                  <div class="muted small">{KIND_LABELS[a.kind]}</div></td>
                <td class="right num" class:up={(a.irr ?? 0) > 0} class:down={(a.irr ?? 0) < 0}>{pct(a.irr)}</td>
                <td class="right num" class:up={(gap(a.compare) ?? 0) > 0} class:down={(gap(a.compare) ?? 0) < 0}
                  title={a.compare ? `Mêmes versements sur le MSCI World : ${money0(benchValue(a.compare, "msci_world")?.value_cents ?? 0)} ; sur un Livret A : ${money0(benchValue(a.compare, "livret_a")?.value_cents ?? 0)}` : "Au moins 1 an d'historique avec le total versé"}>
                  {gap(a.compare) === null ? "—" : `${gap(a.compare)! > 0 ? "+" : ""}${pct(gap(a.compare), 1).replace(" %", " pt")}`}</td>
                <td class="right num">{a.fee ? pct(a.fee.fee, 2) : "—"}{#if a.fee?.estimated && a.fee.fee > 0}<div class="muted small" title="Ouvre le compte pour saisir les frais réels">estimés</div>{/if}</td>
                <td class="right num">{a.fee ? money0(a.fee.cost_20y_cents) : "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="muted small">Frais et date d'ouverture se saisissent dans la fiche de chaque compte. Coût total des frais sur 20 ans : {moneyCompact(ind.fees.cost_20y_cents)}.</p>
        {#if cmp}
          <div class="compare">
            <h4>Comparé à… <Help topic="glossary.comparaison" /></h4>
            <p class="small">Depuis {year(cmp.since)}, tes versements nets de {money0(cmp.invested_cents)} valent {money0(cmp.value_cents)}. Gain obtenu, et celui des mêmes versements aux mêmes dates :</p>
            <ul class="bars">
              <li class="mine"><span>Tes placements</span><span class="bar"><i style:width={barW(cmp.value_cents)}></i></span><span class="num" class:down={cmp.value_cents < cmp.invested_cents}>{signed(cmp.value_cents - cmp.invested_cents)}</span><span class="num muted">{pct(cmp.irr)}/an</span></li>
              {#each cmp.benchmarks as b (b.code)}
                <li class={b.code} title="Mêmes versements : {money0(b.value_cents)} aujourd'hui"><span>{b.label}</span><span class="bar"><i style:width={barW(b.value_cents)}></i></span><span class="num" class:down={b.value_cents < cmp.invested_cents}>{signed(b.value_cents - cmp.invested_cents)}</span><span class="num muted">{pct(b.irr)}/an</span></li>
              {/each}
            </ul>
            {#each rows.filter((a) => a.compare?.after_tax) as a (a.account_id)}
              <p class="small">{rows.length > 1 ? `${a.name} après flat tax` : "Après flat tax"} ({pct(a.compare!.after_tax!.rate, 1)} des gains, si tu vendais tout aujourd'hui) : {money0(a.compare!.after_tax!.value_cents)}, soit <b>{pct(a.compare!.after_tax!.irr)}/an</b>. C'est ce rendement qu'il faut comparer au Livret A, déjà net d'impôt.</p>
            {/each}
            {#if !benchValue(cmp, "msci_world")}<p class="muted small">MSCI World : cours pas encore téléchargés (ils arrivent avec la connexion internet).</p>{/if}
            {#if cmp.irr !== null && benchValue(cmp, "inflation")?.irr != null && cmp.irr < benchValue(cmp, "inflation")!.irr!}
              <p class="small down">Tes placements rapportent moins que l'inflation : ton argent perd du pouvoir d'achat.</p>
            {/if}
          </div>
        {/if}
      </div>
    {/if}

    <div class="col">
      {#if alloc && alloc.lines}
        <div class="card">
          <div class="card-head">
            <h3>Où est investie ta bourse</h3>
            <span class="muted small">{alloc.lines} ligne{alloc.lines > 1 ? "s" : ""} · {money0(alloc.total_cents)}</span>
          </div>
          <div class="tabs small-tabs" role="tablist">
            <button class="tab" class:active={axis === "regions"} role="tab" aria-selected={axis === "regions"} onclick={() => (axis = "regions")}>Régions</button>
            <button class="tab" class:active={axis === "countries"} role="tab" aria-selected={axis === "countries"} onclick={() => (axis = "countries")}>Pays</button>
            <button class="tab" class:active={axis === "sectors"} role="tab" aria-selected={axis === "sectors"} onclick={() => (axis = "sectors")}>Secteurs</button>
          </div>
          <ul class="bars alloc">
            {#each slices as sl (sl.code)}
              <li class:unknown={sl.code === "?"}><span>{sl.label}</span><span class="bar"><i style:width="{sl.share * 100}%"></i></span><span class="num">{pct(sl.share, 0)}</span></li>
            {/each}
          </ul>
          {#if alloc.fees.weighted_ter !== null}
            <p class="small">Frais des fonds : <b>{pct(alloc.fees.weighted_ter, 2)}</b> par an en moyenne, soit {money0(alloc.fees.annual_cents)}, déjà déduits des cours.{#if alloc.fees.unknown_cents} Frais inconnus pour {money0(alloc.fees.unknown_cents)} de fonds.{/if}</p>
          {/if}
          {#each alloc.fees.expensive.slice(0, 2) as [name, ter]}
            <p class="small down">{name} : {pct(ter, 2)} de frais par an. Un ETF équivalent coûte souvent moins de 0,3 %.</p>
          {/each}
          {#if alloc.top_line && alloc.top_line[1] > 0.2}
            <p class="small down">{alloc.top_line[0]} pèse {pct(alloc.top_line[1], 0)} de ta bourse : une seule entreprise, c'est risqué.</p>
          {/if}
          {#if alloc.known_share < 0.999}
            <p class="muted small">Répartition inconnue pour {pct(1 - alloc.known_share, 0)} : ouvre le compte et clique sur la ligne pour indiquer l'indice suivi ou le secteur.</p>
          {:else}
            <p class="muted small">Pour un fonds, la répartition est celle de son indice (ordre de grandeur).</p>
          {/if}
        </div>
      {/if}
      <div class="card">
        <h3>Par établissement</h3>
        <table>
          <tbody>
            {#each ind.diversification.institutions.slice(0, 8) as i}
              <tr class="static"><td>{i.institution}{#if i.over_guarantee}<div class="down small">⚠ dépôts au-delà de la garantie de 100 000 €</div>{/if}</td>
                <td class="right num">{money0(i.total_cents)}</td></tr>
            {/each}
          </tbody>
        </table>
        {#if !exposed.length}<p class="muted small">Dépôts sous le plafond de garantie de 100 000 € par banque.</p>{/if}
      </div>
    </div>
  </section>
{/if}

<style>
  .grid { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(280px, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1100px) { .grid { grid-template-columns: 1fr; } }
  .col { display: flex; flex-direction: column; gap: 16px; }
  .card { display: flex; flex-direction: column; gap: 10px; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { text-align: left; font-weight: 500; font-size: 12px; color: var(--text-muted); padding: 6px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 7px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; }
  tbody tr:last-child td { border-bottom: none; }
  tbody tr:not(.static) { cursor: pointer; }
  tbody tr:not(.static):hover { background: var(--surface-2); }
  .right { text-align: right; }
  th.right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .row-link { background: none; border: none; padding: 0; font: inherit; color: inherit; cursor: pointer; text-align: left; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .up { color: var(--good); }
  h4 { font-size: 13px; margin: 0; font-weight: 600; }
  .compare { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--border); padding-top: 10px; }
  .bars { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .bars li { display: grid; grid-template-columns: 120px 1fr auto auto; gap: 10px; align-items: center; }
  .bars.alloc li { grid-template-columns: minmax(110px, 40%) 1fr 44px; }
  .bars span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .bar { height: 8px; background: var(--surface-2); border-radius: 4px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--text-muted); border-radius: 4px; }
  .bars li.mine .bar i, .bars.alloc .bar i { background: var(--accent); }
  .bars li.msci_world .bar i { background: var(--good); }
  .bars li.inflation .bar i { background: var(--warn); }
  .bars li.unknown .bar i { background: var(--border); }
  .small-tabs { align-self: flex-start; }
  .down { color: var(--bad); }
</style>
