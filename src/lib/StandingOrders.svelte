<script lang="ts">
  import { cardsPhone } from "./cardsPhone";
  // Budget › Opérations permanentes (standing orders): what recurs on a fixed date (rent,
  // salary, subscriptions, insurance, taxes). A single source
  // (thunes_core::standing): the balance forecast reads it first, and the
  // suggestions come from the single detector of monthly transactions.
  import { api, errorMessage, FREQUENCIES, type Account, type ProjectsSummary, type StandingOrder, type StandingOverview, type StandingRow } from "./api";
  import { date, money0 } from "./format";
  import { categoryLabel } from "./financeLabels";
  import { go, openOperations } from "./nav.svelte";
  import Help from "./Help.svelte";
  import { STANDING_HELP } from "./help";
  import StandingOrderForm from "./StandingOrderForm.svelte";

  let { accounts = [], version = 0, onChanged = () => {} }: { accounts?: Account[]; version?: number; onChanged?: () => void } = $props();

  let ov = $state<StandingOverview | null>(null);
  let error = $state("");
  let tick = $state(0);
  let editing = $state<Partial<StandingOrder> | null>(null);
  let showInactive = $state(false);
  let showAllSuggestions = $state(false);
  let busy = $state(false);

  /** Envelopes for recurring expenses (Mes projets), for each row's bridge link. */
  let envelopes = $state<ProjectsSummary | null>(null);
  $effect(() => {
    void version;
    void tick;
    api.standingOverview().then((x) => { ov = x; error = ""; }).catch((e) => (error = errorMessage(e)));
    api.projectsOverview().then((x) => (envelopes = x)).catch(() => (envelopes = null));
  });
  const envelopeOf = (id: number) => envelopes?.provisions.find((p) => p.project.standing_id === id) ?? null;
  const suggestedEnvelope = (id: number) => envelopes?.suggestions.some((x) => x.id === id) ?? false;
  const internal = (o: StandingOrder) => o.category?.type === "interne";

  const freqLabel = (f: StandingOrder["frequency"]) => FREQUENCIES.find((x) => x.value === f)?.label ?? "";
  const active = $derived(ov?.rows.filter((r) => r.active) ?? []);
  const inactive = $derived(ov?.rows.filter((r) => !r.active) ?? []);
  const multiAccounts = $derived(new Set(ov?.rows.map((r) => r.order.account_id) ?? []).size > 1);
  const dayLabel = (iso: string) => new Date(iso + "T00:00:00").toLocaleDateString("fr-FR", { day: "numeric", month: "long" });

  const EXAMPLES: { label: string; amount_cents: number; frequency: StandingOrder["frequency"]; month?: number; day: number }[] = [
    { label: "Loyer", amount_cents: -90000, frequency: "mensuelle", day: 5 },
    { label: "Taxe foncière", amount_cents: -120000, frequency: "annuelle", month: 10, day: 15 },
    { label: "Assurance auto", amount_cents: -18000, frequency: "trimestrielle", day: 10 },
    { label: "Salaire", amount_cents: 250000, frequency: "mensuelle", day: 28 },
  ];
  function example(e: (typeof EXAMPLES)[number]) {
    const now = new Date();
    let y = now.getFullYear();
    let m = e.month ? e.month - 1 : now.getMonth();
    if (new Date(y, m, e.day) < now) {
      if (e.month) y += 1;
      else m += 1;
    }
    const d = new Date(y, m, e.day);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    // An example's amount is not the person's own: only the direction is kept.
    editing = { label: e.label, amount_cents: Math.sign(e.amount_cents), frequency: e.frequency, first_date: iso };
  }

  function saved() {
    editing = null;
    tick++;
    onChanged();
  }

  async function run(f: () => Promise<unknown>) {
    busy = true;
    try {
      await f();
      tick++;
      onChanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
  const keep = (o: StandingOrder) => run(() => api.saveStandingOrder(o));
  const keepAll = () => run(async () => { for (const s of ov?.suggestions ?? []) await api.saveStandingOrder(s.order); });
  const dismiss = (key: string) => run(() => api.dismissStandingSuggestion(key));
  const togglePause = (r: StandingRow) => run(() => api.saveStandingOrder({ ...r.order, paused: !r.order.paused }));
</script>

<div class="wrap">
  <div class="toolbar">
    <p class="muted intro">Thunes s'en sert seulement pour prévoir ton solde et t'avertir d'un découvert : un salaire noté ici ne compte pas en plus dans tes revenus. <Help entry={STANDING_HELP.page} /></p>
    <button class="btn primary" onclick={() => (editing = {})}>+ Opération permanente</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}

  {#if ov}
    {#if ov.suggestions.length}
      <section class="card suggest-card">
        <div class="card-head">
          <h3>Repérées dans tes opérations <Help entry={STANDING_HELP.suggestions} /></h3>
          {#if ov.suggestions.length > 1}<button class="btn small-btn" disabled={busy} onclick={keepAll}>Tout garder</button>{/if}
        </div>
        <table class="compact">
          <tbody>
            {#each showAllSuggestions ? ov.suggestions : ov.suggestions.slice(0, 5) as s (s.key)}
              <tr>
                <td class="label"><b>{s.order.label}</b>
                  <div class="muted small">{#if internal(s.order)}virement entre tes comptes · {/if}« {s.order.match_label} » · vue {s.months} mois, la dernière fois le {date(s.last_date)}{multiAccounts || accounts.filter((a) => a.kind === "compte_courant").length > 1 ? ` · ${accounts.find((a) => a.id === s.order.account_id)?.name ?? ""}` : ""}</div></td>
                <td class="num" class:pos={s.order.amount_cents > 0}>{money0(s.order.amount_cents)}<div class="muted small">chaque mois</div></td>
                <td class="acts">
                  <button class="btn small-btn" disabled={busy} onclick={() => keep(s.order)}>Garder</button>
                  <button class="btn ghost small-btn" onclick={() => (editing = s.order)}>Modifier</button>
                  <button class="btn ghost small-btn" disabled={busy} onclick={() => dismiss(s.key)}>Ce n'en est pas une</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if ov.suggestions.length > 5}
          <button class="link small" onclick={() => (showAllSuggestions = !showAllSuggestions)}>{showAllSuggestions ? "N'en montrer que 5" : `Voir les ${ov.suggestions.length - 5} autres`}</button>
        {/if}
      </section>
    {/if}

    {#if ov.rows.length === 0}
      <section class="card empty">
        <h3>Aucune opération permanente pour l'instant</h3>
        <p class="muted">Ajoute ce qui revient à date fixe, surtout ce qui ne passe pas chaque mois : Thunes ne peut pas le deviner tout seul.</p>
        <div class="examples">
          {#each EXAMPLES as e}<button class="btn" onclick={() => example(e)}>{e.label}</button>{/each}
        </div>
      </section>
    {:else}
      <section class="kpis">
        <div class="card kpi"><span class="muted">Sorties prévues</span><b>{money0(ov.monthly_out_cents)}</b><span class="muted small">par mois · {money0(ov.monthly_out_cents * 12)} par an</span></div>
        <div class="card kpi"><span class="muted">Entrées prévues</span><b class="pos">{money0(ov.monthly_in_cents)}</b><span class="muted small">par mois</span></div>
        <div class="card kpi"><span class="muted">Reste après</span><b class:neg={ov.monthly_in_cents < ov.monthly_out_cents}>{money0(ov.monthly_in_cents - ov.monthly_out_cents)}</b><span class="muted small">par mois, avant tes dépenses courantes</span></div>
      </section>
      {#if ov.suggestions.length}
        <p class="muted small pending">Ces totaux ne comptent que les opérations gardées : {ov.suggestions.length} repérée{ov.suggestions.length > 1 ? "s" : ""} plus haut attend{ov.suggestions.length > 1 ? "ent" : ""} ta confirmation. Les virements entre tes comptes n'y entrent pas.</p>
      {/if}

      <section class="card">
        <table class="compact list" use:cardsPhone>
          <thead><tr><th>Opération</th><th>Rythme</th><th>Prochaine</th><th class="num">Montant</th><th></th></tr></thead>
          <tbody>
            {#each [...active, ...(showInactive ? inactive : [])] as r (r.order.id)}
              <tr class:off={!r.active}>
                <td class="label"><button class="linklike" onclick={() => (editing = r.order)}>{r.order.label}</button>
                  <div class="muted small">{r.order.category ? categoryLabel(r.order.category) : "Catégorie d'après tes règles"}{multiAccounts ? ` · ${r.account_name}` : ""}
                    {#if r.last_seen} · <button class="link" onclick={() => openOperations({ text: r.order.match_label || r.order.label })}>vue le {date(r.last_seen)}</button>{/if}</div>
                  {#if envelopeOf(r.order.id)}
                    {@const e = envelopeOf(r.order.id)!}
                    <button class="bridge small" onclick={() => go("objectifs", "plan")}>enveloppe : {money0(e.saved_cents)} de côté sur {money0(e.project.target_cents)}</button>
                  {:else if r.active && suggestedEnvelope(r.order.id)}
                    <button class="bridge small" onclick={() => go("objectifs", "plan")}>lui créer une enveloppe dans Mes projets</button>
                  {/if}</td>
                <td class="small">{freqLabel(r.order.frequency)}</td>
                <td class="small nowrap">{#if r.order.paused}Suspendue{:else if r.next_due}{dayLabel(r.next_due)}{:else}Terminée{/if}
                  {#if r.order.end_date && r.active}<div class="muted small">jusqu'au {date(r.order.end_date)}</div>{/if}</td>
                <td class="num" class:pos={r.order.amount_cents > 0}>{money0(r.order.amount_cents)}
                  {#if r.order.frequency !== "mensuelle"}<div class="muted small">{money0(r.monthly_cents)} / mois</div>{/if}</td>
                <td class="acts">
                  {#if !r.order.end_date || r.active}
                    <button class="btn ghost small-btn" disabled={busy} onclick={() => togglePause(r)}>{r.order.paused ? "Reprendre" : "Suspendre"}</button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if inactive.length}
          <button class="link small" onclick={() => (showInactive = !showInactive)}>{showInactive ? "Masquer" : "Voir"} les {inactive.length} suspendue{inactive.length > 1 ? "s" : ""} ou terminée{inactive.length > 1 ? "s" : ""}</button>
        {/if}
      </section>
    {/if}
  {/if}
</div>

{#if editing}
  <StandingOrderForm order={editing} {accounts} onSaved={saved} onClose={() => (editing = null)} />
{/if}

<style>
  .wrap { display: flex; flex-direction: column; gap: 16px; }
  .toolbar { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .intro { margin: 0; }
  .muted { color: var(--text-secondary); }
  .small { font-size: 12px; }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .card-head h3 { margin: 0; }
  .kpis { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
  .kpi { display: flex; flex-direction: column; gap: 4px; }
  .kpi b { font-size: 20px; }
  .pos { color: var(--good); }
  .neg { color: var(--bad); }
  .num { text-align: right; white-space: nowrap; }
  .nowrap { white-space: nowrap; }
  .acts { text-align: right; white-space: nowrap; }
  .acts .btn { margin-left: 4px; }
  .off { opacity: 0.6; }
  .examples { display: flex; gap: 8px; flex-wrap: wrap; }
  .pending { margin: -4px 0 0; }
  .bridge.small { font-size: 12px; }
  .error { color: var(--bad); }
  .linklike { background: none; border: none; padding: 0; color: inherit; cursor: pointer; text-align: left; font: inherit; font-weight: 600; }
  .linklike:hover { color: var(--link); text-decoration: underline; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  .link:hover { text-decoration: underline; }
  td { padding: 6px 8px; vertical-align: middle; }
  table { width: 100%; border-collapse: collapse; }
  tbody tr + tr td { border-top: 1px solid var(--border); }
  th { text-align: left; font-weight: 500; color: var(--text-secondary); font-size: 12px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .kpis { grid-template-columns: minmax(0, 1fr); }
    .card-head, .toolbar { flex-wrap: wrap; }
    /* Suggestions: the label takes the whole width, amount and buttons below. */
    .suggest-card table, .suggest-card tbody { display: block; }
    .suggest-card tr { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; padding: 8px 0; }
    .suggest-card tbody tr + tr td { border-top: none; }
    .suggest-card tbody tr + tr { border-top: 1px solid var(--border); }
    .suggest-card td { display: block; padding: 2px 0; }
    .suggest-card td.label { grid-column: 1 / -1; }
    .suggest-card td.num { text-align: left; padding-right: 12px; }
    .suggest-card .acts { white-space: normal; display: flex; flex-wrap: wrap; gap: 4px; justify-content: flex-end; }
    .suggest-card .acts .btn { margin-left: 0; }
    /* Kept operations: one block per operation instead of five squeezed columns. */
    .list thead { display: none; }
    .list, .list tbody { display: block; }
    .list tr { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 10px; padding: 8px 0; }
    .list tbody tr + tr td { border-top: none; }
    .list tbody tr + tr { border-top: 1px solid var(--border); }
    .list td { display: block; padding: 2px 0; }
    .list td.label { flex: 1 1 60%; min-width: 0; }
    .list td.num { order: 2; }
    .list td:nth-child(2), .list td:nth-child(3) { order: 3; color: var(--text-secondary); }
    .list td.acts { order: 4; margin-left: auto; }
    .list td.label { order: 1; }
  }
</style>
