<script lang="ts">
  import Help from "./Help.svelte";
  // Patrimoine › performance, frais, crédits et banques. Les valeurs et plus-values
  // sont dans le tableau des comptes ; ici, ce qui ne s'y trouve pas.
  import type { Indicators } from "./api";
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
              <th class="right">Frais / an</th><th class="right">Coût sur 20 ans</th></tr>
          </thead>
          <tbody>
            {#each rows as a (a.account_id)}
              <tr onclick={() => onOpen(a.account_id)}>
                <td><button class="row-link" onclick={(e) => { e.stopPropagation(); onOpen(a.account_id); }}>{a.name}</button>
                  <div class="muted small">{KIND_LABELS[a.kind]}</div></td>
                <td class="right num" class:up={(a.irr ?? 0) > 0} class:down={(a.irr ?? 0) < 0}>{pct(a.irr)}</td>
                <td class="right num">{a.fee ? pct(a.fee.fee, 2) : "—"}{#if a.fee?.estimated && a.fee.fee > 0}<div class="muted small" title="Ouvre le compte pour saisir les frais réels">estimés</div>{/if}</td>
                <td class="right num">{a.fee ? money0(a.fee.cost_20y_cents) : "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="muted small">Frais et date d'ouverture se saisissent dans la fiche de chaque compte. Coût total des frais sur 20 ans : {moneyCompact(ind.fees.cost_20y_cents)}.</p>
      </div>
    {/if}

    <div class="col">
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
  .down { color: var(--bad); }
</style>
