<script lang="ts">
  // Patrimoine › Immobilier et crédits: the properties (value net of the loan, as in
  // the total) and the current loans. Each property's details are in its record.
  import type { Account, Dashboard, Indicators, Property } from "./api";
  import Investments from "./Investments.svelte";
  import { money0 } from "./format";

  let {
    data,
    ind,
    properties,
    onOpen,
    onAdd,
  }: {
    data: Dashboard;
    ind: Indicators | null;
    properties: Property[];
    onOpen: (a: Account) => void;
    onAdd: () => void;
  } = $props();

  const TYPES: Record<string, string> = { appartement: "Appartement", maison: "Maison", terrain: "Terrain", parking: "Parking", autre: "Bien" };
  const USAGES: Record<string, string> = { residence_principale: "résidence principale", residence_secondaire: "résidence secondaire", locatif: "locatif", occupe_par_un_proche: "occupé par un proche" };

  const rows = $derived(
    data.accounts
      .filter((s) => s.account.kind === "immobilier" && !s.account.archived)
      .map((s) => ({ s, p: properties.find((p) => p.account_id === s.account.id) ?? null })),
  );
  const total = $derived(rows.reduce((n, r) => n + r.s.value_cents, 0));
</script>

<section class="card">
  <div class="head">
    <h3>Mes biens</h3>
    {#if rows.length}<span class="muted small">{money0(total)} net des crédits, dans ce périmètre</span>{/if}
  </div>
  {#if rows.length}
    <table>
      <tbody>
        {#each rows as { s, p } (s.account.id)}
          <tr onclick={() => onOpen(s.account)}>
            <td>
              <button class="row-link" onclick={(e) => { e.stopPropagation(); onOpen(s.account); }}>{s.account.name}</button>
              <div class="muted small">
                {p ? TYPES[p.property_type] ?? "Bien" : "Bien"}{p?.commune_name ? ` · ${p.commune_name}` : ""}{p?.surface_m2 ? ` · ${p.surface_m2} m²` : ""}{p && USAGES[p.usage] ? ` · ${USAGES[p.usage]}` : ""}
              </div>
            </td>
            <td class="right num">{money0(s.value_cents)}{#if s.loan_cents}<div class="muted small">{money0(s.value_cents + s.loan_cents)} − {money0(s.loan_cents)} de crédit</div>{/if}{#if s.weight < 0.9999}<div class="muted small">ta part</div>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">Aucun bien dans ce périmètre.</p>
  {/if}
  <div><button class="btn" onclick={onAdd}>+ Ajouter un bien</button></div>
</section>

{#if ind}
  <Investments {ind} part="credits" onOpen={(id) => { const s = data.accounts.find((x) => x.account.id === id); if (s) onOpen(s.account); }} />
{/if}

<style>
  .card { display: flex; flex-direction: column; gap: 10px; }
  .head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  h3 { font-size: 15px; margin: 0; }
  table { width: 100%; border-collapse: collapse; font-size: 14px; }
  td { padding: 10px 8px; border-bottom: 1px solid var(--border); }
  tr { cursor: pointer; }
  tr:hover td { background: var(--surface-2); }
  tr:last-child td { border-bottom: none; }
  .right { text-align: right; }
  .num { font-variant-numeric: tabular-nums; white-space: nowrap; }
  .small { font-size: 12px; }
  .muted { color: var(--text-secondary); }
  .row-link { border: none; background: none; padding: 0; font: inherit; color: inherit; cursor: pointer; text-align: left; }
  p { margin: 0; }
  /* Phone: the "value − loan" detail may wrap, so the property name keeps its room. */
  @media (max-width: 640px) { .num .small { white-space: normal; } }
</style>
