<script lang="ts">
  import { api, errorMessage, type Account, type Valuation } from "./api";
  import { KIND_LABELS, KIND_CATEGORY, categoryColorVar, date, money, parseEuros, today } from "./format";
  import Chart from "./Chart.svelte";
  import { cssVar } from "./theme";

  let {
    account,
    onChanged,
    onEdit,
    onClose,
  }: { account: Account; onChanged: () => void; onEdit: () => void; onClose: () => void } = $props();

  let valuations = $state<Valuation[]>([]);
  let newDate = $state(today());
  let newValue = $state("");
  let error = $state("");
  let confirmDelete = $state(false);

  async function load() {
    valuations = await api.listValuations(account.id);
  }

  $effect(() => {
    void account.id;
    confirmDelete = false;
    load();
  });

  async function add(e: SubmitEvent) {
    e.preventDefault();
    error = "";
    const cents = parseEuros(newValue);
    if (cents === null) {
      error = "Montant invalide.";
      return;
    }
    try {
      await api.setValuation(account.id, newDate, cents);
      newValue = "";
      await load();
      onChanged();
    } catch (err) {
      error = errorMessage(err);
    }
  }

  async function remove(id: number) {
    await api.deleteValuation(id);
    await load();
    onChanged();
  }

  async function deleteAccount() {
    await api.deleteAccount(account.id);
    onChanged();
    onClose();
  }

  const color = $derived(cssVar(categoryColorVar(KIND_CATEGORY[account.kind])));

  const option = $derived.by(() => {
    const pts = [...valuations].reverse();
    return {
      animation: false,
      grid: { left: 8, right: 8, top: 8, bottom: 8, containLabel: false },
      tooltip: {
        trigger: "axis",
        backgroundColor: cssVar("var(--surface-2)"),
        borderColor: cssVar("var(--border)"),
        textStyle: { color: cssVar("var(--text-primary)") },
        valueFormatter: (v: number) => money(v * 100),
      },
      xAxis: { type: "time", show: false },
      yAxis: { type: "value", show: false, scale: true },
      series: [
        {
          type: "line",
          step: "end",
          showSymbol: pts.length < 30,
          symbolSize: 8,
          lineStyle: { width: 2, color },
          itemStyle: { color },
          areaStyle: { color, opacity: 0.12 },
          data: pts.map((v) => [v.date, v.value_cents / 100]),
        },
      ],
    };
  });
</script>

<aside class="panel">
  <header>
    <div>
      <div class="kind">
        <span class="dot" style:background={categoryColorVar(KIND_CATEGORY[account.kind])}></span>
        {KIND_LABELS[account.kind]}{account.institution ? ` · ${account.institution}` : ""}
      </div>
      <h2>{account.name}</h2>
      <div class="value num">{valuations[0] ? money(valuations[0].value_cents) : "—"}</div>
    </div>
    <button class="btn ghost" onclick={onClose} aria-label="Fermer">✕</button>
  </header>

  {#if valuations.length > 1}
    <Chart {option} height="140px" />
  {/if}

  <form class="add" onsubmit={add}>
    <input class="input" type="date" bind:value={newDate} max={today()} />
    <input class="input num" bind:value={newValue} placeholder="Valeur €" inputmode="decimal" />
    <button class="btn primary" disabled={!newValue.trim()}>Ajouter</button>
  </form>
  {#if error}<p class="error">{error}</p>{/if}

  <div class="list">
    <h3 class="muted">Historique des valeurs</h3>
    {#each valuations as v (v.id)}
      <div class="item">
        <span class="muted">{date(v.date)}</span>
        <span class="num">{money(v.value_cents)}</span>
        <button class="btn ghost small" onclick={() => remove(v.id)} aria-label="Supprimer">✕</button>
      </div>
    {:else}
      <p class="muted">Aucune valeur saisie. Ajoute le solde actuel ci-dessus.</p>
    {/each}
  </div>

  <footer>
    <button class="btn" onclick={onEdit}>Modifier</button>
    {#if confirmDelete}
      <button class="btn danger" onclick={deleteAccount}>Confirmer la suppression</button>
    {:else}
      <button class="btn ghost danger" onclick={() => (confirmDelete = true)}>Supprimer…</button>
    {/if}
  </footer>
</aside>

<style>
  .panel {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: 420px;
    background: var(--surface-1);
    border-left: 1px solid var(--border);
    box-shadow: var(--shadow);
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    z-index: 10;
    animation: slide 160ms ease-out;
  }
  @keyframes slide { from { transform: translateX(24px); opacity: 0; } }
  header { display: flex; justify-content: space-between; align-items: flex-start; }
  .kind { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 12px; margin-bottom: 6px; }
  .value { font-size: 26px; font-weight: 600; margin-top: 6px; }
  .add { display: grid; grid-template-columns: 1fr 1fr auto; gap: 8px; }
  .list { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 2px; }
  .list h3 { font-size: 12px; font-weight: 500; margin-bottom: 8px; }
  .item {
    display: grid;
    grid-template-columns: 1fr auto auto;
    align-items: center;
    gap: 12px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
  }
  .item:hover { background: var(--surface-2); }
  .small { padding: 2px 8px; }
  footer { display: flex; justify-content: space-between; border-top: 1px solid var(--border); padding-top: 16px; }
  p { margin: 0; }
</style>
